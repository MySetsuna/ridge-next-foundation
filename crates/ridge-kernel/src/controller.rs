//! Controller-side kernel (CHG-068, remote increment 5).
//!
//! Contract: ridge-cloud `docs/ridge-cloud-protocol.md` §4.4 (`GET /devices`,
//! user JWT), §5.3 (controller signaling: `role=controller`, offer after
//! `welcome(peerPresent:true)` / `peer-join{role:host}`, `e2ee-pubkey`
//! without cid — the relay stamps it), §7 (DataChannel `label="ridge"` +
//! E2EE). The controller is always the offerer; the host answers.
//!
//! The kernel owns the connection; frontends project [`ControllerState`]
//! lines and move plaintext terminal bytes through the byte-stream seam
//! ([`RtcController::send_input`] / [`RtcController::drain_received`]).
//! Nothing here fabricates presence: no user JWT means no device list and
//! no connection attempt, reported honestly by the caller.

use std::collections::VecDeque;
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use str0m::channel::ChannelId;
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};

use crate::cloud::{CloudConfig, CloudDevice, CloudError, IceServer, parse_envelope};
use crate::e2ee::{E2eeSession, Reassembler, Role, decode_pubkey_b64, fragment};
use crate::rtc::{outbound_ip, stun_srflx};
use crate::signaling::{SignalMsg, is_fatal_error_code, parse_signal_msg};

// ---- §4.4 device list ----

/// `GET /devices` payload (§4.4): devices plus quota accounting.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct DeviceList {
    pub devices: Vec<CloudDevice>,
    pub quota: u32,
    #[serde(rename = "enabledCount")]
    pub enabled_count: u32,
}

/// Parse a `GET /devices` envelope body (pure, unit-tested).
pub fn parse_device_list(body: &str) -> Result<DeviceList, CloudError> {
    parse_envelope(body)
}

/// Fetch the account's devices with a user JWT (scope=user; a device token
/// cannot list devices). Blocking; run off the UI thread.
pub fn fetch_devices(
    config: &CloudConfig,
    user_token: &str,
    timeout: Duration,
) -> Result<DeviceList, CloudError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent
        .get(&config.api_url("/devices"))
        .header("Authorization", &format!("Bearer {user_token}"))
        .call()
        .map_err(|e| CloudError::Transport(e.to_string()))?;
    let status = response.status().as_u16();
    let text =
        response.body_mut().read_to_string().map_err(|e| CloudError::Transport(e.to_string()))?;
    if (200..300).contains(&status) {
        parse_device_list(&text)
    } else {
        match parse_envelope::<serde_json::Value>(&text) {
            Err(api @ CloudError::Api { .. }) => Err(api),
            _ => Err(CloudError::Http(status)),
        }
    }
}

/// Panel projection lines for the device list (pure). Parked devices are
/// labelled, never shown as connectable (§4.4: parked cannot be controlled).
pub fn device_lines(list: &DeviceList) -> Vec<String> {
    list.devices
        .iter()
        .map(|d| {
            if d.enabled {
                format!("{} · 可连接", d.name)
            } else {
                format!("{} · 已停用（parked，不可被控制）", d.name)
            }
        })
        .collect()
}

// ---- Controller state machine (pure) ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControllerState {
    /// No user JWT: honestly not connecting (login increment pending).
    NotLoggedIn,
    ConnectingSignaling {
        device: String,
    },
    /// In the room, host not present yet.
    WaitingHost {
        device: String,
    },
    /// Offer sent, negotiating ICE/DTLS/DataChannel.
    Negotiating {
        device: String,
    },
    /// relay-open sent, waiting for relay-open-ack (CHG-077 WSS fallback).
    RelayNegotiating {
        device: String,
    },
    /// DataChannel open, E2EE handshake in flight.
    E2eeHandshake {
        device: String,
    },
    Connected {
        device: String,
    },
    Disconnected {
        device: String,
        reason: String,
    },
    /// Fatal denial (4403 class / NOT_PREMIUM etc.); no silent retry.
    Denied {
        device: String,
        code: String,
    },
}

impl ControllerState {
    pub fn device(&self) -> Option<&str> {
        match self {
            ControllerState::NotLoggedIn => None,
            ControllerState::ConnectingSignaling { device }
            | ControllerState::WaitingHost { device }
            | ControllerState::Negotiating { device }
            | ControllerState::RelayNegotiating { device }
            | ControllerState::E2eeHandshake { device }
            | ControllerState::Connected { device }
            | ControllerState::Disconnected { device, .. }
            | ControllerState::Denied { device, .. } => Some(device),
        }
    }

    /// Whether an offer should be created now (§5.3: welcome with host
    /// present, or host peer-join, while waiting).
    pub fn should_offer(&self, msg: &SignalMsg) -> bool {
        matches!(
            self,
            ControllerState::WaitingHost { .. } | ControllerState::ConnectingSignaling { .. }
        ) && (matches!(msg, SignalMsg::Welcome { peer_present: true, .. })
            || matches!(msg, SignalMsg::PeerJoin { role, .. } if role == "host"))
    }

    pub fn on_msg(&self, msg: &SignalMsg) -> ControllerState {
        let Some(device) = self.device().map(|d| d.to_string()) else {
            return self.clone();
        };
        match msg {
            SignalMsg::Welcome { peer_present, .. } => {
                if *peer_present {
                    ControllerState::Negotiating { device }
                } else {
                    ControllerState::WaitingHost { device }
                }
            }
            SignalMsg::PeerJoin { role, .. } if role == "host" => {
                ControllerState::Negotiating { device }
            }
            SignalMsg::PeerLeave { role, .. } if role == "host" => {
                ControllerState::Disconnected { device, reason: "host 离开".into() }
            }
            SignalMsg::Error { code, .. } => {
                if is_fatal_error_code(code) || code == "NOT_PREMIUM" || code == "KICKED" {
                    ControllerState::Denied { device, code: code.clone() }
                } else {
                    ControllerState::Disconnected { device, reason: code.clone() }
                }
            }
            _ => self.clone(),
        }
    }

    pub fn on_channel_open(&self) -> ControllerState {
        match self.device() {
            Some(device) => ControllerState::E2eeHandshake { device: device.to_string() },
            None => self.clone(),
        }
    }

    pub fn on_e2ee_established(&self) -> ControllerState {
        match self.device() {
            Some(device) => ControllerState::Connected { device: device.to_string() },
            None => self.clone(),
        }
    }

    pub fn on_disconnect(&self, reason: &str) -> ControllerState {
        match self {
            ControllerState::NotLoggedIn | ControllerState::Denied { .. } => self.clone(),
            other => ControllerState::Disconnected {
                device: other.device().unwrap_or_default().to_string(),
                reason: reason.to_string(),
            },
        }
    }
}

/// Panel projection line (pure). Never carries a token.
pub fn controller_status_line(state: &ControllerState) -> String {
    match state {
        ControllerState::NotLoggedIn => {
            "未登录（无 user JWT）· 登录后显示账号设备并可连接，不伪造在线".to_string()
        }
        ControllerState::ConnectingSignaling { device } => format!("连接 {device} · 信令连接中…"),
        ControllerState::WaitingHost { device } => {
            format!("连接 {device} · 已入房，等待 host 上线（host 未在房）")
        }
        ControllerState::Negotiating { device } => format!("连接 {device} · WebRTC 协商中…"),
        ControllerState::RelayNegotiating { device } => {
            format!("连接 {device} · WSS relay 兜底协商中…")
        }
        ControllerState::E2eeHandshake { device } => {
            format!("连接 {device} · DataChannel 已开，E2EE 握手中…")
        }
        ControllerState::Connected { device } => format!("已连接 {device} · E2EE 终端通道已建立"),
        ControllerState::Disconnected { device, reason } => {
            format!("与 {device} 已断开（{reason}）· 远端 PTY 存活")
        }
        ControllerState::Denied { device, code } => {
            format!("连接 {device} 被拒（{code}）· 检查套餐/设备状态")
        }
    }
}

// ---- §5.3 controller signaling frames (no cid; relay stamps it) ----

pub fn offer_frame(sdp: &str) -> String {
    serde_json::json!({ "t": "offer", "sdp": sdp }).to_string()
}

pub fn controller_ice_frame(candidate: Option<&str>) -> String {
    let candidate = match candidate {
        Some(c) => serde_json::json!({ "candidate": c, "sdpMid": "0", "sdpMLineIndex": 0 }),
        None => serde_json::Value::Null,
    };
    serde_json::json!({ "t": "ice", "candidate": candidate }).to_string()
}

pub fn controller_e2ee_pubkey_frame(pubkey_b64: &str) -> String {
    serde_json::json!({ "t": "e2ee-pubkey", "pubkey": pubkey_b64 }).to_string()
}

fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Tenant signaling URL for the controller role (§5/§5.3). `cli` is the
/// stable instance id for same-instance supersede; the token is a
/// credential — callers must not log the returned URL.
pub fn controller_ws_url(device: &str, username: &str, user_token: &str, cli: &str) -> String {
    format!(
        "wss://{device}-{username}.9527127.xyz/ws?token={}&role=controller&cli={}",
        percent_encode(user_token),
        percent_encode(cli)
    )
}

// ---- Offerer PeerConnection + E2EE byte stream ----

/// One controller PeerConnection to one host device. Sans-IO like the host:
/// the owning thread feeds signaling messages and calls [`Self::poll`].
pub struct RtcController {
    rtc: Rtc,
    socket: UdpSocket,
    local_addr: SocketAddr,
    channel: ChannelId,
    channel_open: bool,
    e2ee: E2eeSession,
    reassembler: Reassembler,
    signaled_pub: Option<[u8; 32]>,
    handshake_sent: bool,
    pending: Option<str0m::change::SdpPendingOffer>,
    offer_sdp: Option<String>,
    received: VecDeque<Vec<u8>>,
    outbound_plain: VecDeque<Vec<u8>>,
    next_msg_id: u32,
    next_timeout: Instant,
    dead: Option<String>,
}

impl RtcController {
    /// Build the peer and its offer. Local host/srflx candidates ride in the
    /// offer SDP (gathered before offer creation, like the host answer), so
    /// no trickle frames are needed on this side either; remote trickle ICE
    /// from the host is still accepted.
    pub fn new(ice_servers: &[IceServer]) -> Result<Self, String> {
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
        if let Ok(c) = Candidate::host(local_addr, "udp") {
            rtc.add_local_candidate(c);
        }
        for stun in ice_servers.iter().flat_map(|s| &s.urls).filter(|u| u.starts_with("stun:")) {
            if let Some(srflx) = stun_srflx(&socket, stun)
                && let Ok(c) = Candidate::server_reflexive(srflx, local_addr, "udp")
            {
                rtc.add_local_candidate(c);
            }
        }
        let mut change = rtc.sdp_api();
        let channel = change.add_channel("ridge".to_string());
        let (offer, pending) = change.apply().ok_or("sdp offer creation failed")?;
        Ok(Self {
            rtc,
            socket,
            local_addr,
            channel,
            channel_open: false,
            e2ee: E2eeSession::new(Role::Controller).map_err(|e| e.to_string())?,
            reassembler: Reassembler::new(),
            signaled_pub: None,
            handshake_sent: false,
            pending: Some(pending),
            offer_sdp: Some(offer.to_sdp_string()),
            received: VecDeque::new(),
            outbound_plain: VecDeque::new(),
            next_msg_id: 0,
            next_timeout: Instant::now(),
            dead: None,
        })
    }

    /// Outbound signaling frames to send once the host is present: offer +
    /// E2EE public-key side channel (§5.3, no cid).
    pub fn offer_frames(&mut self) -> Vec<String> {
        match self.offer_sdp.take() {
            Some(sdp) => {
                vec![offer_frame(&sdp), controller_e2ee_pubkey_frame(&self.e2ee.public_key_b64())]
            }
            None => Vec::new(),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.channel_open && self.e2ee.is_established() && self.dead.is_none()
    }

    pub fn is_channel_open(&self) -> bool {
        self.channel_open
    }

    pub fn dead_reason(&self) -> Option<&str> {
        self.dead.as_deref()
    }

    /// Feed one signaling message from the host/relay.
    pub fn handle_signal(&mut self, msg: &SignalMsg) {
        match msg {
            SignalMsg::Answer { sdp, .. } => {
                if let Some(pending) = self.pending.take() {
                    match str0m::change::SdpAnswer::from_sdp_string(sdp) {
                        Ok(answer) => {
                            if let Err(e) = self.rtc.sdp_api().accept_answer(pending, answer) {
                                self.dead = Some(format!("accept answer: {e:?}"));
                            }
                        }
                        Err(e) => self.dead = Some(format!("answer sdp parse: {e:?}")),
                    }
                }
            }
            SignalMsg::Ice { candidate: Some(candidate), .. } => {
                if let Ok(c) = Candidate::from_sdp_string(candidate) {
                    self.rtc.add_remote_candidate(c);
                }
            }
            SignalMsg::E2eePubkey { pubkey, .. } => {
                self.signaled_pub = decode_pubkey_b64(pubkey);
                if let (Some(signaled), Some(channel_pub)) =
                    (self.signaled_pub, self.e2ee.peer_public_key())
                    && signaled != channel_pub
                {
                    self.dead = Some("e2ee key binding mismatch (possible MITM)".into());
                }
            }
            SignalMsg::PeerLeave { role, .. } if role == "host" => {
                self.dead = Some("host 离开".into());
            }
            _ => {}
        }
        self.drain_outputs();
    }

    /// Queue plaintext terminal input toward the host PTY. Bytes are sealed
    /// once E2EE is established; before that they wait in order (never
    /// silently dropped). A dead peer is an explicit error.
    pub fn send_input(&mut self, bytes: &[u8]) -> Result<(), String> {
        if let Some(reason) = &self.dead {
            return Err(reason.clone());
        }
        self.outbound_plain.push_back(bytes.to_vec());
        self.flush_outbound();
        Ok(())
    }

    /// Take decrypted PTY output chunks received from the host.
    pub fn drain_received(&mut self) -> Vec<Vec<u8>> {
        self.received.drain(..).collect()
    }

    fn channel_write(&mut self, bytes: &[u8]) -> Result<(), String> {
        let mut channel = self.rtc.channel(self.channel).ok_or("data channel gone")?;
        channel.write(true, bytes).map(|_| ()).map_err(|e| format!("channel write: {e:?}"))
    }

    fn flush_outbound(&mut self) {
        if !self.channel_open {
            return;
        }
        if !self.handshake_sent {
            let frame = self.e2ee.handshake_frame();
            if self.channel_write(&frame).is_ok() {
                self.handshake_sent = true;
            } else {
                return;
            }
            self.drain_outputs();
        }
        if !self.e2ee.is_established() {
            return;
        }
        while let Some(chunk) = self.outbound_plain.pop_front() {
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
            if self.dead.is_some() {
                return;
            }
        }
    }

    fn on_channel_data(&mut self, data: &[u8]) -> Result<(), String> {
        if !self.e2ee.is_established() {
            self.e2ee.accept_handshake(data, self.signaled_pub).map_err(|e| e.to_string())?;
            return Ok(());
        }
        let Some(sealed) = self.reassembler.push(data) else {
            return Ok(());
        };
        let plaintext = self.e2ee.open(&sealed).map_err(|e| e.to_string())?;
        self.received.push_back(plaintext);
        Ok(())
    }

    fn drain_outputs(&mut self) {
        loop {
            match self.rtc.poll_output() {
                Ok(Output::Transmit(t)) => {
                    let _ = self.socket.send_to(&t.contents, t.destination);
                }
                Ok(Output::Timeout(t)) => {
                    self.next_timeout = t;
                    return;
                }
                Ok(Output::Event(event)) => match event {
                    Event::ChannelOpen(cid, _) if cid == self.channel => {
                        self.channel_open = true;
                    }
                    Event::ChannelData(data) => {
                        if let Err(reason) = self.on_channel_data(&data.data) {
                            self.dead = Some(reason);
                            return;
                        }
                    }
                    Event::IceConnectionStateChange(IceConnectionState::Disconnected) => {
                        self.dead = Some("ice disconnected".into());
                        return;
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

    /// Drive UDP in, timeouts and queued input out. Call regularly from the
    /// signaling loop tick.
    pub fn poll(&mut self) {
        if self.dead.is_some() {
            return;
        }
        let now = Instant::now();
        let mut buf = [0u8; 2048];
        loop {
            match self.socket.recv_from(&mut buf) {
                Ok((n, source)) => {
                    let input = Input::Receive(
                        now,
                        Receive {
                            proto: Protocol::Udp,
                            source,
                            destination: self.local_addr,
                            contents: (&buf[..n]).try_into().expect("datagram fits"),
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
        self.flush_outbound();
    }
}

// ---- Blocking controller loop for a kernel thread ----

/// Events projected to the frontend; plaintext bytes are the remote PTY
/// output stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControllerEvent {
    State(ControllerState),
    Received(Vec<u8>),
}

/// Blocking controller session: signaling WS + offerer peer + E2EE, driven
/// on one kernel thread. `input_rx` carries plaintext terminal input from
/// the frontend; closing it ends the session. Returns the final state.
/// No reconnect loop: a controller attempt is explicit user action, and a
/// denial (premium/parked/kicked) must surface, not retry silently.
pub fn run_controller(
    config: &CloudConfig,
    username: &str,
    device: &str,
    user_token: &str,
    input_rx: std::sync::mpsc::Receiver<Vec<u8>>,
    mut on_event: impl FnMut(ControllerEvent),
) -> ControllerState {
    crate::ensure_crypto_provider();
    use tungstenite::Message;

    let mut state = ControllerState::ConnectingSignaling { device: device.to_string() };
    on_event(ControllerEvent::State(state.clone()));
    let ice_servers = crate::cloud::fetch_ice_servers(config, user_token, Duration::from_secs(8))
        .unwrap_or_default();
    let mut peer = match RtcController::new(&ice_servers) {
        Ok(peer) => peer,
        Err(reason) => {
            state = state.on_disconnect(&reason);
            on_event(ControllerEvent::State(state.clone()));
            return state;
        }
    };
    let url = controller_ws_url(device, username, user_token, "ridge-desktop");
    let (mut socket, _response) = match tungstenite::connect(&url) {
        Ok(pair) => pair,
        Err(e) => {
            state = state.on_disconnect(&format!("信令连接失败：{e}"));
            on_event(ControllerEvent::State(state.clone()));
            return state;
        }
    };
    if let tungstenite::stream::MaybeTlsStream::Rustls(stream) = socket.get_mut() {
        let _ = stream.get_mut().set_read_timeout(Some(Duration::from_millis(50)));
    }
    let mut offered = false;
    let mut last_ping = Instant::now();
    loop {
        // Frontend input -> peer (queued until E2EE is up).
        loop {
            match input_rx.try_recv() {
                Ok(bytes) => {
                    if let Err(reason) = peer.send_input(&bytes) {
                        state = state.on_disconnect(&reason);
                        on_event(ControllerEvent::State(state.clone()));
                        return state;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    let _ = socket.close(None);
                    state = state.on_disconnect("本端关闭");
                    on_event(ControllerEvent::State(state.clone()));
                    return state;
                }
            }
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                if let Ok(msg) = parse_signal_msg(&text) {
                    let offer_now = !offered && state.should_offer(&msg);
                    state = state.on_msg(&msg);
                    on_event(ControllerEvent::State(state.clone()));
                    peer.handle_signal(&msg);
                    if offer_now {
                        for frame in peer.offer_frames() {
                            if socket.send(Message::Text(frame)).is_err() {
                                state = state.on_disconnect("信令发送失败");
                                on_event(ControllerEvent::State(state.clone()));
                                return state;
                            }
                        }
                        offered = true;
                    }
                    if matches!(state, ControllerState::Denied { .. }) {
                        let _ = socket.close(None);
                        return state;
                    }
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(frame)) => {
                let code = frame.map(|f| u16::from(f.code)).unwrap_or(0);
                state = state.on_disconnect(&format!("信令关闭（{code}）"));
                on_event(ControllerEvent::State(state.clone()));
                return state;
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                if last_ping.elapsed() >= Duration::from_secs(30) {
                    if socket.send(Message::Ping(Vec::new())).is_err() {
                        state = state.on_disconnect("信令心跳失败");
                        on_event(ControllerEvent::State(state.clone()));
                        return state;
                    }
                    last_ping = Instant::now();
                }
            }
            Err(e) => {
                state = state.on_disconnect(&format!("信令读失败：{e}"));
                on_event(ControllerEvent::State(state.clone()));
                return state;
            }
        }
        let was_open = peer.is_channel_open();
        let was_connected = peer.is_connected();
        peer.poll();
        if !was_open && peer.is_channel_open() {
            state = state.on_channel_open();
            on_event(ControllerEvent::State(state.clone()));
        }
        if !was_connected && peer.is_connected() {
            state = state.on_e2ee_established();
            on_event(ControllerEvent::State(state.clone()));
        }
        for chunk in peer.drain_received() {
            on_event(ControllerEvent::Received(chunk));
        }
        if let Some(reason) = peer.dead_reason().map(|r| r.to_string()) {
            state = state.on_disconnect(&reason);
            on_event(ControllerEvent::State(state.clone()));
            let _ = socket.close(None);
            return state;
        }
    }
}

// ---- Blocking WSS relay controller loop (CHG-077) ----

/// Blocking controller session over the WSS relay fallback: same signaling
/// socket and event seam as [`run_controller`], but the terminal stream
/// rides `relay-open/data/ack/close` instead of a WebRTC DataChannel, for
/// networks where ICE gathers zero candidates. No reconnect loop, same
/// honesty rules as the WebRTC path.
pub fn run_controller_wss(
    config: &CloudConfig,
    username: &str,
    device: &str,
    user_token: &str,
    input_rx: std::sync::mpsc::Receiver<Vec<u8>>,
    on_event: impl FnMut(ControllerEvent),
) -> ControllerState {
    run_controller_wss_with_ws_url(config, username, device, user_token, None, input_rx, on_event)
}

/// Same relay controller loop with an explicit signaling WS URL override
/// (CHG-077 injection point for loopback fake-relay tests / self-hosted
/// relay). `None` keeps the production tenant URL; the override is never
/// logged (it may carry a token).
#[allow(clippy::too_many_arguments)]
pub fn run_controller_wss_with_ws_url(
    _config: &CloudConfig,
    username: &str,
    device: &str,
    user_token: &str,
    ws_url: Option<String>,
    input_rx: std::sync::mpsc::Receiver<Vec<u8>>,
    mut on_event: impl FnMut(ControllerEvent),
) -> ControllerState {
    crate::ensure_crypto_provider();
    use tungstenite::Message;

    let mut state = ControllerState::ConnectingSignaling { device: device.to_string() };
    on_event(ControllerEvent::State(state.clone()));
    let mut peer = match crate::wss::WssController::new() {
        Ok(peer) => peer,
        Err(reason) => {
            state = state.on_disconnect(&reason);
            on_event(ControllerEvent::State(state.clone()));
            return state;
        }
    };
    let url =
        ws_url.unwrap_or_else(|| controller_ws_url(device, username, user_token, "ridge-cli"));
    let (mut socket, _response) = match tungstenite::connect(&url) {
        Ok(pair) => pair,
        Err(e) => {
            state = state.on_disconnect(&format!("信令连接失败：{e}"));
            on_event(ControllerEvent::State(state.clone()));
            return state;
        }
    };
    crate::signaling::set_ws_read_timeout(&mut socket, Duration::from_millis(10));
    let mut open_sent = false;
    let mut last_ping = Instant::now();
    let mut last_state = state.clone();
    loop {
        // Frontend input -> peer (queued until E2EE is up).
        loop {
            match input_rx.try_recv() {
                Ok(bytes) => {
                    if let Err(reason) = peer.send_input(&bytes) {
                        state = state.on_disconnect(&reason);
                        on_event(ControllerEvent::State(state.clone()));
                        return state;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if open_sent {
                        let _ = socket.send(Message::Text(peer.close_frame("controller closed")));
                    }
                    let _ = socket.close(None);
                    state = state.on_disconnect("本端关闭");
                    on_event(ControllerEvent::State(state.clone()));
                    return state;
                }
            }
        }
        // Drain the whole burst each tick (same 20msg/s fix as the host).
        let mut burst: Vec<String> = Vec::new();
        let mut close_code: Option<u16> = None;
        let mut read_error: Option<String> = None;
        match socket.read() {
            Ok(Message::Text(text)) => burst.push(text.to_string()),
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(frame)) => {
                close_code = Some(frame.map(|f| u16::from(f.code)).unwrap_or(0));
            }
            Ok(_) => {}
            Err(e) if crate::signaling::is_read_timeout(&e) => {}
            Err(e) => read_error = Some(format!("信令读失败：{e}")),
        }
        if !burst.is_empty() && close_code.is_none() && read_error.is_none() {
            crate::signaling::set_ws_read_timeout(&mut socket, Duration::from_millis(2));
            for _ in 0..255 {
                match socket.read() {
                    Ok(Message::Text(text)) => burst.push(text.to_string()),
                    Ok(Message::Ping(payload)) => {
                        let _ = socket.send(Message::Pong(payload));
                    }
                    Ok(Message::Close(frame)) => {
                        close_code = Some(frame.map(|f| u16::from(f.code)).unwrap_or(0));
                        break;
                    }
                    Ok(_) => {}
                    Err(e) if crate::signaling::is_read_timeout(&e) => break,
                    Err(e) => {
                        read_error = Some(format!("信令读失败：{e}"));
                        break;
                    }
                }
            }
            crate::signaling::set_ws_read_timeout(&mut socket, Duration::from_millis(10));
        }
        for text in &burst {
            let Ok(msg) = parse_signal_msg(text) else {
                continue;
            };
            let host_present = matches!(&msg, SignalMsg::Welcome { peer_present: true, .. })
                || matches!(&msg, SignalMsg::PeerJoin { role, .. } if role == "host");
            if host_present && !open_sent {
                for frame in peer.open_frames() {
                    if socket.send(Message::Text(frame)).is_err() {
                        state = state.on_disconnect("信令发送失败");
                        on_event(ControllerEvent::State(state.clone()));
                        return state;
                    }
                }
                open_sent = true;
                state = ControllerState::RelayNegotiating { device: device.to_string() };
            } else if matches!(&msg, SignalMsg::Welcome { peer_present: false, .. }) && !open_sent {
                state = ControllerState::WaitingHost { device: device.to_string() };
            } else if matches!(msg, SignalMsg::PeerLeave { .. } | SignalMsg::Error { .. }) {
                state = state.on_msg(&msg);
            }
            for frame in peer.handle_signal(&msg) {
                if socket.send(Message::Text(frame)).is_err() {
                    state = state.on_disconnect("信令发送失败");
                    on_event(ControllerEvent::State(state.clone()));
                    return state;
                }
            }
            if peer.is_connected() {
                state = state.on_e2ee_established();
            } else if peer.is_open() && matches!(state, ControllerState::RelayNegotiating { .. }) {
                state = state.on_channel_open();
            }
            if state != last_state {
                on_event(ControllerEvent::State(state.clone()));
                last_state = state.clone();
            }
            if matches!(state, ControllerState::Denied { .. }) {
                let _ = socket.close(None);
                return state;
            }
        }
        if let Some(code) = close_code {
            state = state.on_disconnect(&format!("信令关闭（{code}）"));
            on_event(ControllerEvent::State(state.clone()));
            return state;
        }
        if let Some(reason) = read_error {
            state = state.on_disconnect(&reason);
            on_event(ControllerEvent::State(state.clone()));
            return state;
        }
        if last_ping.elapsed() >= Duration::from_secs(30) {
            if socket.send(Message::Ping(Vec::new())).is_err() {
                state = state.on_disconnect("信令心跳失败");
                on_event(ControllerEvent::State(state.clone()));
                return state;
            }
            last_ping = Instant::now();
        }
        for frame in peer.poll() {
            if socket.send(Message::Text(frame)).is_err() {
                state = state.on_disconnect("信令发送失败");
                on_event(ControllerEvent::State(state.clone()));
                return state;
            }
        }
        for chunk in peer.drain_received() {
            on_event(ControllerEvent::Received(chunk));
        }
        if let Some(reason) = peer.dead_reason().map(|r| r.to_string()) {
            state = state.on_disconnect(&reason);
            on_event(ControllerEvent::State(state.clone()));
            let _ = socket.close(None);
            return state;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::MemoryBridge;
    use crate::rtc::RtcHost;

    #[test]
    fn device_list_parses_and_projects_parked_honestly() {
        let body = r#"{"ok":true,"data":{"devices":[{"name":"my-laptop","createdAt":1700000000,"enabled":true},{"name":"old-pc","createdAt":1690000000,"enabled":false}],"quota":2,"enabledCount":1}}"#;
        let list = parse_device_list(body).unwrap();
        assert_eq!(list.devices.len(), 2);
        assert_eq!(list.quota, 2);
        assert_eq!(list.enabled_count, 1);
        let lines = device_lines(&list);
        assert!(lines[0].contains("可连接"));
        assert!(lines[1].contains("parked"));
        assert!(parse_device_list("not json").is_err());
        assert!(
            parse_device_list(r#"{"ok":false,"error":{"code":"UNAUTHORIZED","message":"x"}}"#)
                .is_err()
        );
    }

    #[test]
    fn controller_state_machine_follows_protocol() {
        let mut state = ControllerState::ConnectingSignaling { device: "my-laptop".into() };
        // Host absent: wait, no offer.
        let welcome_absent = SignalMsg::Welcome { room: "r".into(), peer_present: false };
        assert!(!state.should_offer(&welcome_absent));
        state = state.on_msg(&welcome_absent);
        assert!(matches!(state, ControllerState::WaitingHost { .. }));
        // Host joins: offer + negotiating.
        let join = SignalMsg::PeerJoin { role: "host".into(), cid: None };
        assert!(state.should_offer(&join));
        state = state.on_msg(&join);
        assert!(matches!(state, ControllerState::Negotiating { .. }));
        state = state.on_channel_open();
        assert!(matches!(state, ControllerState::E2eeHandshake { .. }));
        state = state.on_e2ee_established();
        assert!(matches!(state, ControllerState::Connected { .. }));
        assert!(controller_status_line(&state).contains("已连接"));
        // Premium denial is terminal, not a reconnect.
        let denied =
            state.on_msg(&SignalMsg::Error { code: "NOT_PREMIUM".into(), message: "no".into() });
        assert!(matches!(denied, ControllerState::Denied { .. }));
        assert!(matches!(denied.on_disconnect("x"), ControllerState::Denied { .. }));
        // Not logged in stays honest.
        assert!(controller_status_line(&ControllerState::NotLoggedIn).contains("未登录"));
    }

    #[test]
    fn controller_frames_have_no_cid() {
        for frame in [
            offer_frame("v=0"),
            controller_ice_frame(Some("candidate:1")),
            controller_ice_frame(None),
            controller_e2ee_pubkey_frame("AAAA"),
        ] {
            let value: serde_json::Value = serde_json::from_str(&frame).unwrap();
            assert!(value.get("cid").is_none(), "controller frame must not carry cid: {frame}");
        }
        let url = controller_ws_url("my-laptop", "alice", "tok en", "ridge-desktop");
        assert!(
            url.starts_with("wss://my-laptop-alice.9527127.xyz/ws?token=tok%20en&role=controller")
        );
    }

    #[test]
    fn controller_host_loopback_e2ee_byte_roundtrip() {
        use std::sync::{Arc, Mutex};
        struct SharedBridge(Arc<Mutex<MemoryBridge>>);
        impl crate::bridge::TerminalBridge for SharedBridge {
            fn push_inbound(&mut self, bytes: &[u8]) -> Result<(), crate::bridge::BridgeError> {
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
                Ok(Box::new(SharedBridge(shared2.clone()))
                    as Box<dyn crate::bridge::TerminalBridge>)
            }),
        );
        let mut controller = RtcController::new(&[]).unwrap();
        // Offer + pubkey frames go to the host as relay-stamped cid frames.
        let frames = controller.offer_frames();
        assert_eq!(frames.len(), 2);
        let offer: serde_json::Value = serde_json::from_str(&frames[0]).unwrap();
        let pubkey: serde_json::Value = serde_json::from_str(&frames[1]).unwrap();
        let host_frames = host.handle_signal(&SignalMsg::Offer {
            sdp: offer["sdp"].as_str().unwrap().to_string(),
            cid: Some("c1".into()),
        });
        host.handle_signal(&SignalMsg::E2eePubkey {
            pubkey: pubkey["pubkey"].as_str().unwrap().to_string(),
            cid: Some("c1".into()),
        });
        for frame in &host_frames {
            let msg = parse_signal_msg(frame).unwrap();
            controller.handle_signal(&msg);
        }
        controller.send_input(b"echo from controller\r").unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut replied = false;
        while Instant::now() < deadline {
            controller.poll();
            let dead = host.poll();
            assert!(dead.is_empty(), "host peer died: {dead:?}");
            assert!(
                controller.dead_reason().is_none(),
                "controller died: {:?}",
                controller.dead_reason()
            );
            if !replied && shared.lock().unwrap().take_inbound() == b"echo from controller\r" {
                shared.lock().unwrap().queue_outbound(b"host reply\r\n".to_vec());
                replied = true;
            }
            if replied {
                let received: Vec<u8> = controller.drain_received().concat();
                if received == b"host reply\r\n" {
                    assert!(controller.is_connected());
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!(
            "controller/host loopback timed out (replied={replied}, connected={})",
            controller.is_connected()
        );
    }
}
