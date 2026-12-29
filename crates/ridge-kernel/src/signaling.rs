//! Host signaling client (CHG-066, remote increment 3).
//!
//! Contract: ridge-cloud `docs/ridge-cloud-protocol.md` §5/§5.1/§5.3;
//! message schema mirrors the `ridge-signaling` SSOT crate (tag field `t`,
//! kebab-case). The kernel owns the connection (product-ux §3.8); frontends
//! only project [`HostState`] lines. The device token travels in the WS
//! query per contract and is never logged or projected.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::Deserialize;

use crate::cloud::Credentials;

/// Signaling message (JSON text frame, tag `t`). Mirrors ridge-signaling
/// `SignalMsg`; unknown frames parse as [`SignalMsg::Unknown`] so a relay
/// extension never crashes the host.
#[derive(Debug, Clone, PartialEq)]
pub enum SignalMsg {
    Welcome {
        room: String,
        peer_present: bool,
    },
    PeerJoin {
        role: String,
        cid: Option<String>,
    },
    PeerLeave {
        role: String,
        cid: Option<String>,
    },
    Error {
        code: String,
        message: String,
    },
    Offer {
        sdp: String,
        cid: Option<String>,
    },
    Answer {
        sdp: String,
        cid: Option<String>,
    },
    /// Remote ICE candidate; `candidate` is the raw SDP candidate string
    /// from `RTCIceCandidateInit.candidate` (`None` = end-of-candidates).
    Ice {
        candidate: Option<String>,
        cid: Option<String>,
    },
    Kick {
        cid: String,
    },
    E2eePubkey {
        pubkey: String,
        cid: Option<String>,
    },
    Unknown {
        tag: String,
    },
}

#[derive(Deserialize)]
struct RawMsg {
    t: String,
    #[serde(default)]
    room: Option<String>,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    cid: Option<String>,
    #[serde(rename = "peerPresent", default)]
    peer_present: Option<bool>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    sdp: Option<String>,
    #[serde(default)]
    pubkey: Option<String>,
    #[serde(default)]
    candidate: Option<serde_json::Value>,
}

/// Parse one signaling text frame. Malformed JSON is an error; a well-formed
/// frame with an unknown tag is [`SignalMsg::Unknown`].
pub fn parse_signal_msg(text: &str) -> Result<SignalMsg, String> {
    let raw: RawMsg =
        serde_json::from_str(text).map_err(|e| format!("signaling frame parse: {e}"))?;
    Ok(match raw.t.as_str() {
        "welcome" => SignalMsg::Welcome {
            room: raw.room.unwrap_or_default(),
            peer_present: raw.peer_present.unwrap_or(false),
        },
        "peer-join" => SignalMsg::PeerJoin { role: raw.role.unwrap_or_default(), cid: raw.cid },
        "peer-leave" => SignalMsg::PeerLeave { role: raw.role.unwrap_or_default(), cid: raw.cid },
        "error" => SignalMsg::Error {
            code: raw.code.unwrap_or_default(),
            message: raw.message.unwrap_or_default(),
        },
        "offer" => SignalMsg::Offer { sdp: raw.sdp.unwrap_or_default(), cid: raw.cid },
        "answer" => SignalMsg::Answer { sdp: raw.sdp.unwrap_or_default(), cid: raw.cid },
        // CHG-076: accept every shape controllers actually send — the
        // RTCIceCandidateInit object, a bare candidate string, or null
        // (end-of-candidates). The string shape used to parse as None and
        // was silently dropped, so remote candidates never reached ICE.
        "ice" => SignalMsg::Ice {
            candidate: match raw.candidate.as_ref() {
                Some(serde_json::Value::String(c)) if !c.is_empty() => Some(c.clone()),
                Some(v) => v
                    .get("candidate")
                    .and_then(|c| c.as_str())
                    .filter(|c| !c.is_empty())
                    .map(|c| c.to_string()),
                None => None,
            },
            cid: raw.cid,
        },
        "kick" => SignalMsg::Kick { cid: raw.cid.unwrap_or_default() },
        "e2ee-pubkey" => {
            SignalMsg::E2eePubkey { pubkey: raw.pubkey.unwrap_or_default(), cid: raw.cid }
        }
        other => SignalMsg::Unknown { tag: other.to_string() },
    })
}

/// Outbound host→controller answer frame (§5.3: host must carry target cid).
pub fn answer_frame(sdp: &str, cid: &str) -> String {
    serde_json::json!({ "t": "answer", "sdp": sdp, "cid": cid }).to_string()
}

/// Outbound host→controller ICE frame (§5.3 cid addressing). `candidate` is
/// the raw SDP candidate string; `None` signals end-of-candidates.
pub fn ice_frame(candidate: Option<&str>, cid: &str) -> String {
    let candidate = match candidate {
        Some(c) => serde_json::json!({ "candidate": c, "sdpMid": "0", "sdpMLineIndex": 0 }),
        None => serde_json::Value::Null,
    };
    serde_json::json!({ "t": "ice", "candidate": candidate, "cid": cid }).to_string()
}

/// Outbound host→controller E2EE public-key side-channel frame (§5.3/§7.3).
pub fn e2ee_pubkey_frame(pubkey_b64: &str, cid: &str) -> String {
    serde_json::json!({ "t": "e2ee-pubkey", "pubkey": pubkey_b64, "cid": cid }).to_string()
}

/// Outbound host kick frame (§5.3): relay answers the controller with
/// `error{code:"KICKED"}` and closes its socket.
pub fn kick_frame(cid: &str) -> String {
    serde_json::json!({ "t": "kick", "cid": cid }).to_string()
}

/// Authenticated-but-denied codes (§5.0, close 4403) that retrying cannot
/// fix: stop and surface instead of reconnect-looping.
pub fn is_fatal_error_code(code: &str) -> bool {
    matches!(
        code,
        "USERNAME_MISMATCH"
            | "DEVICE_NOT_OWNED"
            | "DEVICE_TOKEN_MISMATCH"
            | "DEVICE_PARKED"
            | "SCOPE_DENIED"
    )
}

/// Reconnect backoff: 1s doubling to a 60s cap (attempt is 0-based).
pub fn reconnect_backoff(attempt: u32) -> Duration {
    let secs = 1u64.checked_shl(attempt.min(6)).unwrap_or(64).min(60);
    Duration::from_secs(secs)
}

/// Dual gates (§3.8, CHG-070 linkage): LAN and public are independent —
/// closing one never affects the other. Only the public gate drives the
/// cloud signaling host; the LAN gate drives the (future) LAN listener
/// and is projected honestly by `crate::lan::lan_status_line`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostGate {
    pub lan: bool,
    pub public: bool,
}

impl HostGate {
    pub fn both_open() -> Self {
        Self { lan: true, public: true }
    }
    pub fn both_closed() -> Self {
        Self { lan: false, public: false }
    }
}

/// Host connection state. Pure logic; the WS thread feeds events in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostState {
    /// No paired credentials: honestly not connecting.
    NotEnrolled,
    /// Public gate closed (CHG-070 dual-gate linkage, §3.8): the host
    /// does not come online, and closing the gate while online drops the
    /// public route. Distinct from denial: opening the gate reconnects.
    GatedOff,
    Connecting,
    Online {
        controllers: BTreeSet<String>,
    },
    Reconnecting {
        attempt: u32,
        reason: String,
    },
    /// Fatal denial (4403 class); no retry until credentials change.
    Denied {
        code: String,
    },
}

impl HostState {
    pub fn initial(creds: Option<&Credentials>) -> Self {
        match creds {
            Some(_) => HostState::Connecting,
            None => HostState::NotEnrolled,
        }
    }

    /// Initial state under the dual gates (CHG-070): no credentials wins
    /// over the gate (pairing is the earlier honest stage); a closed
    /// public gate keeps a paired host offline.
    pub fn initial_gated(creds: Option<&Credentials>, gate: HostGate) -> Self {
        match creds {
            None => HostState::NotEnrolled,
            Some(_) if !gate.public => HostState::GatedOff,
            Some(_) => HostState::Connecting,
        }
    }

    /// Gate change drives the state machine (CHG-070): closing the public
    /// gate takes any live/connecting state offline; opening it starts
    /// connecting unless a terminal state (not enrolled / denied) holds.
    pub fn on_gate(&self, gate: HostGate) -> HostState {
        if !gate.public {
            return match self {
                HostState::NotEnrolled | HostState::Denied { .. } => self.clone(),
                _ => HostState::GatedOff,
            };
        }
        match self {
            HostState::GatedOff => HostState::Connecting,
            other => other.clone(),
        }
    }

    /// Apply one signaling message; returns the next state.
    pub fn on_msg(&self, msg: &SignalMsg) -> HostState {
        match msg {
            SignalMsg::Welcome { peer_present, .. } => {
                let mut controllers = BTreeSet::new();
                if *peer_present {
                    // Relay replays peer-join per existing controller (§5.3);
                    // until then presence is unknown, not fabricated.
                    controllers.clear();
                }
                HostState::Online { controllers }
            }
            SignalMsg::PeerJoin { role, cid } => match self {
                HostState::Online { controllers } if role == "controller" => {
                    let mut next = controllers.clone();
                    if let Some(cid) = cid {
                        next.insert(cid.clone());
                    }
                    HostState::Online { controllers: next }
                }
                other => other.clone(),
            },
            SignalMsg::PeerLeave { role, cid } => match self {
                HostState::Online { controllers } if role == "controller" => {
                    let mut next = controllers.clone();
                    if let Some(cid) = cid {
                        next.remove(cid);
                    }
                    HostState::Online { controllers: next }
                }
                other => other.clone(),
            },
            SignalMsg::Error { code, .. } => {
                if is_fatal_error_code(code) {
                    HostState::Denied { code: code.clone() }
                } else {
                    HostState::Reconnecting { attempt: 0, reason: code.clone() }
                }
            }
            _ => self.clone(),
        }
    }

    /// Transport dropped (or connect failed): backoff-reconnect unless the
    /// state is terminal (not enrolled / denied).
    pub fn on_disconnect(&self, reason: &str) -> HostState {
        match self {
            HostState::NotEnrolled | HostState::Denied { .. } | HostState::GatedOff => self.clone(),
            HostState::Reconnecting { attempt, .. } => {
                HostState::Reconnecting { attempt: attempt + 1, reason: reason.to_string() }
            }
            _ => HostState::Reconnecting { attempt: 0, reason: reason.to_string() },
        }
    }

    pub fn should_connect(&self) -> bool {
        matches!(self, HostState::Connecting | HostState::Reconnecting { .. })
    }
}

/// Panel projection line (pure). Never carries the token.
pub fn signal_status_line(state: &HostState) -> String {
    match state {
        HostState::NotEnrolled => "信令未连接 · 未配对，配对后本机作为 host 上线".to_string(),
        HostState::GatedOff => "信令未上线 · 公网闸关闭（打开「公网允许接入」后上线）".to_string(),
        HostState::Connecting => "信令连接中…".to_string(),
        HostState::Online { controllers } => {
            if controllers.is_empty() {
                "信令已上线 · 等待控制端接入".to_string()
            } else {
                format!("信令已上线 · {} 个控制端已接入", controllers.len())
            }
        }
        HostState::Reconnecting { attempt, reason } => {
            format!("信令重连中（第 {} 次，{reason}）", attempt + 1)
        }
        HostState::Denied { code } => format!("信令被拒（{code}）· 检查设备配对/套餐状态"),
    }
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

/// Tenant signaling URL for the host role (§5). The token is a credential:
/// callers must not log the returned URL.
pub fn host_ws_url(creds: &Credentials) -> String {
    format!(
        "wss://{}-{}.9527127.xyz/ws?token={}&role=host",
        creds.device_name,
        creds.username,
        percent_encode(&creds.device_token)
    )
}

/// Blocking host loop for a background thread (same model as the ureq cloud
/// client). Reconnects with backoff until a fatal denial; reports every
/// state change through `on_state`. Offer/ICE frames are surfaced via
/// `on_signal` for the WebRTC increment; this increment only tracks
/// presence. Returns only on fatal denial.
pub fn run_host<F, G>(creds: &Credentials, mut on_state: F, mut on_signal: G)
where
    F: FnMut(&HostState),
    G: FnMut(&SignalMsg),
{
    let mut state = HostState::Connecting;
    on_state(&state);
    loop {
        match connect_once(creds, &mut state, &mut on_state, &mut on_signal) {
            Ok(()) => {}
            Err(reason) => {
                state = state.on_disconnect(&reason);
            }
        }
        on_state(&state);
        if !state.should_connect() {
            return;
        }
        if let HostState::Reconnecting { attempt, .. } = state {
            std::thread::sleep(reconnect_backoff(attempt));
            state = HostState::Connecting;
            on_state(&state);
        }
    }
}

fn connect_once<F, G>(
    creds: &Credentials,
    state: &mut HostState,
    on_state: &mut F,
    on_signal: &mut G,
) -> Result<(), String>
where
    F: FnMut(&HostState),
    G: FnMut(&SignalMsg),
{
    use tungstenite::Message;

    let url = host_ws_url(creds);
    let (mut socket, _response) =
        tungstenite::connect(&url).map_err(|e| format!("信令连接失败：{e}"))?;
    // Read timeout so the heartbeat tick runs even when the room is idle.
    if let tungstenite::stream::MaybeTlsStream::Rustls(stream) = socket.get_mut() {
        let _ = stream.get_mut().set_read_timeout(Some(Duration::from_secs(5)));
    }
    let mut last_ping = std::time::Instant::now();
    loop {
        match socket.read() {
            Ok(Message::Text(text)) => {
                if let Ok(msg) = parse_signal_msg(&text) {
                    *state = state.on_msg(&msg);
                    on_state(state);
                    on_signal(&msg);
                    if matches!(state, HostState::Denied { .. }) {
                        let _ = socket.close(None);
                        return Ok(());
                    }
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(frame)) => {
                let code = frame.map(|f| u16::from(f.code)).unwrap_or(0);
                return Err(format!("信令关闭（{code}）"));
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                if last_ping.elapsed() >= Duration::from_secs(30) {
                    socket
                        .send(Message::Ping(Vec::new()))
                        .map_err(|e| format!("信令心跳失败：{e}"))?;
                    last_ping = std::time::Instant::now();
                }
            }
            Err(e) => return Err(format!("信令读失败：{e}")),
        }
    }
}

// ---- Increment 5 (CHG-068): desktop linkage — signaling loop drives RtcHost ----

/// Blocking host loop with WebRTC linkage: every offer/ice/e2ee-pubkey
/// frame is fed to [`crate::rtc::RtcHost`], its answer/ice/pubkey/kick
/// frames go back over the same WS (cid-addressed, §5.3), and the loop tick
/// polls UDP/str0m for all peers. ICE servers are fetched from the cloud
/// (§5.2) with the device token on each (re)connect; a fetch failure
/// degrades honestly to host candidates only and is reported via `on_note`,
/// never silently. Local candidates ride in the answer SDP (gathered before
/// `accept_offer`), so no host trickle frames are emitted; controller
/// trickle is accepted. Reconnect/backoff/fatal-denial semantics match
/// [`run_host`]; peers do not survive a signaling reconnect (controllers
/// re-offer, §5.3), but their PTY sessions are retained by the bridge
/// factory's registry (disconnect ≠ kill).
pub fn run_host_rtc<F, G>(
    creds: &Credentials,
    config: &crate::cloud::CloudConfig,
    bridge_factory: crate::rtc::BridgeFactory,
    on_state: F,
    on_note: G,
) where
    F: FnMut(&HostState),
    G: FnMut(String),
{
    run_host_rtc_gated(
        creds,
        config,
        bridge_factory,
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
        on_state,
        on_note,
    )
}

/// Gated host loop (CHG-070): `gate_public` is the live public-gate flag
/// the frontend flips. Closed at start: the host never comes online
/// (`GatedOff`, polled until opened). Closed while online: the signaling
/// socket drops and peers are torn down (PTY sessions retained). Denial
/// stays terminal; gate state never overrides it.
pub fn run_host_rtc_gated<F, G>(
    creds: &Credentials,
    config: &crate::cloud::CloudConfig,
    bridge_factory: crate::rtc::BridgeFactory,
    gate_public: std::sync::Arc<std::sync::atomic::AtomicBool>,
    mut on_state: F,
    mut on_note: G,
) where
    F: FnMut(&HostState),
    G: FnMut(String),
{
    use std::sync::atomic::Ordering;
    crate::ensure_crypto_provider();
    // The factory is consumed by each RtcHost; wrap it so reconnects share
    // the same session registry behind it.
    let factory = std::sync::Arc::new(std::sync::Mutex::new(bridge_factory));
    let mut state = HostState::initial_gated(
        Some(creds),
        HostGate { lan: false, public: gate_public.load(Ordering::Relaxed) },
    );
    on_state(&state);
    loop {
        if !gate_public.load(Ordering::Relaxed) {
            state = state.on_gate(HostGate::both_closed());
            on_state(&state);
            if matches!(state, HostState::Denied { .. } | HostState::NotEnrolled) {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        if matches!(state, HostState::GatedOff) {
            state = state.on_gate(HostGate::both_open());
            on_state(&state);
        }
        match connect_once_rtc(
            creds,
            config,
            &factory,
            &gate_public,
            &mut state,
            &mut on_state,
            &mut on_note,
        ) {
            Ok(()) => {}
            Err(reason) => {
                state = state.on_disconnect(&reason);
            }
        }
        on_state(&state);
        if matches!(state, HostState::Denied { .. } | HostState::NotEnrolled) {
            return;
        }
        if let HostState::Reconnecting { attempt, .. } = state {
            // Backoff in slices so closing the gate takes effect promptly.
            let mut waited = Duration::ZERO;
            while waited < reconnect_backoff(attempt) && gate_public.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(250));
                waited += Duration::from_millis(250);
            }
            if gate_public.load(Ordering::Relaxed) {
                state = HostState::Connecting;
                on_state(&state);
            }
        }
    }
}

fn connect_once_rtc<F, G>(
    creds: &Credentials,
    config: &crate::cloud::CloudConfig,
    factory: &std::sync::Arc<std::sync::Mutex<crate::rtc::BridgeFactory>>,
    gate_public: &std::sync::atomic::AtomicBool,
    state: &mut HostState,
    on_state: &mut F,
    on_note: &mut G,
) -> Result<(), String>
where
    F: FnMut(&HostState),
    G: FnMut(String),
{
    use tungstenite::Message;

    let ice_servers = match crate::cloud::fetch_ice_servers(
        config,
        &creds.device_token,
        Duration::from_secs(8),
    ) {
        Ok(servers) => servers,
        Err(err) => {
            on_note(format!("ICE 服务器获取失败（{err}）· 仅 host candidate，同网段可用"));
            Vec::new()
        }
    };
    let factory = factory.clone();
    let mut host = crate::rtc::RtcHost::new(
        ice_servers,
        Box::new(move |cid: &str| {
            let mut guard = factory.lock().unwrap();
            guard(cid)
        }),
    );

    let url = host_ws_url(creds);
    let (mut socket, _response) =
        tungstenite::connect(&url).map_err(|e| format!("信令连接失败：{e}"))?;
    // Short read timeout: the tick drives RtcHost poll (UDP/str0m/bridge).
    if let tungstenite::stream::MaybeTlsStream::Rustls(stream) = socket.get_mut() {
        let _ = stream.get_mut().set_read_timeout(Some(Duration::from_millis(50)));
    }
    let mut last_ping = std::time::Instant::now();
    loop {
        if !gate_public.load(std::sync::atomic::Ordering::Relaxed) {
            // Gate closed while online: drop the public route now
            // (§3.8 closing = reject new + drop existing on that route).
            let _ = socket.close(None);
            *state = state.on_gate(HostGate::both_closed());
            on_state(state);
            return Ok(());
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                if let Ok(msg) = parse_signal_msg(&text) {
                    *state = state.on_msg(&msg);
                    on_state(state);
                    // Linkage: offer/ice/e2ee-pubkey/peer-leave feed the
                    // peer manager; answer/pubkey/kick frames return here.
                    let frames = host.handle_signal(&msg);
                    for note in host.drain_notes() {
                        on_note(note);
                    }
                    if !frames.is_empty() {
                        on_note(format!("信令回帧 {} 条", frames.len()));
                    }
                    for frame in frames {
                        socket
                            .send(Message::Text(frame))
                            .map_err(|e| format!("信令发送失败：{e}"))?;
                    }
                    if matches!(state, HostState::Denied { .. }) {
                        let _ = socket.close(None);
                        return Ok(());
                    }
                }
            }
            Ok(Message::Ping(payload)) => {
                let _ = socket.send(Message::Pong(payload));
            }
            Ok(Message::Close(frame)) => {
                let code = frame.map(|f| u16::from(f.code)).unwrap_or(0);
                return Err(format!("信令关闭（{code}）"));
            }
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                if last_ping.elapsed() >= Duration::from_secs(30) {
                    socket
                        .send(Message::Ping(Vec::new()))
                        .map_err(|e| format!("信令心跳失败：{e}"))?;
                    last_ping = std::time::Instant::now();
                }
            }
            Err(e) => return Err(format!("信令读失败：{e}")),
        }
        // Drive peers every tick; dead peers are kicked so the controller
        // sees an explicit end instead of hanging (bridge already notified,
        // PTY session retained).
        for note in host.drain_notes() {
            on_note(note);
        }
        for (cid, reason) in host.poll() {
            on_note(format!("控制端 {cid} 断开（{reason}）· PTY 会话保留"));
            let _ = socket.send(Message::Text(kick_frame(&cid)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creds() -> Credentials {
        Credentials {
            username: "alice".into(),
            device_name: "my-laptop".into(),
            public_entry: "my-laptop-alice.9527127.xyz".into(),
            device_token: "tok.en/with+special".into(),
        }
    }

    #[test]
    fn parses_signaling_frames_aligned_with_ssot() {
        assert_eq!(
            parse_signal_msg(
                r#"{"t":"welcome","room":"my-laptop-alice","role":"host","peerPresent":true}"#
            )
            .unwrap(),
            SignalMsg::Welcome { room: "my-laptop-alice".into(), peer_present: true }
        );
        assert_eq!(
            parse_signal_msg(r#"{"t":"peer-join","role":"controller","cid":"c3"}"#).unwrap(),
            SignalMsg::PeerJoin { role: "controller".into(), cid: Some("c3".into()) }
        );
        assert_eq!(
            parse_signal_msg(r#"{"t":"error","code":"DEVICE_PARKED","message":"parked"}"#).unwrap(),
            SignalMsg::Error { code: "DEVICE_PARKED".into(), message: "parked".into() }
        );
        assert_eq!(
            parse_signal_msg(r#"{"t":"future-frame","x":1}"#).unwrap(),
            SignalMsg::Unknown { tag: "future-frame".into() }
        );
        assert!(parse_signal_msg("not json").is_err());
    }

    #[test]
    fn ice_frame_all_candidate_shapes_parse() {
        // Object shape (RTCIceCandidateInit), bare string shape, and
        // end-of-candidates null must all survive parsing (CHG-076).
        assert_eq!(
            parse_signal_msg(
                r#"{"t":"ice","candidate":{"candidate":"candidate:1 typ host","sdpMid":"0","sdpMLineIndex":0},"cid":"c1"}"#
            )
            .unwrap(),
            SignalMsg::Ice { candidate: Some("candidate:1 typ host".into()), cid: Some("c1".into()) }
        );
        assert_eq!(
            parse_signal_msg(r#"{"t":"ice","candidate":"candidate:1 typ srflx","cid":"c1"}"#)
                .unwrap(),
            SignalMsg::Ice {
                candidate: Some("candidate:1 typ srflx".into()),
                cid: Some("c1".into())
            }
        );
        assert_eq!(
            parse_signal_msg(r#"{"t":"ice","candidate":null,"cid":"c1"}"#).unwrap(),
            SignalMsg::Ice { candidate: None, cid: Some("c1".into()) }
        );
    }

    #[test]
    fn state_machine_tracks_controllers_and_denial() {
        let state = HostState::initial(None);
        assert_eq!(state, HostState::NotEnrolled);
        assert!(!state.should_connect());

        let state = HostState::initial(Some(&creds()));
        let state = state.on_msg(&SignalMsg::Welcome { room: "r".into(), peer_present: false });
        let state = state
            .on_msg(&SignalMsg::PeerJoin { role: "controller".into(), cid: Some("c1".into()) });
        let state = state
            .on_msg(&SignalMsg::PeerJoin { role: "controller".into(), cid: Some("c2".into()) });
        assert!(signal_status_line(&state).contains("2 个控制端"));
        let state = state
            .on_msg(&SignalMsg::PeerLeave { role: "controller".into(), cid: Some("c1".into()) });
        assert!(signal_status_line(&state).contains("1 个控制端"));

        let denied = state
            .on_msg(&SignalMsg::Error { code: "DEVICE_PARKED".into(), message: String::new() });
        assert_eq!(denied, HostState::Denied { code: "DEVICE_PARKED".into() });
        assert!(!denied.should_connect());
        assert_eq!(denied.on_disconnect("x"), denied);

        let transient = state.on_msg(&SignalMsg::Error {
            code: "TOO_MANY_CONNECTIONS".into(),
            message: String::new(),
        });
        assert!(transient.should_connect());
    }

    #[test]
    fn backoff_doubles_to_cap_and_disconnect_increments() {
        assert_eq!(reconnect_backoff(0), Duration::from_secs(1));
        assert_eq!(reconnect_backoff(1), Duration::from_secs(2));
        assert_eq!(reconnect_backoff(5), Duration::from_secs(32));
        assert_eq!(reconnect_backoff(6), Duration::from_secs(60));
        assert_eq!(reconnect_backoff(30), Duration::from_secs(60));

        let state = HostState::Connecting.on_disconnect("boom");
        assert_eq!(state, HostState::Reconnecting { attempt: 0, reason: "boom".into() });
        let state = state.on_disconnect("boom2");
        assert!(matches!(state, HostState::Reconnecting { attempt: 1, .. }));
    }

    #[test]
    fn host_url_uses_tenant_domain_and_encodes_token() {
        let url = host_ws_url(&creds());
        assert!(url.starts_with("wss://my-laptop-alice.9527127.xyz/ws?token="));
        assert!(url.ends_with("&role=host"));
        assert!(url.contains("tok.en%2Fwith%2Bspecial"));
        assert!(!signal_status_line(&HostState::Connecting).contains("tok"));
    }

    #[test]
    fn gate_drives_host_state_machine() {
        // Paired + public gate closed: honestly offline, no reconnect.
        let state = HostState::initial_gated(Some(&creds()), HostGate::both_closed());
        assert_eq!(state, HostState::GatedOff);
        assert!(!state.should_connect());
        assert!(signal_status_line(&state).contains("公网闸关闭"));
        // Opening the gate starts connecting.
        let state = state.on_gate(HostGate::both_open());
        assert_eq!(state, HostState::Connecting);
        // Closing while online drops to GatedOff; LAN gate alone does not
        // keep the public route up (gates are independent).
        let online = HostState::Online { controllers: BTreeSet::new() };
        assert_eq!(online.on_gate(HostGate { lan: true, public: false }), HostState::GatedOff);
        assert_eq!(online.on_gate(HostGate { lan: false, public: true }), online);
        // Terminal states are not overridden by the gate.
        let denied = HostState::Denied { code: "DEVICE_PARKED".into() };
        assert_eq!(denied.on_gate(HostGate::both_closed()), denied);
        assert_eq!(denied.on_gate(HostGate::both_open()), denied);
        assert_eq!(HostState::initial_gated(None, HostGate::both_open()), HostState::NotEnrolled);
        // Disconnect while gated stays gated (no reconnect loop).
        assert_eq!(HostState::GatedOff.on_disconnect("x"), HostState::GatedOff);
    }
}
