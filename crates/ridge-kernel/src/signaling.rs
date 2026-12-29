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
    /// WSS relay fallback open (CHG-077). `cid` is injected by the relay;
    /// a frame without it did not come through the relay. `v`/`caps` stay
    /// optional here so the wss layer can reject malformed opens explicitly
    /// instead of the parser silently defaulting them.
    RelayOpen {
        v: Option<u64>,
        caps: Vec<String>,
        cid: Option<String>,
    },
    RelayOpenAck {
        v: Option<u64>,
        caps: Vec<String>,
        cid: Option<String>,
    },
    RelayData {
        cid: Option<String>,
        seq: Option<u64>,
        data: Option<String>,
    },
    RelayAck {
        cid: Option<String>,
        ack: Option<u64>,
    },
    RelayClose {
        cid: Option<String>,
        reason: Option<String>,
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
    #[serde(default)]
    v: Option<u64>,
    #[serde(default)]
    caps: Option<serde_json::Value>,
    #[serde(default)]
    seq: Option<u64>,
    #[serde(default)]
    data: Option<String>,
    #[serde(default)]
    ack: Option<u64>,
    #[serde(default)]
    reason: Option<String>,
}

/// Relay caps arrive as a JSON object (`{"e2ee-v1":true,...}` — the cloud
/// relay drops the array form); collect the keys set to `true`. The legacy
/// array form is still parsed so a direct peer cannot wedge the host.
fn parse_caps(raw: Option<serde_json::Value>) -> Vec<String> {
    let mut caps = match raw {
        Some(serde_json::Value::Object(map)) => map
            .into_iter()
            .filter(|(_, value)| value.as_bool() == Some(true))
            .map(|(key, _)| key)
            .collect(),
        Some(serde_json::Value::Array(items)) => {
            items.into_iter().filter_map(|item| item.as_str().map(|s| s.to_string())).collect()
        }
        _ => Vec::new(),
    };
    caps.sort();
    caps.dedup();
    caps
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
        "relay-open" => SignalMsg::RelayOpen { v: raw.v, caps: parse_caps(raw.caps), cid: raw.cid },
        "relay-open-ack" => {
            SignalMsg::RelayOpenAck { v: raw.v, caps: parse_caps(raw.caps), cid: raw.cid }
        }
        "relay-data" => SignalMsg::RelayData { cid: raw.cid, seq: raw.seq, data: raw.data },
        "relay-ack" => SignalMsg::RelayAck { cid: raw.cid, ack: raw.ack },
        "relay-close" => SignalMsg::RelayClose { cid: raw.cid, reason: raw.reason },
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

/// Set the WS read timeout on either transport. Plain `ws://` (loopback
/// tests / self-hosted relay) must tick exactly like TLS `wss://`; before
/// CHG-077 only the Rustls branch got a timeout, so a plain socket would
/// block the host loop forever on an idle room.
pub(crate) fn set_ws_read_timeout(
    socket: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
    timeout: Duration,
) {
    match socket.get_mut() {
        tungstenite::stream::MaybeTlsStream::Rustls(stream) => {
            let _ = stream.get_mut().set_read_timeout(Some(timeout));
        }
        tungstenite::stream::MaybeTlsStream::Plain(stream) => {
            let _ = stream.set_read_timeout(Some(timeout));
        }
        _ => {}
    }
}

pub(crate) fn is_read_timeout(err: &tungstenite::Error) -> bool {
    matches!(
        err,
        tungstenite::Error::Io(e)
            if e.kind() == std::io::ErrorKind::WouldBlock
                || e.kind() == std::io::ErrorKind::TimedOut
    )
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
    set_ws_read_timeout(&mut socket, Duration::from_secs(5));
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
    on_state: F,
    on_note: G,
) where
    F: FnMut(&HostState),
    G: FnMut(String),
{
    run_host_rtc_gated_with_ws_url(
        creds,
        config,
        bridge_factory,
        gate_public,
        None,
        on_state,
        on_note,
    )
}

/// Same gated host loop with an explicit signaling WS URL override
/// (CHG-077 injection point): `None` keeps the production tenant URL from
/// [`host_ws_url`]; `Some(url)` points the host at a loopback fake relay or
/// a self-hosted relay in tests. The override is never logged (it may carry
/// a token, same rule as the production URL).
#[allow(clippy::too_many_arguments)]
pub fn run_host_rtc_gated_with_ws_url<F, G>(
    creds: &Credentials,
    config: &crate::cloud::CloudConfig,
    bridge_factory: crate::rtc::BridgeFactory,
    gate_public: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ws_url: Option<String>,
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
            ws_url.as_deref(),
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

#[allow(clippy::too_many_arguments)]
fn connect_once_rtc<F, G>(
    creds: &Credentials,
    config: &crate::cloud::CloudConfig,
    factory: &std::sync::Arc<std::sync::Mutex<crate::rtc::BridgeFactory>>,
    gate_public: &std::sync::atomic::AtomicBool,
    ws_url: Option<&str>,
    state: &mut HostState,
    on_state: &mut F,
    on_note: &mut G,
) -> Result<(), String>
where
    F: FnMut(&HostState),
    G: FnMut(String),
{
    use tungstenite::Message;

    // Test injection (ws_url override) skips the cloud ICE fetch: the fake
    // relay has no ice-servers endpoint and the relay path needs none.
    let ice_servers = if ws_url.is_some() {
        Vec::new()
    } else {
        match crate::cloud::fetch_ice_servers(config, &creds.device_token, Duration::from_secs(8)) {
            Ok(servers) => servers,
            Err(err) => {
                on_note(format!("ICE 服务器获取失败（{err}）· 仅 host candidate，同网段可用"));
                Vec::new()
            }
        }
    };
    let make_factory = |factory: &std::sync::Arc<std::sync::Mutex<crate::rtc::BridgeFactory>>| {
        let factory = factory.clone();
        Box::new(move |cid: &str| {
            let mut guard = factory.lock().unwrap();
            guard(cid)
        }) as crate::rtc::BridgeFactory
    };
    let mut host = crate::rtc::RtcHost::new(ice_servers, make_factory(factory));
    // CHG-077: WSS relay fallback peers share the same bridge factory (and
    // therefore the same retained PTY registry) as WebRTC peers.
    let mut wss_host = crate::wss::WssHost::new(make_factory(factory));

    let url = ws_url.map(|url| url.to_string()).unwrap_or_else(|| host_ws_url(creds));
    let (mut socket, _response) =
        tungstenite::connect(&url).map_err(|e| format!("信令连接失败：{e}"))?;
    // Short read timeout: the tick drives RtcHost/WssHost poll. 10ms keeps
    // relay retransmit/bridge latency low without busy-spinning.
    set_ws_read_timeout(&mut socket, Duration::from_millis(10));
    let mut last_ping = std::time::Instant::now();
    loop {
        if !gate_public.load(std::sync::atomic::Ordering::Relaxed) {
            // Gate closed while online: drop the public route now
            // (§3.8 closing = reject new + drop existing on that route).
            wss_host.shutdown("public gate closed");
            let _ = socket.close(None);
            *state = state.on_gate(HostGate::both_closed());
            on_state(state);
            return Ok(());
        }
        // Drain every queued frame this tick (CHG-077): reading a single
        // frame per 50ms tick capped relay throughput at 20msg/s. The first
        // read waits out the tick; once a frame lands, a 2ms timeout drains
        // the burst (bounded, so poll/heartbeat still run under flood).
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
            Err(e) if is_read_timeout(&e) => {}
            Err(e) => read_error = Some(format!("信令读失败：{e}")),
        }
        if !burst.is_empty() && close_code.is_none() && read_error.is_none() {
            set_ws_read_timeout(&mut socket, Duration::from_millis(2));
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
                    Err(e) if is_read_timeout(&e) => break,
                    Err(e) => {
                        read_error = Some(format!("信令读失败：{e}"));
                        break;
                    }
                }
            }
            set_ws_read_timeout(&mut socket, Duration::from_millis(10));
        }
        for text in &burst {
            if let Ok(msg) = parse_signal_msg(text) {
                *state = state.on_msg(&msg);
                on_state(state);
                // Linkage: offer/ice feed RtcHost, relay-* feed WssHost,
                // e2ee-pubkey/peer-leave feed both (whichever transport the
                // controller chose owns the cid; the other no-ops/stashes).
                let frames = match &msg {
                    SignalMsg::RelayOpen { .. }
                    | SignalMsg::RelayData { .. }
                    | SignalMsg::RelayAck { .. }
                    | SignalMsg::RelayClose { .. } => wss_host.handle_signal(&msg),
                    SignalMsg::E2eePubkey { .. } | SignalMsg::PeerLeave { .. } => {
                        let mut frames = host.handle_signal(&msg);
                        frames.extend(wss_host.handle_signal(&msg));
                        frames
                    }
                    _ => host.handle_signal(&msg),
                };
                for note in host.drain_notes() {
                    on_note(note);
                }
                for note in wss_host.drain_notes() {
                    on_note(note);
                }
                for frame in frames {
                    socket.send(Message::Text(frame)).map_err(|e| format!("信令发送失败：{e}"))?;
                }
                if matches!(state, HostState::Denied { .. }) {
                    wss_host.shutdown("signaling denied");
                    let _ = socket.close(None);
                    return Ok(());
                }
            }
        }
        if let Some(code) = close_code {
            wss_host.shutdown("signaling closed");
            return Err(format!("信令关闭（{code}）"));
        }
        if let Some(reason) = read_error {
            wss_host.shutdown("signaling read failed");
            return Err(reason);
        }
        if last_ping.elapsed() >= Duration::from_secs(30) {
            socket.send(Message::Ping(Vec::new())).map_err(|e| format!("信令心跳失败：{e}"))?;
            last_ping = std::time::Instant::now();
        }
        // Drive peers every tick; dead WebRTC peers are kicked so the
        // controller sees an explicit end instead of hanging (bridge
        // already notified, PTY session retained). WssHost poll returns
        // its own data/ack/close/kick frames to drain onto the WS.
        for note in host.drain_notes() {
            on_note(note);
        }
        for (cid, reason) in host.poll() {
            on_note(format!("控制端 {cid} 断开（{reason}）· PTY 会话保留"));
            let _ = socket.send(Message::Text(kick_frame(&cid)));
        }
        for frame in wss_host.poll() {
            socket.send(Message::Text(frame)).map_err(|e| format!("信令发送失败：{e}"))?;
        }
        for note in wss_host.drain_notes() {
            on_note(note);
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
    #[test]
    fn relay_frames_parse_with_optional_fields() {
        assert_eq!(
            parse_signal_msg(
                r#"{"t":"relay-open","v":1,"caps":{"terminal-bare":true,"e2ee-v1":true},"cid":"c1"}"#
            )
            .unwrap(),
            SignalMsg::RelayOpen {
                v: Some(1),
                caps: vec!["e2ee-v1".into(), "terminal-bare".into()],
                cid: Some("c1".into()),
            }
        );
        assert_eq!(
            parse_signal_msg(r#"{"t":"relay-data","cid":"c1","seq":3,"data":"AA=="}"#).unwrap(),
            SignalMsg::RelayData {
                cid: Some("c1".into()),
                seq: Some(3),
                data: Some("AA==".into())
            }
        );
        assert_eq!(
            parse_signal_msg(r#"{"t":"relay-ack","cid":"c1","ack":4}"#).unwrap(),
            SignalMsg::RelayAck { cid: Some("c1".into()), ack: Some(4) }
        );
        assert_eq!(
            parse_signal_msg(r#"{"t":"relay-close","cid":"c1","reason":"bye"}"#).unwrap(),
            SignalMsg::RelayClose { cid: Some("c1".into()), reason: Some("bye".into()) }
        );
        // Malformed relay frames keep their missing fields visible so the
        // wss layer rejects them instead of acting on defaulted values.
        assert_eq!(
            parse_signal_msg(r#"{"t":"relay-data","cid":"c1"}"#).unwrap(),
            SignalMsg::RelayData { cid: Some("c1".into()), seq: None, data: None }
        );
    }

    /// Fake cloud relay on 127.0.0.1: accepts host then controller,
    /// forwards text frames both ways, stamps cid onto controller frames
    /// that lack one (exactly the cloud relay contract), and can drop the
    /// first controller relay-data frame to prove retransmission. Returns
    /// (ws_url, forwarded_frame_count).
    fn spawn_fake_relay(
        drop_first_ctrl_data: bool,
    ) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let forwarded = std::sync::Arc::new(AtomicUsize::new(0));
        let counter = forwarded.clone();
        std::thread::spawn(move || {
            // Identify peers by the role query, not accept order.
            let mut host = None;
            let mut ctrl = None;
            for _ in 0..2 {
                let (tcp, _) = listener.accept().unwrap();
                let mut uri = String::new();
                let socket = tungstenite::accept_hdr(
                    tcp,
                    |req: &tungstenite::handshake::server::Request,
                     resp: tungstenite::handshake::server::Response| {
                        uri = req.uri().to_string();
                        Ok(resp)
                    },
                )
                .unwrap();
                if uri.contains("role=controller") {
                    ctrl = Some(socket);
                } else {
                    host = Some(socket);
                }
            }
            let mut host = host.unwrap();
            let mut ctrl = ctrl.unwrap();
            let _ = host.get_mut().set_read_timeout(Some(Duration::from_millis(5)));
            let _ = ctrl.get_mut().set_read_timeout(Some(Duration::from_millis(5)));
            // Room presence: host sees controller join, controller sees host.
            let _ = host.send(tungstenite::Message::Text(
                r#"{"t":"welcome","room":"r","role":"host","peerPresent":false}"#.into(),
            ));
            let _ = host.send(tungstenite::Message::Text(
                r#"{"t":"peer-join","role":"controller","cid":"c1"}"#.into(),
            ));
            let _ = ctrl.send(tungstenite::Message::Text(
                r#"{"t":"welcome","room":"r","role":"controller","peerPresent":true}"#.into(),
            ));
            let mut dropped = false;
            loop {
                let mut alive = true;
                match ctrl.read() {
                    Ok(tungstenite::Message::Text(text)) => {
                        let mut value: serde_json::Value =
                            serde_json::from_str(&text).unwrap_or(serde_json::json!({}));
                        if drop_first_ctrl_data && !dropped && value["t"] == "relay-data" {
                            dropped = true; // relay queue-full drop simulation
                            continue;
                        }
                        if value.get("cid").is_none() {
                            value["cid"] = serde_json::json!("c1");
                        }
                        counter.fetch_add(1, Ordering::Relaxed);
                        if host.send(tungstenite::Message::Text(value.to_string())).is_err() {
                            alive = false;
                        }
                    }
                    Ok(tungstenite::Message::Ping(payload)) => {
                        let _ = ctrl.send(tungstenite::Message::Pong(payload));
                    }
                    Ok(tungstenite::Message::Close(_)) => alive = false,
                    Ok(_) => {}
                    Err(e) if is_read_timeout(&e) => {}
                    Err(_) => alive = false,
                }
                match host.read() {
                    Ok(tungstenite::Message::Text(text)) => {
                        counter.fetch_add(1, Ordering::Relaxed);
                        if ctrl.send(tungstenite::Message::Text(text)).is_err() {
                            alive = false;
                        }
                    }
                    Ok(tungstenite::Message::Ping(payload)) => {
                        let _ = host.send(tungstenite::Message::Pong(payload));
                    }
                    Ok(tungstenite::Message::Close(_)) => alive = false,
                    Ok(_) => {}
                    Err(e) if is_read_timeout(&e) => {}
                    Err(_) => alive = false,
                }
                if !alive {
                    let _ = host.close(None);
                    let _ = ctrl.close(None);
                    break;
                }
            }
        });
        (format!("ws://{addr}/ws?role=host"), forwarded)
    }

    #[test]
    fn fake_relay_loopback_echo_with_dropped_first_data() {
        use crate::bridge::TerminalBridge;
        use std::sync::{Arc, Mutex};

        // Echo bridge shared with assertions.
        #[derive(Default)]
        struct EchoState {
            inbound: Vec<u8>,
            outbound: std::collections::VecDeque<Vec<u8>>,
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
            fn on_disconnect(&mut self, _reason: &str) {}
            fn is_disconnected(&self) -> bool {
                false
            }
        }

        // ICE-all-zero scenario: no offer/ice at all, only relay frames,
        // and the relay drops the controller's first data frame (its
        // E2EE handshake) so retransmission has to save the session.
        let (url, forwarded) = spawn_fake_relay(true);
        let state = Arc::new(Mutex::new(EchoState::default()));
        let shared = state.clone();
        let factory: crate::rtc::BridgeFactory = Box::new(move |_cid| {
            Ok(Box::new(EchoBridge(shared.clone())) as Box<dyn TerminalBridge>)
        });
        let factory = Arc::new(Mutex::new(factory));
        let gate = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let host_url = url.clone();
        let host_thread = std::thread::spawn(move || {
            let creds = creds();
            let config = crate::cloud::CloudConfig::default();
            let mut host_state = HostState::Connecting;
            connect_once_rtc(
                &creds,
                &config,
                &factory,
                &gate,
                Some(&host_url),
                &mut host_state,
                &mut |_| {},
                &mut |_| {},
            )
        });

        // Controller side: the real WSS client loop over the same relay.
        let (input_tx, input_rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let (event_tx, event_rx) = std::sync::mpsc::channel();
        let ctrl_url = url.replace("role=host", "role=controller");
        let ctrl_thread = std::thread::spawn(move || {
            let config = crate::cloud::CloudConfig::default();
            crate::controller::run_controller_wss_with_ws_url(
                &config,
                "alice",
                "my-laptop",
                "test-token",
                Some(ctrl_url),
                input_rx,
                move |event| {
                    let _ = event_tx.send(event);
                },
            )
        });

        input_tx.send(b"relay echo\n".to_vec()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        let mut received: Vec<u8> = Vec::new();
        let mut connected = false;
        while std::time::Instant::now() < deadline && received != b"relay echo\n" {
            match event_rx.recv_timeout(Duration::from_millis(200)) {
                Ok(crate::controller::ControllerEvent::Received(bytes)) => {
                    received.extend_from_slice(&bytes);
                }
                Ok(crate::controller::ControllerEvent::State(state)) => {
                    if matches!(state, crate::controller::ControllerState::Connected { .. }) {
                        connected = true;
                    }
                }
                Err(_) => {}
            }
        }
        assert!(connected, "controller reached Connected over relay");
        assert_eq!(received, b"relay echo\n", "echo roundtrip over fake relay");
        assert_eq!(state.lock().unwrap().inbound, b"relay echo\n");
        assert!(
            forwarded.load(std::sync::atomic::Ordering::Relaxed) >= 6,
            "relay forwarded open/ack/handshake/data/ack frames"
        );
        drop(input_tx);
        let final_state = ctrl_thread.join().unwrap();
        assert!(matches!(final_state, crate::controller::ControllerState::Disconnected { .. }));
        // Controller socket closed -> relay closes host socket -> host loop
        // returns (reconnect is the outer loop's job, not tested here).
        let host_result = host_thread.join().unwrap();
        assert!(host_result.is_err(), "host loop ended on relay close: {host_result:?}");
    }
}
