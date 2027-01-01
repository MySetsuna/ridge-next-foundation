//! WebRTC host peers (CHG-067, remote increment 4).
//!
//! Contract: ridge-cloud protocol §5.2/§5.3/§7. The host is always the
//! answerer and keeps one PeerConnection + independent E2EE session per
//! controller cid. Library selection: `str0m` (sans-IO, no threads/async)
//! fits the kernel's blocking-thread model (ureq/tungstenite) and keeps
//! tokio out of both entries; the `webrtc` crate would pull a large async
//! stack for the same DataChannel. str0m does no ICE gathering itself, so
//! host candidates come from the bound UDP socket and server-reflexive
//! candidates from a minimal STUN binding exchange against the §5.2
//! ice-servers list. CHG-076 adds TURN relay allocation: when the list
//! carries TURN entries the host allocates a relay candidate and
//! encapsulates str0m traffic to/from it in Send/Data indications.

use std::collections::HashMap;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};

use crate::bridge::TerminalBridge;
use crate::cloud::IceServer;
use crate::e2ee::{E2eeSession, Reassembler, Role, decode_pubkey_b64, fragment};
use crate::signaling::{SignalMsg, answer_frame, e2ee_pubkey_frame, ice_frame, kick_frame};

/// Factory for the terminal bridge of a newly negotiated controller.
/// Increment 5 mounts a real PTY session; tests use the memory bridge.
pub type BridgeFactory = Box<dyn FnMut(&str) -> Result<Box<dyn TerminalBridge>, String> + Send>;

struct Peer {
    rtc: Rtc,
    socket: UdpSocket,
    local_addr: SocketAddr,
    channel: Option<ChannelId>,
    e2ee: E2eeSession,
    reassembler: Reassembler,
    signaled_pub: Option<[u8; 32]>,
    handshake_sent: bool,
    bridge: Box<dyn TerminalBridge>,
    next_msg_id: u32,
    next_timeout: Instant,
    dead: Option<String>,
    turn: Option<TurnAlloc>,
    notes: Vec<String>,
    udp_rx: u64,
}

impl Peer {
    fn channel_write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let cid = self.channel.ok_or("data channel not open")?;
        let mut channel = self.rtc.channel(cid).ok_or("data channel gone")?;
        channel.write(true, bytes).map_err(|e| format!("channel write: {e:?}"))?;
        Ok(())
    }

    fn on_channel_data(&mut self, data: &[u8]) -> Result<(), String> {
        if !self.e2ee.is_established() {
            // §7.1: first binary message must be the handshake; §7.3 binding
            // enforced when the signaling-side key already arrived.
            self.e2ee.accept_handshake(data, self.signaled_pub).map_err(|e| e.to_string())?;
            return Ok(());
        }
        let Some(sealed) = self.reassembler.push(data) else {
            return Ok(()); // fragment pending or dropped bad frame (§7.2a)
        };
        let plaintext = self.e2ee.open(&sealed).map_err(|e| e.to_string())?;
        // A whole-chunk resize frame resizes the PTY grid; it is never
        // typed into the shell.
        if let Some((cols, rows)) = crate::e2ee::parse_resize_frame(&plaintext) {
            return self.bridge.resize(cols, rows).map_err(|e| e.to_string());
        }
        // Never silently drop: backpressure/disconnect kills the peer with
        // an explicit reason instead of losing terminal input bytes.
        self.bridge.push_inbound(&plaintext).map_err(|e| e.to_string())
    }

    fn drain_outputs(&mut self) {
        loop {
            match self.rtc.poll_output() {
                Ok(Output::Transmit(t)) => {
                    // CHG-076: packets sourced from the relay address go
                    // through TURN encapsulation, everything else direct.
                    if let Some(turn) = self.turn.as_mut()
                        && t.source == turn.relay_addr
                    {
                        turn.send_data(&self.socket, t.destination, &t.contents);
                    } else {
                        let _ = self.socket.send_to(&t.contents, t.destination);
                    }
                }
                Ok(Output::Timeout(t)) => {
                    self.next_timeout = t;
                    return;
                }
                Ok(Output::Event(event)) => match event {
                    Event::ChannelOpen(cid, label) => {
                        if label == "ridge" || self.channel.is_none() {
                            self.channel = Some(cid);
                            if !self.handshake_sent {
                                let frame = self.e2ee.handshake_frame();
                                if self.channel_write(&frame).is_ok() {
                                    self.handshake_sent = true;
                                }
                            }
                        }
                    }
                    Event::ChannelData(data) => {
                        if let Err(reason) = self.on_channel_data(&data.data) {
                            self.dead = Some(reason);
                            return;
                        }
                    }
                    Event::IceConnectionStateChange(state) => {
                        self.notes.push(format!("ICE 状态 {state:?}"));
                        if state == IceConnectionState::Disconnected {
                            self.dead = Some("ice disconnected".to_string());
                            return;
                        }
                    }
                    _ => {}
                },
                Err(e) => {
                    self.dead = Some(format!("rtc poll: {e:?}"));
                    return;
                }
            }
        }
    }

    fn poll(&mut self, now: Instant) {
        if self.dead.is_some() {
            return;
        }
        if let Some(turn) = self.turn.as_mut() {
            turn.maybe_refresh(&self.socket, now);
        }
        // Inbound UDP.
        let mut buf = [0u8; 4096];
        loop {
            match self.socket.recv_from(&mut buf) {
                Ok((n, source)) => {
                    // CHG-076: unwrap TURN Data indications; ignore STUN
                    // responses (permission/refresh) from the TURN server.
                    let (source, destination, payload): (SocketAddr, SocketAddr, Vec<u8>) =
                        if let Some(turn) = self.turn.as_mut()
                            && source == turn.server
                        {
                            match parse_turn_data(&buf[..n]) {
                                Some((peer, data)) => {
                                    turn.ensure_permission(&self.socket, peer);
                                    (peer, turn.relay_addr, data)
                                }
                                None => continue,
                            }
                        } else {
                            (source, self.local_addr, buf[..n].to_vec())
                        };
                    self.udp_rx += 1;
                    if self.udp_rx == 1 {
                        self.notes.push(format!("收到首个 UDP 包（来自 {source}）"));
                    }
                    let input = Input::Receive(
                        now,
                        Receive {
                            proto: Protocol::Udp,
                            source,
                            destination,
                            contents: (&payload[..]).try_into().expect("datagram fits"),
                        },
                    );
                    if let Err(e) = self.rtc.handle_input(input) {
                        self.dead = Some(format!("rtc input: {e:?}"));
                        return;
                    }
                    self.drain_outputs();
                    if self.dead.is_some() {
                        return;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => {
                    self.dead = Some(format!("udp recv: {e}"));
                    return;
                }
            }
        }
        if now >= self.next_timeout {
            if let Err(e) = self.rtc.handle_input(Input::Timeout(now)) {
                self.dead = Some(format!("rtc timeout: {e:?}"));
                return;
            }
            self.drain_outputs();
        }
        // Outbound plaintext from the terminal bridge: seal + fragment.
        if self.channel.is_some() && self.e2ee.is_established() {
            for chunk in self.bridge.drain_outbound() {
                let sealed = match self.e2ee.seal(&chunk) {
                    Ok(s) => s,
                    Err(e) => {
                        self.dead = Some(e.to_string());
                        return;
                    }
                };
                self.next_msg_id = self.next_msg_id.wrapping_add(1);
                for wire in fragment(&sealed, self.next_msg_id) {
                    if let Err(reason) = self.channel_write(&wire) {
                        self.dead = Some(reason);
                        return;
                    }
                }
                self.drain_outputs();
            }
        }
    }
}

/// Host-side peer manager: one PeerConnection per controller cid (§5.3).
pub struct RtcHost {
    peers: HashMap<String, Peer>,
    ice_servers: Vec<IceServer>,
    bridge_factory: BridgeFactory,
    /// Diagnostic notes (CHG-074) drained by the signaling loop into
    /// on_note; never contains tokens or SDP bodies.
    notes: Vec<String>,
}

impl RtcHost {
    pub fn new(ice_servers: Vec<IceServer>, bridge_factory: BridgeFactory) -> Self {
        Self { peers: HashMap::new(), ice_servers, bridge_factory, notes: Vec::new() }
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    /// Drain diagnostic notes accumulated since the last call (CHG-074).
    pub fn drain_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn stun_servers(&self) -> Vec<String> {
        // CHG-075: public STUN (Google) is unreachable from some networks,
        // leaving only a private host candidate. The cloud TURN server
        // (coturn) answers STUN binding on the same host:port, so derive a
        // stun: fallback from every turn:/turns: URL (query stripped).
        let mut servers: Vec<String> = Vec::new();
        for url in self.ice_servers.iter().flat_map(|s| &s.urls) {
            if url.starts_with("stun:") {
                servers.push(url.clone());
            } else if let Some(rest) =
                url.strip_prefix("turn:").or_else(|| url.strip_prefix("turns:"))
            {
                let host_port = rest.split('?').next().unwrap_or(rest);
                let derived = format!("stun:{host_port}");
                if !servers.contains(&derived) {
                    servers.push(derived);
                }
            }
        }
        servers
    }

    /// Feed one signaling message; returns outbound signaling frames (JSON
    /// text) to send back over the WS, cid-addressed per §5.3.
    pub fn handle_signal(&mut self, msg: &SignalMsg) -> Vec<String> {
        match msg {
            SignalMsg::Offer { sdp, cid: Some(cid) } => {
                self.notes.push(format!("收到 offer（cid {cid}，sdp {} 字节）", sdp.len()));
                match self.accept_offer(cid, sdp) {
                    Ok(frames) => frames,
                    Err(reason) => {
                        self.notes.push(format!("offer 处理失败（cid {cid}）：{reason}"));
                        self.remove_peer(cid, &reason);
                        vec![kick_frame(cid)]
                    }
                }
            }
            SignalMsg::Ice { candidate: Some(candidate), cid: Some(cid) } => {
                self.notes.push(format!(
                    "收到远端 ice candidate（cid {cid}，typ {}）",
                    candidate_kind(candidate)
                ));
                if let Some(peer) = self.peers.get_mut(cid) {
                    match Candidate::from_sdp_string(candidate) {
                        Ok(c) => {
                            let addr = c.addr();
                            if let Some(turn) = peer.turn.as_mut() {
                                turn.ensure_permission(&peer.socket, addr);
                            }
                            peer.rtc.add_remote_candidate(c);
                            peer.drain_outputs();
                        }
                        Err(e) => {
                            self.notes.push(format!("远端 ice 解析失败（cid {cid}）：{e:?}"));
                        }
                    }
                }
                Vec::new()
            }
            SignalMsg::Ice { candidate: None, cid: Some(cid) } => {
                self.notes.push(format!("收到远端 ice 结束帧（cid {cid}）"));
                Vec::new()
            }
            SignalMsg::E2eePubkey { pubkey, cid: Some(cid) } => {
                if let Some(peer) = self.peers.get_mut(cid) {
                    peer.signaled_pub = decode_pubkey_b64(pubkey);
                    // §7.3: key arriving after the handshake still binds.
                    if let (Some(signaled), Some(channel_pub)) =
                        (peer.signaled_pub, peer.e2ee.peer_public_key())
                        && signaled != channel_pub
                    {
                        let cid = cid.clone();
                        self.remove_peer(&cid, "e2ee key binding mismatch (possible MITM)");
                        return vec![kick_frame(&cid)];
                    }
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

    fn accept_offer(&mut self, cid: &str, sdp: &str) -> Result<Vec<String>, String> {
        // Re-offer from the same cid replaces the old peer (§5.3 reconnect).
        self.remove_peer(cid, "replaced by new offer");
        let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("udp bind: {e}"))?;
        socket.set_nonblocking(true).map_err(|e| format!("udp nonblocking: {e}"))?;
        let bound = socket.local_addr().map_err(|e| e.to_string())?;
        let local_ip = outbound_ip().unwrap_or(bound.ip());
        let local_addr = SocketAddr::new(local_ip, bound.port());

        let mut rtc = Rtc::builder()
            .set_crypto_provider(if cfg!(windows) {
                str0m::config::CryptoProvider::WinCrypto
            } else {
                str0m::config::CryptoProvider::OpenSsl
            })
            .build();
        let mut local_candidates: Vec<String> = Vec::new();
        if let Ok(c) = Candidate::host(local_addr, "udp") {
            local_candidates.push(c.to_sdp_string());
            rtc.add_local_candidate(c);
        }
        let stun_list = self.stun_servers();
        if stun_list.is_empty() {
            self.notes.push("无 STUN 服务器（ice-servers 为空）· 仅 host candidate".to_string());
        }
        for stun in &stun_list {
            match stun_srflx(&socket, stun) {
                Some(srflx) => {
                    if let Ok(c) = Candidate::server_reflexive(srflx, local_addr, "udp") {
                        local_candidates.push(c.to_sdp_string());
                        rtc.add_local_candidate(c);
                    }
                    self.notes.push(format!("STUN srflx 成功（{stun}）"));
                }
                None => self.notes.push(format!("STUN srflx 失败（{stun}）")),
            }
        }
        // CHG-076: TURN relay candidate (browser may never trickle its
        // own candidates; relay gives it a public address to check).
        let mut turn: Option<TurnAlloc> = None;
        for server in &self.ice_servers {
            let (Some(username), Some(credential)) = (&server.username, &server.credential) else {
                continue;
            };
            for url in &server.urls {
                if !url.starts_with("turn:") {
                    continue;
                }
                match turn_allocate(&socket, url, username, credential) {
                    Ok(mut alloc) => {
                        // coturn drops relay traffic without a permission
                        // for the peer IP; the controller IP is unknown
                        // when it never trickles candidates, but a
                        // controller using relay on the same coturn
                        // sources checks from the TURN server IP itself.
                        alloc.ensure_permission(&socket, alloc.server);
                        if let Ok(c) = Candidate::relayed(alloc.relay_addr, "udp") {
                            local_candidates.push(c.to_sdp_string());
                            rtc.add_local_candidate(c);
                        }
                        self.notes.push(format!("TURN relay 分配成功（{}）", alloc.relay_addr));
                        turn = Some(alloc);
                        break;
                    }
                    Err(reason) => {
                        self.notes.push(format!("TURN relay 分配失败（{url}）：{reason}"));
                    }
                }
            }
            if turn.is_some() {
                break;
            }
        }
        let offer_candidates = sdp_candidates(sdp);
        if !offer_candidates.is_empty() {
            let kinds: Vec<&str> = offer_candidates.iter().map(|c| candidate_kind(c)).collect();
            self.notes.push(format!(
                "offer SDP 内 candidate {} 条（{}）",
                offer_candidates.len(),
                kinds.join(",")
            ));
        }
        let offer = str0m::change::SdpOffer::from_sdp_string(sdp)
            .map_err(|e| format!("offer sdp parse: {e:?}"))?;
        let answer =
            rtc.sdp_api().accept_offer(offer).map_err(|e| format!("accept offer: {e:?}"))?;

        let e2ee = E2eeSession::new(Role::Host).map_err(|e| e.to_string())?;
        let pubkey_frame = e2ee_pubkey_frame(&e2ee.public_key_b64(), cid);
        let bridge = (self.bridge_factory)(cid)?;
        let mut peer = Peer {
            rtc,
            socket,
            local_addr,
            channel: None,
            e2ee,
            reassembler: Reassembler::new(),
            signaled_pub: None,
            handshake_sent: false,
            bridge,
            next_msg_id: 0,
            next_timeout: Instant::now(),
            dead: None,
            turn,
            notes: Vec::new(),
            udp_rx: 0,
        };
        // CHG-076: explicitly apply offer-SDP candidates (some controllers
        // never trickle) and open TURN permissions for their IPs.
        for candidate in &offer_candidates {
            if let Ok(c) = Candidate::from_sdp_string(candidate) {
                let addr = c.addr();
                if let Some(turn) = peer.turn.as_mut() {
                    turn.ensure_permission(&peer.socket, addr);
                }
                peer.rtc.add_remote_candidate(c);
            }
        }
        peer.drain_outputs();
        self.peers.insert(cid.to_string(), peer);
        // CHG-074: trickle every local candidate as its own ice frame in
        // addition to riding in the answer SDP. Browser controllers count
        // and apply trickle frames; SDP-only candidates left them reporting
        // "received 0" and timing out on some stacks.
        let mut frames = vec![answer_frame(&answer.to_sdp_string(), cid)];
        for candidate in &local_candidates {
            frames.push(ice_frame(Some(candidate), cid));
        }
        frames.push(ice_frame(None, cid));
        frames.push(pubkey_frame);
        self.notes.push(format!(
            "answer 已生成（cid {cid}）· 本地 candidate {} 条已 trickle",
            local_candidates.len()
        ));
        Ok(frames)
    }

    fn remove_peer(&mut self, cid: &str, reason: &str) {
        if let Some(mut peer) = self.peers.remove(cid) {
            peer.bridge.on_disconnect(reason);
            peer.rtc.disconnect();
        }
    }

    /// Drive all peers (UDP in, timeouts, bridge out). Call regularly from
    /// the signaling loop tick; dead peers are torn down with their bridge
    /// notified. Returns cids disconnected during this poll with reasons.
    pub fn poll(&mut self) -> Vec<(String, String)> {
        let now = Instant::now();
        let mut dead = Vec::new();
        for (cid, peer) in self.peers.iter_mut() {
            peer.poll(now);
            for note in peer.notes.drain(..) {
                self.notes.push(format!("{note}（cid {cid}）"));
            }
            if let Some(reason) = &peer.dead {
                dead.push((cid.clone(), reason.clone()));
            }
        }
        for (cid, reason) in &dead {
            self.remove_peer(cid, reason);
        }
        dead
    }
}

/// Best-effort outbound local IP (no packet sent): connect a probe UDP
/// socket and read its local address.
pub(crate) fn outbound_ip() -> Option<std::net::IpAddr> {
    let probe = UdpSocket::bind("0.0.0.0:0").ok()?;
    probe.connect("8.8.8.8:53").ok()?;
    probe.local_addr().ok().map(|a| a.ip())
}

/// Minimal STUN binding exchange (RFC 5389) for a server-reflexive
/// candidate. Runs on the peer socket before the Rtc loop starts.
pub(crate) fn stun_srflx(socket: &UdpSocket, stun_url: &str) -> Option<SocketAddr> {
    let host_port = stun_url.strip_prefix("stun:")?;
    let server: SocketAddr = host_port.to_socket_addrs().ok()?.next()?;
    let mut txn = [0u8; 12];
    getrandom::fill(&mut txn).ok()?;
    let mut request = [0u8; 20];
    request[0..2].copy_from_slice(&0x0001u16.to_be_bytes()); // binding request
    request[4..8].copy_from_slice(&0x2112_A442u32.to_be_bytes());
    request[8..20].copy_from_slice(&txn);
    socket.set_nonblocking(false).ok()?;
    socket.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let result = (|| {
        socket.send_to(&request, server).ok()?;
        let mut buf = [0u8; 512];
        let (n, _) = socket.recv_from(&mut buf).ok()?;
        parse_stun_response(&buf[..n], &txn)
    })();
    let _ = socket.set_nonblocking(true);
    result
}

/// Parse XOR-MAPPED-ADDRESS (0x0020) or MAPPED-ADDRESS (0x0001) from a STUN
/// binding success response. Pure; unit-tested with crafted packets.
pub fn parse_stun_response(buf: &[u8], txn: &[u8; 12]) -> Option<SocketAddr> {
    if buf.len() < 20 || buf[0..2] != 0x0101u16.to_be_bytes() {
        return None;
    }
    if buf[8..20] != txn[..] {
        return None;
    }
    let len = u16::from_be_bytes(buf[2..4].try_into().ok()?) as usize;
    let mut offset = 20;
    let end = (20 + len).min(buf.len());
    while offset + 4 <= end {
        let attr_type = u16::from_be_bytes(buf[offset..offset + 2].try_into().ok()?);
        let attr_len = u16::from_be_bytes(buf[offset + 2..offset + 4].try_into().ok()?) as usize;
        let value = buf.get(offset + 4..offset + 4 + attr_len)?;
        if (attr_type == 0x0020 || attr_type == 0x0001) && value.len() >= 8 && value[1] == 0x01 {
            let mut port = u16::from_be_bytes(value[2..4].try_into().ok()?);
            let mut ip = [value[4], value[5], value[6], value[7]];
            if attr_type == 0x0020 {
                port ^= 0x2112;
                for (i, b) in ip.iter_mut().enumerate() {
                    *b ^= [0x21, 0x12, 0xA4, 0x42][i];
                }
            }
            return Some(SocketAddr::from((ip, port)));
        }
        offset += 4 + attr_len.div_ceil(4) * 4;
    }
    None
}

// ---- TURN relay allocation (CHG-076, RFC 5766) ----
//
// The browser controller may never trickle its own candidates (observed
// "sent 0" while host candidates were received), and the host NAT can
// filter checks to its srflx mapping. A relay candidate gives the
// controller a public address it can actively check; str0m packets whose
// source is the relay address are encapsulated in Send indications, and
// Data indications are unwrapped back into str0m. Permissions are created
// for every peer IP learned from the offer SDP / trickle / first Data
// indication, since coturn drops relay traffic without one.

struct TurnAlloc {
    server: SocketAddr,
    relay_addr: SocketAddr,
    username: String,
    realm: String,
    nonce: String,
    key: [u8; 16],
    refresh_at: Instant,
    permissions: std::collections::HashSet<std::net::IpAddr>,
}

const STUN_COOKIE: u32 = 0x2112_A442;

fn stun_attr(attr_type: u16, value: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&attr_type.to_be_bytes());
    out.extend_from_slice(&(value.len() as u16).to_be_bytes());
    out.extend_from_slice(value);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

fn xor_addr_value(addr: SocketAddr, txn: &[u8; 12]) -> Option<Vec<u8>> {
    let SocketAddr::V4(v4) = addr else { return None };
    let port = v4.port() ^ 0x2112;
    let ip = u32::from(*v4.ip()) ^ STUN_COOKIE;
    let _ = txn;
    let mut v = vec![0, 0x01];
    v.extend_from_slice(&port.to_be_bytes());
    v.extend_from_slice(&ip.to_be_bytes());
    Some(v)
}

fn parse_xor_addr(value: &[u8]) -> Option<SocketAddr> {
    if value.len() < 8 || value[1] != 0x01 {
        return None;
    }
    let port = u16::from_be_bytes(value[2..4].try_into().ok()?) ^ 0x2112;
    let ip = u32::from_be_bytes(value[4..8].try_into().ok()?) ^ STUN_COOKIE;
    Some(SocketAddr::from((std::net::Ipv4Addr::from(ip), port)))
}

fn stun_attrs(buf: &[u8]) -> Vec<(u16, Vec<u8>)> {
    let mut attrs = Vec::new();
    if buf.len() < 20 {
        return attrs;
    }
    let len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
    let end = (20 + len).min(buf.len());
    let mut offset = 20;
    while offset + 4 <= end {
        let attr_type = u16::from_be_bytes([buf[offset], buf[offset + 1]]);
        let attr_len = u16::from_be_bytes([buf[offset + 2], buf[offset + 3]]) as usize;
        let Some(value) = buf.get(offset + 4..offset + 4 + attr_len) else { break };
        attrs.push((attr_type, value.to_vec()));
        offset += 4 + attr_len.div_ceil(4) * 4;
    }
    attrs
}

fn stun_message(msg_type: u16, txn: &[u8; 12], attrs: &[u8], key: Option<&[u8; 16]>) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    let total_len = attrs.len() + if key.is_some() { 24 } else { 0 };
    let mut msg = Vec::with_capacity(20 + total_len);
    msg.extend_from_slice(&msg_type.to_be_bytes());
    msg.extend_from_slice(&(total_len as u16).to_be_bytes());
    msg.extend_from_slice(&STUN_COOKIE.to_be_bytes());
    msg.extend_from_slice(txn);
    msg.extend_from_slice(attrs);
    if let Some(key) = key {
        let mut mac = <Hmac<sha1::Sha1> as Mac>::new_from_slice(key).expect("hmac key");
        mac.update(&msg);
        let digest = mac.finalize().into_bytes();
        msg.extend_from_slice(&0x0008u16.to_be_bytes());
        msg.extend_from_slice(&20u16.to_be_bytes());
        msg.extend_from_slice(&digest);
    }
    msg
}

fn turn_key(username: &str, realm: &str, password: &str) -> [u8; 16] {
    use md5::{Digest, Md5};
    let mut hasher = Md5::new();
    hasher.update(format!("{username}:{realm}:{password}").as_bytes());
    hasher.finalize().into()
}

impl TurnAlloc {
    fn authed_attrs(&self, extra: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut attrs = Vec::new();
        stun_attr(0x0006, self.username.as_bytes(), &mut attrs);
        stun_attr(0x0014, self.realm.as_bytes(), &mut attrs);
        stun_attr(0x0015, self.nonce.as_bytes(), &mut attrs);
        for (t, v) in extra {
            stun_attr(*t, v, &mut attrs);
        }
        attrs
    }

    fn ensure_permission(&mut self, socket: &UdpSocket, peer: SocketAddr) {
        if !self.permissions.insert(peer.ip()) {
            return;
        }
        let mut txn = [0u8; 12];
        if getrandom::fill(&mut txn).is_err() {
            return;
        }
        let Some(xor) = xor_addr_value(peer, &txn) else { return };
        let attrs = self.authed_attrs(&[(0x0012, xor)]);
        let msg = stun_message(0x0008, &txn, &attrs, Some(&self.key));
        let _ = socket.send_to(&msg, self.server);
    }

    fn send_data(&mut self, socket: &UdpSocket, peer: SocketAddr, data: &[u8]) {
        self.ensure_permission(socket, peer);
        let mut txn = [0u8; 12];
        if getrandom::fill(&mut txn).is_err() {
            return;
        }
        let Some(xor) = xor_addr_value(peer, &txn) else { return };
        let mut attrs = Vec::new();
        stun_attr(0x0012, &xor, &mut attrs);
        stun_attr(0x0013, data, &mut attrs);
        let msg = stun_message(0x0016, &txn, &attrs, None);
        let _ = socket.send_to(&msg, self.server);
    }

    fn maybe_refresh(&mut self, socket: &UdpSocket, now: Instant) {
        if now < self.refresh_at {
            return;
        }
        self.refresh_at = now + Duration::from_secs(240);
        self.permissions.clear();
        let mut txn = [0u8; 12];
        if getrandom::fill(&mut txn).is_err() {
            return;
        }
        let attrs = self.authed_attrs(&[(0x000D, 600u32.to_be_bytes().to_vec())]);
        let msg = stun_message(0x0004, &txn, &attrs, Some(&self.key));
        let _ = socket.send_to(&msg, self.server);
    }
}

/// Parse a Data indication (0x0017) into (peer, payload). Pure.
pub fn parse_turn_data(buf: &[u8]) -> Option<(SocketAddr, Vec<u8>)> {
    if buf.len() < 20 || buf[0..2] != 0x0017u16.to_be_bytes() {
        return None;
    }
    let attrs = stun_attrs(buf);
    let peer = attrs.iter().find(|(t, _)| *t == 0x0012).and_then(|(_, v)| parse_xor_addr(v))?;
    let data = attrs.iter().find(|(t, _)| *t == 0x0013).map(|(_, v)| v.clone())?;
    Some((peer, data))
}

/// Allocate a TURN relay on the peer socket (blocking, pre-loop like
/// `stun_srflx`). Long-term credential from the §5.2 ice-servers entry.
fn turn_allocate(
    socket: &UdpSocket,
    server_url: &str,
    username: &str,
    credential: &str,
) -> Result<TurnAlloc, String> {
    let rest = server_url.strip_prefix("turn:").ok_or_else(|| "not a turn url".to_string())?;
    if rest.contains("transport=tcp") {
        return Err("tcp transport skipped".to_string());
    }
    let host_port = rest.split('?').next().unwrap_or(rest);
    let server: SocketAddr = host_port
        .to_socket_addrs()
        .map_err(|e| format!("turn resolve: {e}"))?
        .next()
        .ok_or_else(|| "turn resolve empty".to_string())?;
    socket.set_nonblocking(false).map_err(|e| e.to_string())?;
    socket.set_read_timeout(Some(Duration::from_secs(2))).map_err(|e| e.to_string())?;
    let result = (|| {
        let mut txn = [0u8; 12];
        getrandom::fill(&mut txn).map_err(|e| e.to_string())?;
        let mut attrs = Vec::new();
        stun_attr(0x0019, &[17, 0, 0, 0], &mut attrs); // REQUESTED-TRANSPORT udp
        let msg = stun_message(0x0003, &txn, &attrs, None);
        socket.send_to(&msg, server).map_err(|e| format!("turn send: {e}"))?;
        let mut buf = [0u8; 1024];
        let (n, _) = socket.recv_from(&mut buf).map_err(|e| format!("turn recv: {e}"))?;
        let resp = &buf[..n];
        let resp_type = u16::from_be_bytes([resp[0], resp[1]]);
        let resp_attrs = stun_attrs(resp);
        let (realm, nonce) = if resp_type == 0x0113 {
            let realm = resp_attrs
                .iter()
                .find(|(t, _)| *t == 0x0014)
                .map(|(_, v)| String::from_utf8_lossy(v).to_string())
                .unwrap_or_default();
            let nonce = resp_attrs
                .iter()
                .find(|(t, _)| *t == 0x0015)
                .map(|(_, v)| String::from_utf8_lossy(v).to_string())
                .unwrap_or_default();
            (realm, nonce)
        } else if resp_type == 0x0103 {
            (String::new(), String::new())
        } else {
            return Err(format!("turn allocate unexpected type {resp_type:#x}"));
        };
        let key = turn_key(username, &realm, credential);
        let relay_addr = if resp_type == 0x0103 {
            resp_attrs
                .iter()
                .find(|(t, _)| *t == 0x0016)
                .and_then(|(_, v)| parse_xor_addr(v))
                .ok_or_else(|| "turn allocate: no relayed address".to_string())?
        } else {
            let mut txn2 = [0u8; 12];
            getrandom::fill(&mut txn2).map_err(|e| e.to_string())?;
            let mut attrs = Vec::new();
            stun_attr(0x0006, username.as_bytes(), &mut attrs);
            stun_attr(0x0014, realm.as_bytes(), &mut attrs);
            stun_attr(0x0015, nonce.as_bytes(), &mut attrs);
            stun_attr(0x0019, &[17, 0, 0, 0], &mut attrs);
            let msg = stun_message(0x0003, &txn2, &attrs, Some(&key));
            socket.send_to(&msg, server).map_err(|e| format!("turn send: {e}"))?;
            let (n, _) = socket.recv_from(&mut buf).map_err(|e| format!("turn recv: {e}"))?;
            let resp = &buf[..n];
            let resp_type = u16::from_be_bytes([resp[0], resp[1]]);
            if resp_type != 0x0103 {
                let code = stun_attrs(resp)
                    .iter()
                    .find(|(t, _)| *t == 0x0009)
                    .and_then(|(_, v)| v.get(2..4).map(|c| (c[0] as u16) * 100 + c[1] as u16))
                    .unwrap_or(0);
                return Err(format!("turn allocate rejected type {resp_type:#x} code {code}"));
            }
            stun_attrs(resp)
                .iter()
                .find(|(t, _)| *t == 0x0016)
                .and_then(|(_, v)| parse_xor_addr(v))
                .ok_or_else(|| "turn allocate: no relayed address".to_string())?
        };
        Ok(TurnAlloc {
            server,
            relay_addr,
            username: username.to_string(),
            realm,
            nonce,
            key,
            refresh_at: Instant::now() + Duration::from_secs(240),
            permissions: std::collections::HashSet::new(),
        })
    })();
    let _ = socket.set_nonblocking(true);
    result
}

/// Candidate `typ` value from an SDP candidate string, for diagnostics.
fn candidate_kind(candidate: &str) -> &str {
    candidate
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .find(|w| w[0] == "typ")
        .map(|w| w[1])
        .unwrap_or("?")
}

/// Extract `a=candidate:` lines from an SDP body (CHG-076: some
/// controllers only carry candidates inside the offer, no trickle).
pub fn sdp_candidates(sdp: &str) -> Vec<String> {
    sdp.lines()
        .filter_map(|line| line.trim().strip_prefix("a="))
        .filter(|line| line.starts_with("candidate:"))
        .map(|line| line.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::MemoryBridge;

    #[test]
    fn stun_response_xor_mapped_parse() {
        let txn = [9u8; 12];
        // 203.0.113.7:54321 xor-mapped with magic cookie.
        let ip = [203 ^ 0x21, 0x12, 113 ^ 0xA4, 7 ^ 0x42];
        let port = 54321u16 ^ 0x2112;
        let mut buf = Vec::new();
        buf.extend_from_slice(&0x0101u16.to_be_bytes());
        buf.extend_from_slice(&12u16.to_be_bytes());
        buf.extend_from_slice(&0x2112_A442u32.to_be_bytes());
        buf.extend_from_slice(&txn);
        buf.extend_from_slice(&0x0020u16.to_be_bytes());
        buf.extend_from_slice(&8u16.to_be_bytes());
        buf.push(0);
        buf.push(0x01);
        buf.extend_from_slice(&port.to_be_bytes());
        buf.extend_from_slice(&ip);
        assert_eq!(
            parse_stun_response(&buf, &txn),
            Some(SocketAddr::from(([203, 0, 113, 7], 54321)))
        );
        assert_eq!(parse_stun_response(&buf, &[1u8; 12]), None);
        assert_eq!(parse_stun_response(&[0u8; 10], &txn), None);
    }

    #[test]
    fn ice_servers_parse_and_turn_flag() {
        let body = r#"{"ok":true,"data":{"iceServers":[{"urls":["stun:stun.l.google.com:19302"]},{"urls":["turn:turn.example.com:3478"],"username":"u","credential":"c"}]}}"#;
        let servers = crate::cloud::parse_ice_servers(body).unwrap();
        assert_eq!(servers.len(), 2);
        let host = RtcHost::new(
            servers,
            Box::new(|_| Ok(Box::new(MemoryBridge::default()) as Box<dyn TerminalBridge>)),
        );
        assert_eq!(
            host.stun_servers(),
            vec!["stun:stun.l.google.com:19302", "stun:turn.example.com:3478"]
        );
        assert_eq!(host.peer_count(), 0);
    }

    #[test]
    fn bad_offer_kicks_and_peer_leave_is_quiet() {
        let mut host = RtcHost::new(
            Vec::new(),
            Box::new(|_| Ok(Box::new(MemoryBridge::default()) as Box<dyn TerminalBridge>)),
        );
        let frames = host
            .handle_signal(&SignalMsg::Offer { sdp: "not an sdp".into(), cid: Some("c1".into()) });
        assert_eq!(frames.len(), 1);
        assert!(frames[0].contains("\"kick\""));
        assert_eq!(host.peer_count(), 0);
        let frames = host.handle_signal(&SignalMsg::PeerLeave {
            role: "controller".into(),
            cid: Some("c1".into()),
        });
        assert!(frames.is_empty());
        assert!(host.poll().is_empty());
    }
    #[test]
    fn loopback_p2p_datachannel_e2ee_bridge_roundtrip() {
        use crate::bridge::BridgeError;
        use crate::e2ee::{E2eeSession, Reassembler, Role, fragment};
        use std::sync::{Arc, Mutex};

        // Shared memory bridge the test can inspect (host side).
        struct SharedBridge(Arc<Mutex<MemoryBridge>>);
        impl TerminalBridge for SharedBridge {
            fn push_inbound(&mut self, bytes: &[u8]) -> Result<(), BridgeError> {
                self.0.lock().unwrap().push_inbound(bytes)
            }
            fn drain_outbound(&mut self) -> Vec<Vec<u8>> {
                self.0.lock().unwrap().drain_outbound()
            }
            fn on_disconnect(&mut self, reason: &str) {
                self.0.lock().unwrap().on_disconnect(reason)
            }
            fn is_disconnected(&self) -> bool {
                self.0.lock().unwrap().is_disconnected()
            }
        }
        let shared = Arc::new(Mutex::new(MemoryBridge::default()));
        let shared2 = shared.clone();
        let mut host = RtcHost::new(
            Vec::new(),
            Box::new(move |_| {
                Ok(Box::new(SharedBridge(shared2.clone())) as Box<dyn TerminalBridge>)
            }),
        );

        // Controller peer (str0m active side, like a browser would drive).
        let ctrl_socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        ctrl_socket.set_nonblocking(true).unwrap();
        let ctrl_addr = ctrl_socket.local_addr().unwrap();
        let mut ctrl = Rtc::builder()
            .set_crypto_provider(if cfg!(windows) {
                str0m::config::CryptoProvider::WinCrypto
            } else {
                str0m::config::CryptoProvider::OpenSsl
            })
            .build();
        ctrl.add_local_candidate(Candidate::host(ctrl_addr, "udp").unwrap());
        let mut change = ctrl.sdp_api();
        let ctrl_channel = change.add_channel("ridge".to_string());
        let (offer, pending) = change.apply().unwrap();

        // Offer -> host answer + trickle ice frames + e2ee-pubkey (CHG-074).
        let frames = host.handle_signal(&SignalMsg::Offer {
            sdp: offer.to_sdp_string(),
            cid: Some("c1".into()),
        });
        let parsed: Vec<serde_json::Value> =
            frames.iter().map(|f| serde_json::from_str(f).unwrap()).collect();
        let tags: Vec<&str> = parsed.iter().map(|f| f["t"].as_str().unwrap()).collect();
        assert_eq!(tags.first(), Some(&"answer"));
        assert_eq!(tags.last(), Some(&"e2ee-pubkey"));
        let ice_frames: Vec<&serde_json::Value> =
            parsed.iter().filter(|f| f["t"] == "ice").collect();
        assert!(ice_frames.len() >= 2, "host candidate + end-of-candidates trickle");
        assert!(ice_frames[0]["candidate"]["candidate"].as_str().unwrap().contains("typ host"));
        assert!(ice_frames.last().unwrap()["candidate"].is_null());
        assert!(ice_frames.iter().all(|f| f["cid"] == "c1"));
        let answer_json = &parsed[0];
        let answer =
            str0m::change::SdpAnswer::from_sdp_string(answer_json["sdp"].as_str().unwrap())
                .unwrap();
        ctrl.sdp_api().accept_answer(pending, answer).unwrap();
        let pubkey_json = parsed.last().unwrap();
        let host_signaled_pub =
            crate::e2ee::decode_pubkey_b64(pubkey_json["pubkey"].as_str().unwrap()).unwrap();

        // Controller E2EE session + signaling-side key to host.
        let mut ctrl_e2ee = E2eeSession::from_secret_bytes(Role::Controller, [21u8; 32]);
        host.handle_signal(&SignalMsg::E2eePubkey {
            pubkey: ctrl_e2ee.public_key_b64(),
            cid: Some("c1".into()),
        });

        let mut ctrl_reassembler = Reassembler::new();
        let mut ctrl_open = false;
        let mut handshake_sent = false;
        let mut received: Vec<u8> = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut input_sent = false;
        while Instant::now() < deadline {
            // Controller UDP in.
            let mut buf = [0u8; 2048];
            while let Ok((n, source)) = ctrl_socket.recv_from(&mut buf) {
                let input = Input::Receive(
                    Instant::now(),
                    Receive {
                        proto: Protocol::Udp,
                        source,
                        destination: ctrl_addr,
                        contents: (&buf[..n]).try_into().unwrap(),
                    },
                );
                let _ = ctrl.handle_input(input);
            }
            let _ = ctrl.handle_input(Input::Timeout(Instant::now()));
            // Controller outputs.
            loop {
                match ctrl.poll_output() {
                    Ok(Output::Transmit(t)) => {
                        let _ = ctrl_socket.send_to(&t.contents, t.destination);
                    }
                    Ok(Output::Timeout(_)) => break,
                    Ok(Output::Event(Event::ChannelOpen(cid, _))) => {
                        assert_eq!(cid, ctrl_channel);
                        ctrl_open = true;
                    }
                    Ok(Output::Event(Event::ChannelData(data))) => {
                        if !ctrl_e2ee.is_established() {
                            ctrl_e2ee
                                .accept_handshake(&data.data, Some(host_signaled_pub))
                                .unwrap();
                        } else if let Some(sealed) = ctrl_reassembler.push(&data.data) {
                            received.extend_from_slice(&ctrl_e2ee.open(&sealed).unwrap());
                        }
                    }
                    Ok(Output::Event(_)) => {}
                    Err(_) => break,
                }
            }
            if ctrl_open && !handshake_sent {
                let frame = ctrl_e2ee.handshake_frame();
                ctrl.channel(ctrl_channel).unwrap().write(true, &frame).unwrap();
                handshake_sent = true;
            }
            if ctrl_e2ee.is_established() && !input_sent {
                // Wait until host side also established (bridge gets input
                // only then); send once, host queues via bridge.
                let sealed = ctrl_e2ee.seal(b"echo hello\r").unwrap();
                for wire in fragment(&sealed, 1) {
                    ctrl.channel(ctrl_channel).unwrap().write(true, &wire).unwrap();
                }
                input_sent = true;
            }
            // Host drive.
            let dead = host.poll();
            assert!(dead.is_empty(), "host peer died: {dead:?}");
            if shared.lock().unwrap().take_inbound() == b"echo hello\r" {
                shared.lock().unwrap().queue_outbound(b"hello\r\n".to_vec());
                // Give the reply a chance to arrive.
                for _ in 0..200 {
                    host.poll();
                    let mut buf = [0u8; 2048];
                    while let Ok((n, source)) = ctrl_socket.recv_from(&mut buf) {
                        let input = Input::Receive(
                            Instant::now(),
                            Receive {
                                proto: Protocol::Udp,
                                source,
                                destination: ctrl_addr,
                                contents: (&buf[..n]).try_into().unwrap(),
                            },
                        );
                        let _ = ctrl.handle_input(input);
                    }
                    let _ = ctrl.handle_input(Input::Timeout(Instant::now()));
                    loop {
                        match ctrl.poll_output() {
                            Ok(Output::Transmit(t)) => {
                                let _ = ctrl_socket.send_to(&t.contents, t.destination);
                            }
                            Ok(Output::Timeout(_)) => break,
                            Ok(Output::Event(Event::ChannelData(data))) => {
                                if let Some(sealed) = ctrl_reassembler.push(&data.data) {
                                    received.extend_from_slice(&ctrl_e2ee.open(&sealed).unwrap());
                                }
                            }
                            Ok(Output::Event(_)) => {}
                            Err(_) => break,
                        }
                    }
                    if received == b"hello\r\n" {
                        return; // full roundtrip verified
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                panic!("reply not received, got {received:?}");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!(
            "loopback timed out: open={ctrl_open} established={} input_sent={input_sent}",
            ctrl_e2ee.is_established()
        );
    }

    #[test]
    fn sdp_candidates_extracted_and_kinds() {
        let sdp = "v=0\r\na=candidate:1 1 udp 2122260223 192.168.1.2 5000 typ host\r\na=candidate:2 1 udp 1686052607 203.0.113.7 6000 typ srflx raddr 192.168.1.2 rport 5000\r\na=end-of-candidates\r\n";
        let cands = sdp_candidates(sdp);
        assert_eq!(cands.len(), 2);
        assert_eq!(candidate_kind(&cands[0]), "host");
        assert_eq!(candidate_kind(&cands[1]), "srflx");
        assert!(sdp_candidates("v=0\r\n").is_empty());
    }

    #[test]
    fn turn_data_indication_roundtrip() {
        let peer = SocketAddr::from(([203, 0, 113, 7], 6000));
        let txn = [3u8; 12];
        let mut attrs = Vec::new();
        stun_attr(0x0012, &xor_addr_value(peer, &txn).unwrap(), &mut attrs);
        stun_attr(0x0013, b"hello-ice", &mut attrs);
        let msg = stun_message(0x0016, &txn, &attrs, None);
        // Data indication differs only in type byte.
        let mut data_msg = msg.clone();
        data_msg[1] = 0x17;
        let (got_peer, got_data) = parse_turn_data(&data_msg).unwrap();
        assert_eq!(got_peer, peer);
        assert_eq!(got_data, b"hello-ice");
        assert!(parse_turn_data(&msg).is_none());
    }

    #[test]
    fn turn_key_and_message_integrity_shape() {
        // RFC 5769 style shape check: MI attr present, length accounts it.
        let key = turn_key("user", "realm", "pass");
        let txn = [1u8; 12];
        let mut attrs = Vec::new();
        stun_attr(0x0019, &[17, 0, 0, 0], &mut attrs);
        let msg = stun_message(0x0003, &txn, &attrs, Some(&key));
        let len = u16::from_be_bytes([msg[2], msg[3]]) as usize;
        assert_eq!(msg.len(), 20 + len);
        assert_eq!(&msg[msg.len() - 24..msg.len() - 20], &[0, 8, 0, 20]);
    }
}
