//! WSS relay fallback transport (CHG-077).
//!
//! When a controller cannot gather any ICE candidate (host/srflx/relay all
//! zero, proven in CHG-074..076) WebRTC never connects, but the signaling
//! WSS is already up. This module carries the same E2EE terminal stream
//! over that socket through the cloud relay, which forwards arbitrary JSON
//! frames (<= 64 KiB, drop-on-full-queue) and only ever sees ciphertext:
//!
//! - controller -> host `relay-open{v:1,caps}` (relay injects `cid`)
//! - host -> controller `relay-open-ack{cid,v:1,caps:["terminal-bare","e2ee-v1"]}`
//! - both ways `relay-data{cid,seq,data:base64(E2EE wire)}`; the first
//!   payload each way is the E2EE handshake frame, later payloads are
//!   `fragment()` wire messages. `e2ee-pubkey` signaling frames keep doing
//!   the section 7.3 key binding exactly as on the DataChannel path.
//! - both ways `relay-ack{cid,ack}` cumulative: `ack` is the next expected
//!   seq (the count of contiguously received payloads), TCP-style.
//! - both ways `relay-close{cid,reason}` explicit end; host-side peer death
//!   also emits `kick` so the controller socket ends instead of hanging.
//!
//! The relay queue drops frames when full, so reliability lives here:
//! seq per direction per cid from 0, send window 32, unacked payloads
//! retransmitted after 1s, receiver dedups, buffers out-of-order payloads
//! and delivers strictly in order. Backpressure is explicit: a full window
//! pauses bridge reads / sealing, terminal bytes are never silently
//! dropped (AGENTS.md invariant). Disconnect != kill: bridges are notified
//! via `on_disconnect`, the PTY session behind the factory is retained.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use base64::Engine;

use crate::bridge::TerminalBridge;
use crate::e2ee::{E2eeSession, Reassembler, Role, decode_pubkey_b64, fragment};
use crate::rtc::BridgeFactory;
use crate::signaling::{SignalMsg, e2ee_pubkey_frame, kick_frame};

/// Relay protocol version carried in `relay-open` / `relay-open-ack`.
pub const RELAY_VERSION: u64 = 1;
/// Capability: bare terminal byte stream (no extra framing above E2EE).
pub const CAP_TERMINAL_BARE: &str = "terminal-bare";
/// Capability: E2EE v1 handshake/seal/fragment wire inside relay-data.
pub const CAP_E2EE_V1: &str = "e2ee-v1";
/// Send window: max unacked relay-data payloads per direction per cid.
pub const RELAY_WINDOW: usize = 32;
/// Unacked payloads are retransmitted once this old.
pub const RELAY_RETRANSMIT_AFTER: Duration = Duration::from_secs(1);
/// Host peer cap; beyond it relay-open is explicitly refused.
pub const MAX_WSS_PEERS: usize = 64;
/// Controller plaintext queue cap before E2EE/window allows sealing.
const MAX_QUEUED_PLAIN: usize = 1024 * 1024;

fn caps_json() -> serde_json::Value {
    // Object form is mandatory: the cloud relay validates caps as a JSON
    // object and drops frames carrying an array (protocol alignment,
    // ridge-cloud implementation).
    serde_json::json!({ CAP_TERMINAL_BARE: true, CAP_E2EE_V1: true })
}

/// Controller -> host open frame. No cid: the relay injects it, which is
/// also how the host knows the frame really came through the relay.
pub fn relay_open_frame() -> String {
    serde_json::json!({ "t": "relay-open", "v": RELAY_VERSION, "caps": caps_json() }).to_string()
}

/// Host -> controller open acknowledgement (cid-addressed).
pub fn relay_open_ack_frame(cid: &str) -> String {
    serde_json::json!({
        "t": "relay-open-ack", "cid": cid, "v": RELAY_VERSION, "caps": caps_json()
    })
    .to_string()
}

/// One reliable payload. Host frames carry the target cid; controller
/// frames omit it and the relay stamps it (same rule as offer/ice).
pub fn relay_data_frame(cid: Option<&str>, seq: u64, wire: &[u8]) -> String {
    let data = base64::engine::general_purpose::STANDARD.encode(wire);
    match cid {
        Some(cid) => serde_json::json!({ "t": "relay-data", "cid": cid, "seq": seq, "data": data })
            .to_string(),
        None => serde_json::json!({ "t": "relay-data", "seq": seq, "data": data }).to_string(),
    }
}

/// Cumulative acknowledgement: `ack` = next expected seq.
pub fn relay_ack_frame(cid: Option<&str>, ack: u64) -> String {
    match cid {
        Some(cid) => serde_json::json!({ "t": "relay-ack", "cid": cid, "ack": ack }).to_string(),
        None => serde_json::json!({ "t": "relay-ack", "ack": ack }).to_string(),
    }
}

/// Explicit relay session end with a human-readable reason.
pub fn relay_close_frame(cid: Option<&str>, reason: &str) -> String {
    match cid {
        Some(cid) => {
            serde_json::json!({ "t": "relay-close", "cid": cid, "reason": reason }).to_string()
        }
        None => serde_json::json!({ "t": "relay-close", "reason": reason }).to_string(),
    }
}

struct Unacked {
    wire: Vec<u8>,
    last_sent: Instant,
}

/// Reliable sender: assigns seq from 0, keeps at most [`RELAY_WINDOW`]
/// payloads in flight, retransmits unacked payloads after
/// [`RELAY_RETRANSMIT_AFTER`]. Payloads beyond the window stay queued here
/// (explicit backpressure for the caller, never dropped).
#[derive(Default)]
pub struct ReliableSender {
    next_seq: u64,
    pending: VecDeque<(u64, Vec<u8>)>,
    unacked: BTreeMap<u64, Unacked>,
}

impl ReliableSender {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue one E2EE wire payload; returns its seq.
    pub fn queue(&mut self, wire: Vec<u8>) -> u64 {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.pending.push_back((seq, wire));
        seq
    }

    /// Payloads queued but not yet sent (window full).
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Payloads sent but not yet acked.
    pub fn unacked_len(&self) -> usize {
        self.unacked.len()
    }

    /// Total payloads the peer has not cumulatively acked.
    pub fn backlog(&self) -> usize {
        self.pending.len() + self.unacked.len()
    }

    pub fn window_full(&self) -> bool {
        self.unacked.len() >= RELAY_WINDOW
    }

    /// Cumulative ack: everything with seq < ack is done. Returns false for
    /// an ack beyond everything ever queued (protocol violation / stale).
    pub fn on_ack(&mut self, ack: u64) -> bool {
        if ack > self.next_seq {
            return false;
        }
        self.unacked.retain(|seq, _| *seq >= ack);
        true
    }

    /// Make every unacked payload immediately due for retransmission
    /// (duplicate relay-open: the first ack/data round was probably lost).
    pub fn retransmit_now(&mut self, now: Instant) {
        for unacked in self.unacked.values_mut() {
            unacked.last_sent = now - RELAY_RETRANSMIT_AFTER;
        }
    }

    /// Frames to put on the WS now: due retransmissions first, then new
    /// payloads while the window has room.
    pub fn drain(&mut self, cid: Option<&str>, now: Instant) -> Vec<String> {
        let mut frames = Vec::new();
        for (seq, unacked) in self.unacked.iter_mut() {
            if now.duration_since(unacked.last_sent) >= RELAY_RETRANSMIT_AFTER {
                unacked.last_sent = now;
                frames.push(relay_data_frame(cid, *seq, &unacked.wire));
            }
        }
        while self.unacked.len() < RELAY_WINDOW {
            let Some((seq, wire)) = self.pending.pop_front() else {
                break;
            };
            frames.push(relay_data_frame(cid, seq, &wire));
            self.unacked.insert(seq, Unacked { wire, last_sent: now });
        }
        frames
    }
}

/// Reliable receiver: dedups, buffers out-of-order payloads inside the
/// window and delivers strictly in seq order.
#[derive(Default)]
pub struct ReliableReceiver {
    next_expected: u64,
    buffered: BTreeMap<u64, Vec<u8>>,
}

impl ReliableReceiver {
    pub fn new() -> Self {
        Self::default()
    }

    /// Cumulative ack value to send back: next expected seq.
    pub fn ack_value(&self) -> u64 {
        self.next_expected
    }

    /// Feed one payload. Returns payloads newly deliverable in order
    /// (empty for duplicates / out-of-order buffered). A seq at or beyond
    /// `next_expected + RELAY_WINDOW` is outside the window an honest
    /// sender can produce and is rejected without buffering.
    pub fn push(&mut self, seq: u64, wire: Vec<u8>) -> Result<Vec<Vec<u8>>, String> {
        if seq < self.next_expected || self.buffered.contains_key(&seq) {
            return Ok(Vec::new()); // duplicate: dedup, caller re-acks
        }
        if seq >= self.next_expected + RELAY_WINDOW as u64 {
            return Err(format!(
                "relay seq {seq} outside window (next expected {})",
                self.next_expected
            ));
        }
        self.buffered.insert(seq, wire);
        let mut delivered = Vec::new();
        while let Some(wire) = self.buffered.remove(&self.next_expected) {
            delivered.push(wire);
            self.next_expected += 1;
        }
        Ok(delivered)
    }
}

fn decode_wire(data: &str) -> Result<Vec<u8>, String> {
    // Protocol cap: relay-data.data base64 <= 32 KiB. Reject oversize
    // before decoding so a hostile frame cannot make us allocate
    // unboundedly. (Our own fragment() wire stays <= 16 KiB.)
    if data.len() > 32 * 1024 {
        return Err("relay-data payload oversize".to_string());
    }
    let wire = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| format!("relay-data base64: {e}"))?;
    if wire.is_empty() || wire.len() > 24 * 1024 {
        return Err(format!("relay-data wire length {} invalid", wire.len()));
    }
    Ok(wire)
}

struct WssPeer {
    e2ee: E2eeSession,
    reassembler: Reassembler,
    signaled_pub: Option<[u8; 32]>,
    bridge: Box<dyn TerminalBridge>,
    sender: ReliableSender,
    receiver: ReliableReceiver,
    next_msg_id: u32,
    backpressure_noted: bool,
}

impl WssPeer {
    fn on_payload(&mut self, payload: &[u8]) -> Result<(), String> {
        if !self.e2ee.is_established() {
            // First payload must be the E2EE handshake; section 7.3 binding
            // enforced when the signaling-side key already arrived.
            self.e2ee.accept_handshake(payload, self.signaled_pub).map_err(|e| e.to_string())?;
            return Ok(());
        }
        let Some(sealed) = self.reassembler.push(payload) else {
            return Ok(()); // fragment pending or dropped bad frame (7.2a)
        };
        let plaintext = self.e2ee.open(&sealed).map_err(|e| e.to_string())?;
        // A whole-chunk resize frame resizes the PTY grid; it is never
        // typed into the shell.
        if let Some((cols, rows)) = crate::e2ee::parse_resize_frame(&plaintext) {
            return self.bridge.resize(cols, rows).map_err(|e| e.to_string());
        }
        // Never silently drop: bridge backpressure kills the peer with an
        // explicit reason instead of losing terminal input bytes.
        self.bridge.push_inbound(&plaintext).map_err(|e| e.to_string())
    }
}

/// Host-side relay peer manager, parallel to `RtcHost`: one peer per
/// controller cid, same bridge factory (PTY sessions retained across
/// disconnects by the factory's registry).
pub struct WssHost {
    peers: HashMap<String, WssPeer>,
    /// e2ee-pubkey frames that arrived before relay-open, by cid.
    pending_pubkeys: HashMap<String, [u8; 32]>,
    bridge_factory: BridgeFactory,
    notes: Vec<String>,
}

impl WssHost {
    pub fn new(bridge_factory: BridgeFactory) -> Self {
        Self {
            peers: HashMap::new(),
            pending_pubkeys: HashMap::new(),
            bridge_factory,
            notes: Vec::new(),
        }
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    /// Unacked+queued outbound payloads for one peer (backpressure gauge).
    pub fn backlog(&self, cid: &str) -> Option<usize> {
        self.peers.get(cid).map(|peer| peer.sender.backlog())
    }

    pub fn drain_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn remove_peer(&mut self, cid: &str, reason: &str) {
        if let Some(mut peer) = self.peers.remove(cid) {
            peer.bridge.on_disconnect(reason);
        }
        self.pending_pubkeys.remove(cid);
    }

    /// Tear every peer down (gate closed / signaling dropped). Bridges are
    /// notified; PTY sessions behind them stay alive for reconnect.
    pub fn shutdown(&mut self, reason: &str) {
        let cids: Vec<String> = self.peers.keys().cloned().collect();
        for cid in cids {
            self.remove_peer(&cid, reason);
        }
        self.pending_pubkeys.clear();
    }

    /// Peer death frames: explicit relay-close first, then kick so the
    /// relay ends the controller socket (same semantics as RtcHost death).
    fn kill(&mut self, cid: &str, reason: &str) -> Vec<String> {
        self.notes.push(format!("relay 控制端 {cid} 断开（{reason}）· PTY 会话保留"));
        self.remove_peer(cid, reason);
        vec![relay_close_frame(Some(cid), reason), kick_frame(cid)]
    }

    pub fn handle_signal(&mut self, msg: &SignalMsg) -> Vec<String> {
        self.handle_signal_at(msg, Instant::now())
    }

    /// Feed one signaling message; returns outbound frames for the WS.
    /// Only relay-*, e2ee-pubkey and peer-leave are consumed here; offer/ice
    /// belong to RtcHost.
    pub fn handle_signal_at(&mut self, msg: &SignalMsg, now: Instant) -> Vec<String> {
        match msg {
            SignalMsg::RelayOpen { v, caps, cid } => self.on_open(*v, caps, cid.as_deref(), now),
            SignalMsg::RelayData { cid, seq, data } => {
                self.on_data(cid.as_deref(), *seq, data.as_deref())
            }
            SignalMsg::RelayAck { cid, ack } => self.on_ack(cid.as_deref(), *ack, now),
            SignalMsg::RelayClose { cid, reason } => {
                if let Some(cid) = cid {
                    let reason = reason.as_deref().unwrap_or("relay-close");
                    self.notes.push(format!("relay 控制端 {cid} 主动关闭（{reason}）"));
                    self.remove_peer(cid, reason);
                }
                Vec::new()
            }
            SignalMsg::E2eePubkey { pubkey, cid: Some(cid) } => {
                let Some(decoded) = decode_pubkey_b64(pubkey) else {
                    return Vec::new();
                };
                if let Some(peer) = self.peers.get_mut(cid) {
                    peer.signaled_pub = Some(decoded);
                    // Key arriving after the handshake still binds (7.3).
                    if let Some(channel_pub) = peer.e2ee.peer_public_key()
                        && decoded != channel_pub
                    {
                        let cid = cid.clone();
                        return self.kill(&cid, "e2ee key binding mismatch (possible MITM)");
                    }
                } else if self.pending_pubkeys.len() < MAX_WSS_PEERS
                    || self.pending_pubkeys.contains_key(cid)
                {
                    // Pubkey beat relay-open here; stash for binding at open.
                    self.pending_pubkeys.insert(cid.clone(), decoded);
                }
                Vec::new()
            }
            SignalMsg::PeerLeave { role, cid: Some(cid) } if role == "controller" => {
                self.remove_peer(cid, "peer-leave");
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn on_open(
        &mut self,
        v: Option<u64>,
        caps: &[String],
        cid: Option<&str>,
        now: Instant,
    ) -> Vec<String> {
        // No cid means the frame did not come through the relay (which
        // injects it): unauthorized, and unanswerable anyway.
        let Some(cid) = cid.filter(|cid| !cid.is_empty()) else {
            self.notes.push("relay-open 无 cid（未经 relay 注入）· 已拒绝".to_string());
            return Vec::new();
        };
        if v != Some(RELAY_VERSION) {
            return self.kill(cid, "unsupported relay version");
        }
        if !caps.iter().any(|cap| cap == CAP_E2EE_V1) {
            return self.kill(cid, "relay caps missing e2ee-v1");
        }
        if let Some(peer) = self.peers.get_mut(cid) {
            // Duplicate open (first ack round lost in the relay queue):
            // re-ack and retransmit unacked payloads, keep the session.
            peer.sender.retransmit_now(now);
            let mut frames = vec![
                e2ee_pubkey_frame(&peer.e2ee.public_key_b64(), cid),
                relay_open_ack_frame(cid),
            ];
            frames.extend(peer.sender.drain(Some(cid), now));
            self.notes.push(format!("relay-open 重复（cid {cid}）· 已重发 ack 与未确认帧"));
            return frames;
        }
        if self.peers.len() >= MAX_WSS_PEERS {
            return self.kill(cid, "too many relay peers");
        }
        let e2ee = match E2eeSession::new(Role::Host) {
            Ok(session) => session,
            Err(e) => return self.kill(cid, &e.to_string()),
        };
        let bridge = match (self.bridge_factory)(cid) {
            Ok(bridge) => bridge,
            Err(reason) => {
                self.notes.push(format!("relay bridge 创建失败（cid {cid}）：{reason}"));
                return self.kill(cid, "bridge unavailable");
            }
        };
        let mut peer = WssPeer {
            signaled_pub: self.pending_pubkeys.remove(cid),
            e2ee,
            reassembler: Reassembler::new(),
            bridge,
            sender: ReliableSender::new(),
            receiver: ReliableReceiver::new(),
            next_msg_id: 0,
            backpressure_noted: false,
        };
        // Order matters on the ordered WS: pubkey (binding) and ack before
        // the handshake payload (seq 0), so the controller can bind first.
        let pubkey = e2ee_pubkey_frame(&peer.e2ee.public_key_b64(), cid);
        peer.sender.queue(peer.e2ee.handshake_frame());
        let mut frames = vec![pubkey, relay_open_ack_frame(cid)];
        frames.extend(peer.sender.drain(Some(cid), now));
        self.peers.insert(cid.to_string(), peer);
        self.notes.push(format!("relay-open 已接受（cid {cid}）· WSS 兜底通道建立中"));
        frames
    }

    fn on_data(&mut self, cid: Option<&str>, seq: Option<u64>, data: Option<&str>) -> Vec<String> {
        let Some(cid) = cid.filter(|cid| !cid.is_empty()) else {
            self.notes.push("relay-data 无 cid（未经 relay 注入）· 已丢弃".to_string());
            return Vec::new();
        };
        if !self.peers.contains_key(cid) {
            // Unknown cid: tell the controller to stop / re-open, but do not
            // kick its signaling socket (host may have restarted).
            self.notes.push(format!("relay-data 未知 cid {cid} · 回 relay-close"));
            return vec![relay_close_frame(Some(cid), "unknown-cid")];
        }
        let (Some(seq), Some(data)) = (seq, data) else {
            return self.kill(cid, "malformed relay-data frame");
        };
        let wire = match decode_wire(data) {
            Ok(wire) => wire,
            Err(reason) => return self.kill(cid, &reason),
        };
        let outcome = {
            let peer = self.peers.get_mut(cid).expect("peer checked above");
            match peer.receiver.push(seq, wire) {
                Ok(delivered) => {
                    let mut failure = None;
                    for payload in &delivered {
                        if let Err(reason) = peer.on_payload(payload) {
                            failure = Some(reason);
                            break;
                        }
                    }
                    match failure {
                        Some(reason) => Err(reason),
                        // Ack every data frame, duplicates included, so
                        // retransmission stops as soon as any ack lands.
                        None => Ok(peer.receiver.ack_value()),
                    }
                }
                // Out-of-window: drop and re-ack the cumulative point so an
                // honest sender resyncs; not fatal.
                Err(reason) => {
                    self.notes.push(format!("{reason}（cid {cid}）· 已丢弃并重发 ack"));
                    Ok(peer.receiver.ack_value())
                }
            }
        };
        match outcome {
            Ok(ack) => vec![relay_ack_frame(Some(cid), ack)],
            Err(reason) => self.kill(cid, &reason),
        }
    }

    fn on_ack(&mut self, cid: Option<&str>, ack: Option<u64>, now: Instant) -> Vec<String> {
        let Some(cid) = cid.filter(|cid| !cid.is_empty()) else {
            return Vec::new();
        };
        if !self.peers.contains_key(cid) {
            return Vec::new(); // late ack for a gone peer: harmless
        }
        let Some(ack) = ack else {
            return self.kill(cid, "malformed relay-ack frame");
        };
        let peer = self.peers.get_mut(cid).expect("peer checked above");
        if !peer.sender.on_ack(ack) {
            self.notes.push(format!("relay-ack 超出已发 seq（cid {cid}，ack {ack}）· 已忽略"));
            return Vec::new();
        }
        // Freed window space may release queued payloads immediately.
        peer.sender.drain(Some(cid), now)
    }

    pub fn poll(&mut self) -> Vec<String> {
        self.poll_at(Instant::now())
    }

    /// Drive all peers: drain bridge output into the reliable sender
    /// (paused while earlier payloads are still queued behind a full
    /// window — bytes stay in the bridge, never dropped), emit due
    /// retransmissions and new data frames. Dead peers yield
    /// relay-close + kick frames.
    pub fn poll_at(&mut self, now: Instant) -> Vec<String> {
        let mut frames = Vec::new();
        let mut dead: Vec<(String, String)> = Vec::new();
        for (cid, peer) in self.peers.iter_mut() {
            if peer.e2ee.is_established() && peer.sender.pending_len() == 0 {
                for chunk in peer.bridge.drain_outbound() {
                    match peer.e2ee.seal(&chunk) {
                        Ok(sealed) => {
                            peer.next_msg_id = peer.next_msg_id.wrapping_add(1);
                            for wire in fragment(&sealed, peer.next_msg_id) {
                                peer.sender.queue(wire);
                            }
                        }
                        Err(e) => {
                            dead.push((cid.clone(), e.to_string()));
                            break;
                        }
                    }
                }
            }
            if peer.sender.window_full() && peer.sender.pending_len() > 0 {
                if !peer.backpressure_noted {
                    peer.backpressure_noted = true;
                    self.notes.push(format!(
                        "relay 背压（cid {cid}）：窗口满，暂停读 bridge（{} 条排队）",
                        peer.sender.pending_len()
                    ));
                }
            } else {
                peer.backpressure_noted = false;
            }
            frames.extend(peer.sender.drain(Some(cid), now));
        }
        for (cid, reason) in dead {
            frames.extend(self.kill(&cid, &reason));
        }
        frames
    }
}

/// Controller-side relay client, parallel to `RtcController`: sans-IO, the
/// owning thread feeds signaling messages and calls [`Self::poll`].
pub struct WssController {
    e2ee: E2eeSession,
    reassembler: Reassembler,
    signaled_pub: Option<[u8; 32]>,
    cid: Option<String>,
    opened: bool,
    handshake_queued: bool,
    sender: ReliableSender,
    receiver: ReliableReceiver,
    outbound_plain: VecDeque<Vec<u8>>,
    outbound_plain_bytes: usize,
    received: VecDeque<Vec<u8>>,
    next_msg_id: u32,
    dead: Option<String>,
}

impl WssController {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            e2ee: E2eeSession::new(Role::Controller).map_err(|e| e.to_string())?,
            reassembler: Reassembler::new(),
            signaled_pub: None,
            cid: None,
            opened: false,
            handshake_queued: false,
            sender: ReliableSender::new(),
            receiver: ReliableReceiver::new(),
            outbound_plain: VecDeque::new(),
            outbound_plain_bytes: 0,
            received: VecDeque::new(),
            next_msg_id: 0,
            dead: None,
        })
    }

    /// Frames to send once the host is present: e2ee-pubkey (binding, no
    /// cid — relay stamps it) then relay-open.
    pub fn open_frames(&self) -> Vec<String> {
        vec![
            crate::controller::controller_e2ee_pubkey_frame(&self.e2ee.public_key_b64()),
            relay_open_frame(),
        ]
    }

    pub fn cid(&self) -> Option<&str> {
        self.cid.as_deref()
    }

    /// relay-open-ack received: the host accepted the fallback channel.
    pub fn is_open(&self) -> bool {
        self.opened && self.dead.is_none()
    }

    pub fn is_connected(&self) -> bool {
        self.opened && self.e2ee.is_established() && self.dead.is_none()
    }

    pub fn dead_reason(&self) -> Option<&str> {
        self.dead.as_deref()
    }

    /// Explicit local close frame (no cid; relay stamps it).
    pub fn close_frame(&self, reason: &str) -> String {
        relay_close_frame(None, reason)
    }

    /// Queue plaintext terminal input. Sealed once E2EE is up and the
    /// reliable window has room; before that it waits in order. The queue
    /// is bounded: overflow is an explicit error, never a silent drop.
    pub fn send_input(&mut self, bytes: &[u8]) -> Result<(), String> {
        if let Some(reason) = &self.dead {
            return Err(reason.clone());
        }
        if self.outbound_plain_bytes + bytes.len() > MAX_QUEUED_PLAIN {
            return Err("relay input queue full (backpressure)".to_string());
        }
        self.outbound_plain_bytes += bytes.len();
        self.outbound_plain.push_back(bytes.to_vec());
        Ok(())
    }

    pub fn drain_received(&mut self) -> Vec<Vec<u8>> {
        self.received.drain(..).collect()
    }

    fn flush_outbound(&mut self) {
        if !self.opened || !self.handshake_queued || !self.e2ee.is_established() {
            return;
        }
        // Seal only while nothing is already queued behind the window, so
        // plaintext (not ciphertext) is what waits under backpressure.
        while self.sender.pending_len() == 0 {
            let Some(chunk) = self.outbound_plain.pop_front() else {
                break;
            };
            self.outbound_plain_bytes -= chunk.len();
            match self.e2ee.seal(&chunk) {
                Ok(sealed) => {
                    self.next_msg_id = self.next_msg_id.wrapping_add(1);
                    for wire in fragment(&sealed, self.next_msg_id) {
                        self.sender.queue(wire);
                    }
                }
                Err(e) => {
                    self.dead = Some(e.to_string());
                    return;
                }
            }
        }
    }

    fn on_payload(&mut self, payload: &[u8]) -> Result<(), String> {
        if !self.e2ee.is_established() {
            self.e2ee.accept_handshake(payload, self.signaled_pub).map_err(|e| e.to_string())?;
            return Ok(());
        }
        let Some(sealed) = self.reassembler.push(payload) else {
            return Ok(());
        };
        let plaintext = self.e2ee.open(&sealed).map_err(|e| e.to_string())?;
        self.received.push_back(plaintext);
        Ok(())
    }

    pub fn handle_signal(&mut self, msg: &SignalMsg) -> Vec<String> {
        self.handle_signal_at(msg, Instant::now())
    }

    /// Feed one signaling message from the host/relay; returns outbound
    /// frames (acks, handshake/input data, close on protocol violation).
    pub fn handle_signal_at(&mut self, msg: &SignalMsg, now: Instant) -> Vec<String> {
        if self.dead.is_some() {
            return Vec::new();
        }
        match msg {
            SignalMsg::RelayOpenAck { cid, v, caps } => {
                if *v != Some(RELAY_VERSION) || !caps.iter().any(|cap| cap == CAP_E2EE_V1) {
                    self.dead = Some("host relay-open-ack version/caps unsupported".to_string());
                    return vec![self.close_frame("unsupported relay version/caps")];
                }
                self.cid = cid.clone();
                self.opened = true;
                if !self.handshake_queued {
                    // First relay-data payload is our E2EE handshake (seq 0).
                    self.sender.queue(self.e2ee.handshake_frame());
                    self.handshake_queued = true;
                }
                self.flush_outbound();
                self.sender.drain(None, now)
            }
            SignalMsg::RelayData { cid, seq, data } => {
                if let (Some(mine), Some(theirs)) = (&self.cid, cid)
                    && mine != theirs
                {
                    return Vec::new(); // addressed to another controller
                }
                let (Some(seq), Some(data)) = (seq, data) else {
                    self.dead = Some("malformed relay-data frame".to_string());
                    return vec![self.close_frame("malformed relay-data frame")];
                };
                let wire = match decode_wire(data) {
                    Ok(wire) => wire,
                    Err(reason) => {
                        self.dead = Some(reason.clone());
                        return vec![self.close_frame(&reason)];
                    }
                };
                let delivered = match self.receiver.push(*seq, wire) {
                    Ok(delivered) => delivered,
                    Err(_) => {
                        return vec![relay_ack_frame(None, self.receiver.ack_value())];
                    }
                };
                for payload in &delivered {
                    if let Err(reason) = self.on_payload(payload) {
                        self.dead = Some(reason.clone());
                        return vec![self.close_frame(&reason)];
                    }
                }
                self.flush_outbound();
                let mut frames = vec![relay_ack_frame(None, self.receiver.ack_value())];
                frames.extend(self.sender.drain(None, now));
                frames
            }
            SignalMsg::RelayAck { ack, .. } => {
                if let Some(ack) = ack {
                    self.sender.on_ack(*ack);
                }
                self.flush_outbound();
                self.sender.drain(None, now)
            }
            SignalMsg::RelayClose { reason, .. } => {
                self.dead =
                    Some(reason.clone().unwrap_or_else(|| "host closed relay channel".to_string()));
                Vec::new()
            }
            SignalMsg::E2eePubkey { pubkey, .. } => {
                self.signaled_pub = decode_pubkey_b64(pubkey);
                if let (Some(signaled), Some(channel_pub)) =
                    (self.signaled_pub, self.e2ee.peer_public_key())
                    && signaled != channel_pub
                {
                    self.dead = Some("e2ee key binding mismatch (possible MITM)".to_string());
                    return vec![self.close_frame("e2ee key binding mismatch")];
                }
                Vec::new()
            }
            SignalMsg::PeerLeave { role, .. } if role == "host" => {
                self.dead = Some("host 离开".to_string());
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    pub fn poll(&mut self) -> Vec<String> {
        self.poll_at(Instant::now())
    }

    /// Drive retransmissions and queued input; call every loop tick.
    pub fn poll_at(&mut self, now: Instant) -> Vec<String> {
        if self.dead.is_some() {
            return Vec::new();
        }
        self.flush_outbound();
        self.sender.drain(None, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::MemoryBridge;
    use crate::signaling::parse_signal_msg;
    use std::sync::{Arc, Mutex};

    /// Bridge shared with the test: records inbound, echoes it back out.
    #[derive(Clone, Default)]
    struct EchoState {
        inbound: Vec<u8>,
        outbound: VecDeque<Vec<u8>>,
        disconnect: Option<String>,
    }
    struct EchoBridge(Arc<Mutex<EchoState>>);
    impl TerminalBridge for EchoBridge {
        fn push_inbound(&mut self, bytes: &[u8]) -> Result<(), crate::bridge::BridgeError> {
            let mut state = self.0.lock().unwrap();
            state.inbound.extend_from_slice(bytes);
            state.outbound.push_back(bytes.to_vec());
            Ok(())
        }
        fn drain_outbound(&mut self) -> Vec<Vec<u8>> {
            self.0.lock().unwrap().outbound.drain(..).collect()
        }
        fn on_disconnect(&mut self, reason: &str) {
            self.0.lock().unwrap().disconnect = Some(reason.to_string());
        }
        fn is_disconnected(&self) -> bool {
            self.0.lock().unwrap().disconnect.is_some()
        }
    }

    fn echo_host() -> (WssHost, Arc<Mutex<EchoState>>) {
        let state = Arc::new(Mutex::new(EchoState::default()));
        let shared = state.clone();
        let host = WssHost::new(Box::new(move |_cid| {
            Ok(Box::new(EchoBridge(shared.clone())) as Box<dyn TerminalBridge>)
        }));
        (host, state)
    }

    /// Relay simulation: stamp cid onto controller frames that lack one.
    fn stamp(frame: &str, cid: &str) -> SignalMsg {
        let mut value: serde_json::Value = serde_json::from_str(frame).unwrap();
        if value.get("cid").is_none() {
            value["cid"] = serde_json::json!(cid);
        }
        parse_signal_msg(&value.to_string()).unwrap()
    }

    fn parse(frame: &str) -> SignalMsg {
        parse_signal_msg(frame).unwrap()
    }

    /// Drive host+controller frame exchange until both settle (bounded).
    fn pump(host: &mut WssHost, ctrl: &mut WssController, now: Instant) {
        let mut to_host: Vec<String> = Vec::new();
        let mut to_ctrl: Vec<String> = Vec::new();
        for _ in 0..64 {
            to_host.extend(ctrl.poll_at(now));
            to_ctrl.extend(host.poll_at(now));
            if to_host.is_empty() && to_ctrl.is_empty() {
                break;
            }
            for frame in to_host.drain(..) {
                to_ctrl.extend(host.handle_signal_at(&stamp(&frame, "c1"), now));
            }
            for frame in to_ctrl.drain(..) {
                to_host.extend(ctrl.handle_signal_at(&parse(&frame), now));
            }
        }
    }

    fn established_pair() -> (WssHost, WssController, Arc<Mutex<EchoState>>, Instant) {
        let (mut host, state) = echo_host();
        let mut ctrl = WssController::new().unwrap();
        let now = Instant::now();
        let mut to_ctrl = Vec::new();
        for frame in ctrl.open_frames() {
            to_ctrl.extend(host.handle_signal_at(&stamp(&frame, "c1"), now));
        }
        // Host must answer pubkey, ack, then handshake data seq 0.
        let tags: Vec<String> = to_ctrl
            .iter()
            .map(|f| {
                serde_json::from_str::<serde_json::Value>(f).unwrap()["t"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(tags, vec!["e2ee-pubkey", "relay-open-ack", "relay-data"]);
        let ack: serde_json::Value = serde_json::from_str(&to_ctrl[1]).unwrap();
        assert_eq!(ack["cid"], "c1");
        assert_eq!(ack["v"], 1);
        assert_eq!(ack["caps"], serde_json::json!({"terminal-bare": true, "e2ee-v1": true}));
        let mut host_replies = Vec::new();
        for frame in to_ctrl {
            for reply in ctrl.handle_signal_at(&parse(&frame), now) {
                host_replies.extend(host.handle_signal_at(&stamp(&reply, "c1"), now));
            }
        }
        for frame in host_replies {
            ctrl.handle_signal_at(&parse(&frame), now);
        }
        pump(&mut host, &mut ctrl, now);
        assert!(ctrl.is_connected(), "controller connected: {:?}", ctrl.dead_reason());
        assert_eq!(host.peer_count(), 1);
        (host, ctrl, state, now)
    }

    #[test]
    fn relay_echo_roundtrip_over_e2ee() {
        let (mut host, mut ctrl, state, now) = established_pair();
        ctrl.send_input(b"echo hello\n").unwrap();
        pump(&mut host, &mut ctrl, now);
        assert_eq!(state.lock().unwrap().inbound, b"echo hello\n");
        let received: Vec<u8> = ctrl.drain_received().concat();
        assert_eq!(received, b"echo hello\n");
    }

    #[test]
    fn reliable_layer_reorders_dedups_and_acks_cumulatively() {
        let mut receiver = ReliableReceiver::new();
        assert!(receiver.push(1, b"b".to_vec()).unwrap().is_empty());
        assert_eq!(receiver.ack_value(), 0);
        assert_eq!(receiver.push(0, b"a".to_vec()).unwrap(), vec![b"a".to_vec(), b"b".to_vec()]);
        assert_eq!(receiver.ack_value(), 2);
        // Duplicates deliver nothing again.
        assert!(receiver.push(0, b"a".to_vec()).unwrap().is_empty());
        assert!(receiver.push(1, b"b".to_vec()).unwrap().is_empty());
        // Out of window is rejected, not buffered.
        assert!(receiver.push(2 + RELAY_WINDOW as u64, b"x".to_vec()).is_err());
        assert_eq!(receiver.ack_value(), 2);
    }

    #[test]
    fn reliable_sender_window_and_retransmit() {
        let now = Instant::now();
        let mut sender = ReliableSender::new();
        for i in 0..(RELAY_WINDOW + 3) {
            sender.queue(vec![i as u8]);
        }
        let frames = sender.drain(Some("c1"), now);
        assert_eq!(frames.len(), RELAY_WINDOW);
        assert!(sender.window_full());
        assert_eq!(sender.pending_len(), 3);
        // No retransmit before 1s, all unacked retransmit after.
        assert!(sender.drain(Some("c1"), now + Duration::from_millis(999)).is_empty());
        let resent = sender.drain(Some("c1"), now + RELAY_RETRANSMIT_AFTER);
        assert_eq!(resent.len(), RELAY_WINDOW);
        // Cumulative ack frees window space for the queued remainder.
        assert!(sender.on_ack(RELAY_WINDOW as u64));
        let frames = sender.drain(Some("c1"), now + RELAY_RETRANSMIT_AFTER);
        assert_eq!(frames.len(), 3);
        assert!(!sender.on_ack(10_000), "ack beyond sent is invalid");
    }

    #[test]
    fn dropped_frame_retransmits_and_delivers_once() {
        let (mut host, mut ctrl, state, now) = established_pair();
        ctrl.send_input(b"lost once\n").unwrap();
        let frames = ctrl.poll_at(now);
        let data: Vec<&String> = frames.iter().filter(|f| f.contains("relay-data")).collect();
        assert_eq!(data.len(), 1);
        // Drop it: host sees nothing, no retransmit before 1s.
        assert!(ctrl.poll_at(now + Duration::from_millis(500)).is_empty());
        assert!(state.lock().unwrap().inbound.is_empty());
        // After 1s the same seq is retransmitted; deliver it twice (the
        // original was only delayed) and the bridge must see it once.
        let resent = ctrl.poll_at(now + RELAY_RETRANSMIT_AFTER);
        assert_eq!(resent.len(), 1);
        assert_eq!(resent[0], *data[0]);
        for _ in 0..2 {
            for reply in host.handle_signal_at(&stamp(&resent[0], "c1"), now) {
                ctrl.handle_signal_at(&parse(&reply), now);
            }
        }
        assert_eq!(state.lock().unwrap().inbound, b"lost once\n");
        // Ack landed: nothing left to retransmit.
        assert!(ctrl.poll_at(now + Duration::from_secs(5)).is_empty());
    }

    #[test]
    fn open_validation_rejects_unauthorized_and_bad_caps() {
        let (mut host, _state) = echo_host();
        let now = Instant::now();
        // No cid: not relay-injected, refused silently (unanswerable).
        let frames = host.handle_signal_at(&parse(&relay_open_frame()), now);
        assert!(frames.is_empty());
        assert_eq!(host.peer_count(), 0);
        // Wrong version: explicit close + kick, no peer.
        let frames = host.handle_signal_at(
            &parse(r#"{"t":"relay-open","v":2,"caps":{"e2ee-v1":true},"cid":"c9"}"#),
            now,
        );
        assert_eq!(frames.len(), 2);
        assert!(frames[0].contains("relay-close"));
        assert!(frames[1].contains("kick"));
        assert_eq!(host.peer_count(), 0);
        // Caps without e2ee-v1: refused the same way.
        let frames = host.handle_signal_at(
            &parse(r#"{"t":"relay-open","v":1,"caps":{"terminal-bare":true},"cid":"c9"}"#),
            now,
        );
        assert!(frames[0].contains("relay-close"));
        assert_eq!(host.peer_count(), 0);
    }

    #[test]
    fn malformed_and_unknown_data_rejected() {
        let (mut host, _state) = echo_host();
        let now = Instant::now();
        // Unknown cid: relay-close unknown-cid, no kick (may re-open).
        let frames = host.handle_signal_at(
            &parse(r#"{"t":"relay-data","cid":"ghost","seq":0,"data":"AA=="}"#),
            now,
        );
        assert_eq!(frames.len(), 1);
        assert!(frames[0].contains("unknown-cid"));
        // Known peer + bad base64: peer killed with close + kick.
        let ctrl = WssController::new().unwrap();
        for frame in ctrl.open_frames() {
            host.handle_signal_at(&stamp(&frame, "c1"), now);
        }
        assert_eq!(host.peer_count(), 1);
        let frames = host.handle_signal_at(
            &parse(r#"{"t":"relay-data","cid":"c1","seq":0,"data":"!!!not-base64!!!"}"#),
            now,
        );
        assert!(frames[0].contains("relay-close"));
        assert!(frames[1].contains("kick"));
        assert_eq!(host.peer_count(), 0);
    }

    #[test]
    fn pubkey_binding_mismatch_kills_peer() {
        let (mut host, state) = echo_host();
        let now = Instant::now();
        let mut ctrl = WssController::new().unwrap();
        // Controller announces a pubkey that is not its handshake key.
        let frames = vec![
            crate::controller::controller_e2ee_pubkey_frame(
                &base64::engine::general_purpose::STANDARD.encode([7u8; 32]),
            ),
            relay_open_frame(),
        ];
        let mut to_ctrl = Vec::new();
        for frame in frames {
            to_ctrl.extend(host.handle_signal_at(&stamp(&frame, "c1"), now));
        }
        assert_eq!(host.peer_count(), 1);
        let mut killed = Vec::new();
        for frame in to_ctrl {
            for reply in ctrl.handle_signal_at(&parse(&frame), now) {
                killed.extend(host.handle_signal_at(&stamp(&reply, "c1"), now));
            }
        }
        assert_eq!(host.peer_count(), 0);
        assert!(killed.iter().any(|f| f.contains("relay-close")));
        assert!(state.lock().unwrap().disconnect.is_some());
    }

    #[test]
    fn window_full_pauses_bridge_reads_without_dropping() {
        let (mut host, mut ctrl, state, now) = established_pair();
        // Queue more outbound chunks than the window, without acking.
        {
            let mut guard = state.lock().unwrap();
            for i in 0..(RELAY_WINDOW + 5) {
                guard.outbound.push_back(format!("chunk-{i}\n").into_bytes());
            }
        }
        let frames = host.poll_at(now);
        let data = frames.iter().filter(|f| f.contains("relay-data")).count();
        assert_eq!(data, RELAY_WINDOW);
        assert_eq!(host.backlog("c1"), Some(RELAY_WINDOW + 5));
        // Controller receives the window; its acks are withheld (lost), so
        // the host window stays full.
        let mut withheld_acks = Vec::new();
        for frame in &frames {
            withheld_acks.extend(ctrl.handle_signal_at(&parse(frame), now));
        }
        // New bridge output is not read while payloads queue behind window.
        state.lock().unwrap().outbound.push_back(b"late\n".to_vec());
        let frames = host.poll_at(now);
        assert!(frames.is_empty(), "no new frames while window full: {frames:?}");
        assert_eq!(state.lock().unwrap().outbound.len(), 1, "byte stays in bridge");
        // The withheld acks finally land; host releases the queued rest,
        // then reads the late chunk from the bridge. Nothing dropped.
        let mut to_ctrl = Vec::new();
        for ack in withheld_acks {
            to_ctrl.extend(host.handle_signal_at(&stamp(&ack, "c1"), now));
        }
        for frame in to_ctrl {
            ctrl.handle_signal_at(&parse(&frame), now);
        }
        pump(&mut host, &mut ctrl, now);
        let received: Vec<u8> = ctrl.drain_received().concat();
        let text = String::from_utf8(received).unwrap();
        assert!(text.contains("chunk-0\n"));
        assert!(text.contains(&format!("chunk-{}\n", RELAY_WINDOW + 4)));
        assert!(text.ends_with("late\n"), "order preserved: {text:?}");
    }

    #[test]
    fn relay_close_and_peer_leave_notify_bridge() {
        let (mut host, ctrl, state, now) = established_pair();
        let frames = host.handle_signal_at(&stamp(&ctrl.close_frame("user closed"), "c1"), now);
        assert!(frames.is_empty());
        assert_eq!(host.peer_count(), 0);
        assert_eq!(state.lock().unwrap().disconnect.as_deref(), Some("user closed"));
        // MemoryBridge factory path also constructs (factory reuse smoke).
        let mut host2 = WssHost::new(Box::new(|_cid| {
            Ok(Box::new(MemoryBridge::default()) as Box<dyn TerminalBridge>)
        }));
        host2.handle_signal_at(
            &parse(r#"{"t":"relay-open","v":1,"caps":{"e2ee-v1":true},"cid":"x"}"#),
            now,
        );
        assert_eq!(host2.peer_count(), 1);
        host2.shutdown("gate closed");
        assert_eq!(host2.peer_count(), 0);
    }
}
