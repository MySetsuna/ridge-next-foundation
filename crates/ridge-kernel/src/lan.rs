//! LAN route (CHG-071, remote increment 8): mDNS discovery + `:5001`
//! TLS listener + TOTP verification (product-ux §3.8 dual gates — the LAN
//! gate is independent of the public gate; closing it refuses new
//! connections and drops this route's listener/discovery).
//!
//! Security boundary: LAN access is off by default (the service only
//! exists while the gate is open), every controller must pass TOTP or a
//! still-valid trusted grant (e2ee §7.4 decision core:
//! `verify_trust_proof` + `decide_trusted`), and the client pins the
//! host certificate SHA-256 fingerprint advertised in the mDNS TXT
//! record — a fingerprint mismatch is rejected at the TLS layer.
//! Nothing here fabricates peers: the snapshot only lists services the
//! mDNS browse actually resolved.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use hmac::{Hmac, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256};

/// mDNS service type advertised/browsed on the LAN.
pub const LAN_SERVICE_TYPE: &str = "_ridge._tcp.local.";
/// LAN listener port from the §3.8 design (TLS, self-signed cert).
pub const LAN_PORT: u16 = 5001;
/// LAN handshake protocol version spoken in hello/challenge frames.
pub const LAN_PROTOCOL_VERSION: u32 = 1;
/// Failed TOTP attempts before the controller key is throttled.
pub const LAN_MAX_FAILURES: u32 = 5;
/// Throttle ban duration after too many failures.
pub const LAN_BAN_SECS: i64 = 300;

const B64: base64::engine::general_purpose::GeneralPurpose =
    base64::engine::general_purpose::STANDARD;

#[derive(Debug)]
pub enum LanError {
    Io(std::io::Error),
    Tls(String),
    Protocol(String),
    Rejected(String),
}

impl std::fmt::Display for LanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LanError::Io(e) => write!(f, "io: {e}"),
            LanError::Tls(m) => write!(f, "tls: {m}"),
            LanError::Protocol(m) => write!(f, "protocol: {m}"),
            LanError::Rejected(m) => write!(f, "rejected: {m}"),
        }
    }
}
impl std::error::Error for LanError {}
impl From<std::io::Error> for LanError {
    fn from(e: std::io::Error) -> Self {
        LanError::Io(e)
    }
}

fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn random_bytes<const N: usize>() -> Result<[u8; N], LanError> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|e| LanError::Protocol(format!("rng: {e}")))?;
    Ok(buf)
}

/// One LAN peer as mDNS discovery reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanPeer {
    pub name: String,
    pub host: String,
    pub port: u16,
    /// TXT-record SHA-256 fingerprint (hex) of the peer's TLS cert.
    pub ca_fingerprint: Option<String>,
}

impl LanPeer {
    pub fn line(&self) -> String {
        format!("{} · {}:{}", self.name, self.host, self.port)
    }
}

// ---- mDNS TXT record codec (pure) ----

/// TXT properties advertised with the service: protocol version and the
/// TLS certificate fingerprint controllers must pin.
pub fn txt_properties(fingerprint_hex: &str) -> Vec<(String, String)> {
    vec![
        ("v".to_string(), LAN_PROTOCOL_VERSION.to_string()),
        ("fp".to_string(), fingerprint_hex.to_string()),
    ]
}

/// Parse TXT properties back into (version, fingerprint); unknown keys
/// are ignored, a missing/invalid fingerprint yields `None` (the peer is
/// listed but must not be trusted for connection).
pub fn parse_txt_properties<'a>(
    props: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> (Option<u32>, Option<String>) {
    let mut version = None;
    let mut fingerprint = None;
    for (key, value) in props {
        match key {
            "v" => version = value.parse().ok(),
            "fp" if is_fingerprint_hex(value) => fingerprint = Some(value.to_ascii_lowercase()),
            _ => {}
        }
    }
    (version, fingerprint)
}

pub fn is_fingerprint_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn fingerprint_hex(cert_der: &[u8]) -> String {
    Sha256::digest(cert_der).iter().map(|b| format!("{b:02x}")).collect()
}

/// Short fingerprint for panel projection (first 8 + last 4 hex chars).
pub fn fingerprint_short(fingerprint_hex: &str) -> String {
    if fingerprint_hex.len() > 14 {
        format!("{}…{}", &fingerprint_hex[..8], &fingerprint_hex[fingerprint_hex.len() - 4..])
    } else {
        fingerprint_hex.to_string()
    }
}

// ---- TOTP (RFC 6238, HMAC-SHA1, 30s step, 6 digits) ----

pub fn totp_code(secret: &[u8], unix_secs: i64) -> String {
    let counter = (unix_secs.max(0) as u64) / 30;
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).expect("hmac accepts any key length");
    mac.update(&counter.to_be_bytes());
    let tag = mac.finalize().into_bytes();
    let offset = (tag[tag.len() - 1] & 0x0f) as usize;
    let binary = ((tag[offset] as u32 & 0x7f) << 24)
        | ((tag[offset + 1] as u32) << 16)
        | ((tag[offset + 2] as u32) << 8)
        | (tag[offset + 3] as u32);
    format!("{:06}", binary % 1_000_000)
}

/// Verify a 6-digit code with a ±1 step window. Malformed codes reject.
pub fn totp_verify(secret: &[u8], code: &str, unix_secs: i64) -> bool {
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    [-30, 0, 30].iter().any(|delta| totp_code(secret, unix_secs + delta) == code)
}

const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    for chunk in data.chunks(5) {
        let mut buf = [0u8; 5];
        buf[..chunk.len()].copy_from_slice(chunk);
        let n = u64::from_be_bytes([0, 0, 0, buf[0], buf[1], buf[2], buf[3], buf[4]]);
        let chars = match chunk.len() {
            1 => 2,
            2 => 4,
            3 => 5,
            4 => 7,
            _ => 8,
        };
        for i in 0..chars {
            out.push(BASE32[((n >> (35 - 5 * i)) & 31) as usize] as char);
        }
    }
    out
}

pub fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let mut out = Vec::new();
    for chunk in clean.as_bytes().chunks(8) {
        let mut n: u64 = 0;
        for &c in chunk {
            let v = BASE32.iter().position(|&b| b == c)? as u64;
            n = (n << 5) | v;
        }
        n <<= 40 - 5 * chunk.len();
        let bytes = n.to_be_bytes();
        let take = match chunk.len() {
            2 => 1,
            4 => 2,
            5 => 3,
            7 => 4,
            8 => 5,
            _ => return None,
        };
        out.extend_from_slice(&bytes[3..3 + take]);
    }
    Some(out)
}

/// Load the LAN TOTP secret from the kernel data dir, generating and
/// persisting a fresh 160-bit secret on first use. The secret never
/// leaves the data dir except as the enrollment base32 the owner scans.
pub fn load_or_create_totp_secret(dir: &Path) -> Result<Vec<u8>, LanError> {
    let path = dir.join("lan-totp-secret.b32");
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Some(secret) = base32_decode(text.trim())
        && secret.len() >= 16
    {
        return Ok(secret);
    }
    let secret = random_bytes::<20>()?.to_vec();
    std::fs::create_dir_all(dir)?;
    std::fs::write(&path, base32_encode(&secret))?;
    Ok(secret)
}

// ---- TLS identity (self-signed, persisted so the fingerprint is stable) ----

pub struct LanIdentity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    pub fingerprint: String,
}

pub fn load_or_create_identity(dir: &Path) -> Result<LanIdentity, LanError> {
    let path = dir.join("lan-cert.json");
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
        && let (Some(cert), Some(key)) = (
            value["cert_b64"].as_str().and_then(|s| B64.decode(s).ok()),
            value["key_b64"].as_str().and_then(|s| B64.decode(s).ok()),
        )
    {
        let fingerprint = fingerprint_hex(&cert);
        return Ok(LanIdentity { cert_der: cert, key_der: key, fingerprint });
    }
    let generated = rcgen::generate_simple_self_signed(vec!["ridge.local".to_string()])
        .map_err(|e| LanError::Tls(format!("self-signed cert: {e}")))?;
    let cert_der = generated.cert.der().to_vec();
    let key_der = generated.key_pair.serialize_der();
    std::fs::create_dir_all(dir)?;
    let stored = serde_json::json!({
        "cert_b64": B64.encode(&cert_der),
        "key_b64": B64.encode(&key_der),
    });
    std::fs::write(&path, stored.to_string())?;
    let fingerprint = fingerprint_hex(&cert_der);
    Ok(LanIdentity { cert_der, key_der, fingerprint })
}

#[allow(deprecated)]
fn server_config(identity: &LanIdentity) -> Result<Arc<rustls::ServerConfig>, LanError> {
    let cert = rustls::pki_types::CertificateDer::from(identity.cert_der.clone());
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
        identity.key_der.clone(),
    ));
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|e| LanError::Tls(e.to_string()))?
    .with_no_client_auth()
    .with_single_cert(vec![cert], key)
    .map_err(|e| LanError::Tls(e.to_string()))?;
    Ok(Arc::new(config))
}

/// Client verifier that pins the exact host certificate fingerprint from
/// the mDNS TXT record; any other certificate is rejected.
#[derive(Debug)]
struct PinnedFingerprintVerifier {
    expected_hex: String,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl rustls::client::danger::ServerCertVerifier for PinnedFingerprintVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &rustls::pki_types::CertificateDer<'_>,
        _intermediates: &[rustls::pki_types::CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if fingerprint_hex(end_entity.as_ref()) == self.expected_hex {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::InvalidCertificate(rustls::CertificateError::BadEncoding))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[allow(deprecated)]
fn client_config(expected_fingerprint_hex: &str) -> Result<Arc<rustls::ClientConfig>, LanError> {
    if !is_fingerprint_hex(expected_fingerprint_hex) {
        return Err(LanError::Rejected("peer advertised no valid certificate fingerprint".into()));
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|e| LanError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedFingerprintVerifier {
            expected_hex: expected_fingerprint_hex.to_ascii_lowercase(),
            provider,
        }))
        .with_no_client_auth();
    Ok(Arc::new(config))
}

// ---- Handshake frames (newline-delimited JSON over TLS) ----

fn write_frame(stream: &mut impl Write, value: &serde_json::Value) -> Result<(), LanError> {
    let mut line = serde_json::to_string(value).map_err(|e| LanError::Protocol(e.to_string()))?;
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    stream.flush()?;
    Ok(())
}

fn read_frame(reader: &mut impl Read) -> Result<(String, serde_json::Value), LanError> {
    // Frames are small; byte-wise reads keep one stream usable for both
    // directions (TLS StreamOwned cannot be cloned).
    let mut bytes = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let read = reader.read(&mut byte)?;
        if read == 0 {
            return Err(LanError::Protocol("peer closed during handshake".into()));
        }
        if byte[0] == b'\n' {
            break;
        }
        bytes.push(byte[0]);
        if bytes.len() > 16 * 1024 {
            return Err(LanError::Protocol("handshake frame too large".into()));
        }
    }
    let line = String::from_utf8(bytes)
        .map_err(|_| LanError::Protocol("handshake frame not utf-8".into()))?;
    let value: serde_json::Value = serde_json::from_str(line.trim())
        .map_err(|e| LanError::Protocol(format!("bad handshake frame: {e}")))?;
    Ok((line.trim().to_string(), value))
}

/// Host-side grant/throttle state shared across LAN connections.
#[derive(Default)]
pub struct LanGrantStore {
    /// grant_key_hash -> last TOTP-verified unix time.
    grants: HashMap<[u8; 32], i64>,
    /// grant_key_hash -> (consecutive failures, banned until unix).
    failures: HashMap<[u8; 32], (u32, i64)>,
}

impl LanGrantStore {
    pub fn new() -> Self {
        Self::default()
    }
}

/// What a completed LAN handshake established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanSessionInfo {
    pub device: String,
    pub version: u32,
    /// True when admitted via a still-valid trusted grant (no TOTP).
    pub via_grant: bool,
}

pub struct LanHostConfig {
    pub device_name: String,
    pub identity: LanIdentity,
    pub totp_secret: Vec<u8>,
}

/// Host handshake state machine over an established TLS stream:
/// hello → challenge → verify(TOTP and/or trust proof) → ok/reject.
/// TOTP is mandatory unless a trusted grant is still valid (§7.4 core).
pub fn host_handshake<S: Read + Write>(
    stream: &mut S,
    config: &LanHostConfig,
    grants: &Arc<Mutex<LanGrantStore>>,
) -> Result<LanSessionInfo, LanError> {
    let (hello_line, hello) = read_frame(stream)?;
    if hello["type"] != "hello" {
        return Err(LanError::Protocol("first frame must be hello".into()));
    }
    let device = hello["device"].as_str().unwrap_or("").trim().to_string();
    let version = hello["version"].as_u64().unwrap_or(0) as u32;
    if device.is_empty() || version != LAN_PROTOCOL_VERSION {
        let _ = write_frame(stream, &serde_json::json!({"type":"reject","reason":"bad hello"}));
        return Err(LanError::Rejected("bad hello".into()));
    }
    let ctrl_pub: [u8; 32] = hello["pubkey"]
        .as_str()
        .and_then(|s| B64.decode(s).ok())
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| LanError::Rejected("hello without controller pubkey".into()))?;

    let nonce = random_bytes::<32>()?;
    write_frame(
        stream,
        &serde_json::json!({
            "type": "challenge",
            "device": config.device_name,
            "version": LAN_PROTOCOL_VERSION,
            "fingerprint": config.identity.fingerprint,
            "nonce": B64.encode(nonce),
        }),
    )?;

    let (_line, verify) = read_frame(stream)?;
    if verify["type"] != "verify" {
        return Err(LanError::Protocol("second frame must be verify".into()));
    }
    let transcript = Sha256::digest(hello_line.as_bytes());
    let proof_ok = verify["sig"]
        .as_str()
        .and_then(|s| B64.decode(s).ok())
        .and_then(|v| <[u8; 64]>::try_from(v).ok())
        .map(|sig| crate::e2ee::verify_trust_proof(&ctrl_pub, &nonce, &transcript, &sig))
        .unwrap_or(false);
    let key = crate::e2ee::grant_key_hash(&ctrl_pub);
    let now = now_unix();
    let (grant_at, banned) = {
        let store = grants.lock().expect("grant store poisoned");
        let banned = store.failures.get(&key).map(|(_, until)| *until > now).unwrap_or(false);
        (store.grants.get(&key).copied(), banned)
    };
    if crate::e2ee::decide_trusted(proof_ok, grant_at, now, banned) {
        write_frame(
            stream,
            &serde_json::json!({"type":"ok","via":"grant","device":config.device_name}),
        )?;
        return Ok(LanSessionInfo { device, version, via_grant: true });
    }
    let totp_ok = verify["totp"]
        .as_str()
        .map(|code| totp_verify(&config.totp_secret, code, now))
        .unwrap_or(false);
    if totp_ok && !banned {
        grants.lock().expect("grant store poisoned").grants.insert(key, now);
        write_frame(
            stream,
            &serde_json::json!({"type":"ok","via":"totp","device":config.device_name}),
        )?;
        return Ok(LanSessionInfo { device, version, via_grant: false });
    }
    {
        let mut store = grants.lock().expect("grant store poisoned");
        let entry = store.failures.entry(key).or_insert((0, 0));
        entry.0 += 1;
        if entry.0 >= LAN_MAX_FAILURES {
            entry.1 = now + LAN_BAN_SECS;
            entry.0 = 0;
        }
    }
    let _ = write_frame(
        stream,
        &serde_json::json!({"type":"reject","reason":"totp verification failed"}),
    );
    Err(LanError::Rejected("totp verification failed".into()))
}

/// Controller side: connect to a discovered peer, pin its fingerprint,
/// run hello/challenge/verify. `totp` may be `None` only when a trusted
/// grant from an earlier TOTP verification is still valid host-side.
pub fn connect_lan(
    addr: SocketAddr,
    expected_fingerprint_hex: &str,
    device_name: &str,
    signing_key: &ed25519_dalek::SigningKey,
    totp: Option<&str>,
) -> Result<LanSessionInfo, LanError> {
    use ed25519_dalek::Signer;
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
    tcp.set_read_timeout(Some(Duration::from_secs(10)))?;
    let server_name = rustls::pki_types::ServerName::try_from("ridge.local")
        .map_err(|e| LanError::Tls(e.to_string()))?;
    let conn = rustls::ClientConnection::new(client_config(expected_fingerprint_hex)?, server_name)
        .map_err(|e| LanError::Tls(e.to_string()))?;
    let mut stream = rustls::StreamOwned::new(conn, tcp);
    let hello = serde_json::json!({
        "type": "hello",
        "device": device_name,
        "version": LAN_PROTOCOL_VERSION,
        "pubkey": B64.encode(signing_key.verifying_key().to_bytes()),
    });
    let hello_line = serde_json::to_string(&hello).expect("hello serializes");
    write_frame(&mut stream, &hello)?;
    let (_line, challenge) = read_frame(&mut stream)?;
    if challenge["type"] != "challenge" {
        return Err(LanError::Rejected(format!(
            "host refused hello: {}",
            challenge["reason"].as_str().unwrap_or("unknown")
        )));
    }
    // The fingerprint inside the frame must match the pinned one too.
    if challenge["fingerprint"].as_str() != Some(expected_fingerprint_hex) {
        return Err(LanError::Rejected(
            "host fingerprint frame does not match pinned fingerprint".into(),
        ));
    }
    let nonce: [u8; 32] = challenge["nonce"]
        .as_str()
        .and_then(|s| B64.decode(s).ok())
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| LanError::Protocol("challenge without nonce".into()))?;
    let transcript = Sha256::digest(hello_line.as_bytes());
    let mut msg = b"ridge-totp-trust-v1".to_vec();
    msg.extend_from_slice(&nonce);
    msg.extend_from_slice(&transcript);
    let sig = signing_key.sign(&msg);
    write_frame(
        &mut stream,
        &serde_json::json!({
            "type": "verify",
            "totp": totp,
            "sig": B64.encode(sig.to_bytes()),
        }),
    )?;
    let (_line, reply) = read_frame(&mut stream)?;
    if reply["type"] == "ok" {
        Ok(LanSessionInfo {
            device: reply["device"].as_str().unwrap_or("").to_string(),
            version: LAN_PROTOCOL_VERSION,
            via_grant: reply["via"] == "grant",
        })
    } else {
        Err(LanError::Rejected(
            reply["reason"].as_str().unwrap_or("host rejected verification").to_string(),
        ))
    }
}

// ---- LAN service (mDNS + TLS listener, gate-driven lifecycle) ----

#[derive(Debug, Clone, Default)]
pub struct LanSnapshot {
    pub listening: bool,
    pub port: u16,
    /// LAN IPv4 peers should dial (empty until listening).
    pub local_ip: String,
    pub fingerprint: String,
    pub peers: Vec<LanPeer>,
    pub accepted: usize,
    pub error: Option<String>,
}

/// Panel projection (pure): real listening state, discovered count and
/// fingerprint short code; never fabricates peers.
pub fn lan_snapshot_line(gate_lan: bool, snapshot: Option<&LanSnapshot>) -> String {
    if !gate_lan {
        return "局域网闸关闭 · 不监听、不发现".to_string();
    }
    match snapshot {
        None => "局域网闸已开 · LAN 服务启动中…".to_string(),
        Some(snap) if snap.error.is_some() => {
            format!("局域网闸已开 · LAN 服务失败（{}）", snap.error.as_deref().unwrap_or("unknown"))
        }
        Some(snap) if snap.listening => format!(
            "局域网监听中 {}:{} TLS · 指纹 {} · 发现 {} 台 · 已接入 {}",
            snap.local_ip,
            snap.port,
            fingerprint_short(&snap.fingerprint),
            snap.peers.len(),
            snap.accepted
        ),
        Some(_) => "局域网闸已开 · LAN 服务启动中…".to_string(),
    }
}

/// Compatibility projection for callers without a service handle yet.
pub fn lan_status_line(gate_lan: bool) -> String {
    lan_snapshot_line(gate_lan, None)
}

pub struct LanServiceConfig {
    pub device_name: String,
    pub data_dir: PathBuf,
    /// 0 = ephemeral (tests); production uses LAN_PORT.
    pub port: u16,
    /// Advertise/browse via mDNS; tests may disable to stay hermetic.
    pub mdns: bool,
}

pub struct LanService {
    snapshot: Arc<Mutex<LanSnapshot>>,
    stop: Arc<AtomicBool>,
    daemon: Option<mdns_sd::ServiceDaemon>,
    fullname: Option<String>,
    listener_addr: SocketAddr,
}

fn local_ipv4() -> Ipv4Addr {
    let probe = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0));
    if let Ok(socket) = probe
        && socket.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).is_ok()
        && let Ok(SocketAddr::V4(addr)) = socket.local_addr()
    {
        return *addr.ip();
    }
    Ipv4Addr::LOCALHOST
}

impl LanService {
    /// Start listening + advertising. Only call while the LAN gate is
    /// open; `stop` (or drop via gate close) unregisters and closes.
    pub fn start(config: LanServiceConfig) -> Result<Self, LanError> {
        let identity = load_or_create_identity(&config.data_dir)?;
        let totp_secret = load_or_create_totp_secret(&config.data_dir)?;
        let fingerprint = identity.fingerprint.clone();
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, config.port))?;
        let listener_addr = listener.local_addr()?;
        let port = listener_addr.port();
        let snapshot = Arc::new(Mutex::new(LanSnapshot {
            listening: true,
            port,
            local_ip: local_ipv4().to_string(),
            fingerprint: fingerprint.clone(),
            ..Default::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let grants = Arc::new(Mutex::new(LanGrantStore::new()));
        let tls = server_config(&identity)?;
        let host_config = Arc::new(LanHostConfig {
            device_name: config.device_name.clone(),
            identity,
            totp_secret,
        });
        {
            let snapshot = snapshot.clone();
            let stop = stop.clone();
            std::thread::spawn(move || {
                for incoming in listener.incoming() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(tcp) = incoming else { continue };
                    let tls = tls.clone();
                    let host_config = host_config.clone();
                    let grants = grants.clone();
                    let snapshot = snapshot.clone();
                    std::thread::spawn(move || {
                        let _ = tcp.set_read_timeout(Some(Duration::from_secs(15)));
                        let Ok(conn) = rustls::ServerConnection::new(tls) else {
                            return;
                        };
                        let mut stream = rustls::StreamOwned::new(conn, tcp);
                        if host_handshake(&mut stream, &host_config, &grants).is_ok()
                            && let Ok(mut snap) = snapshot.lock()
                        {
                            snap.accepted += 1;
                        }
                    });
                }
            });
        }
        let (daemon, fullname) = if config.mdns {
            match Self::start_mdns(&config.device_name, port, &fingerprint, snapshot.clone()) {
                Ok(pair) => (Some(pair.0), Some(pair.1)),
                Err(err) => {
                    if let Ok(mut snap) = snapshot.lock() {
                        snap.error = Some(format!("mDNS: {err}"));
                    }
                    (None, None)
                }
            }
        } else {
            (None, None)
        };
        Ok(Self { snapshot, stop, daemon, fullname, listener_addr })
    }

    fn start_mdns(
        device_name: &str,
        port: u16,
        fingerprint: &str,
        snapshot: Arc<Mutex<LanSnapshot>>,
    ) -> Result<(mdns_sd::ServiceDaemon, String), LanError> {
        let daemon =
            mdns_sd::ServiceDaemon::new().map_err(|e| LanError::Protocol(e.to_string()))?;
        let host_name = format!("{}.local.", device_name.replace(' ', "-"));
        let props: Vec<(String, String)> = txt_properties(fingerprint);
        let prop_refs: Vec<(&str, &str)> =
            props.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let info = mdns_sd::ServiceInfo::new(
            LAN_SERVICE_TYPE,
            device_name,
            &host_name,
            IpAddr::V4(local_ipv4()),
            port,
            &prop_refs[..],
        )
        .map_err(|e| LanError::Protocol(e.to_string()))?;
        let fullname = info.get_fullname().to_string();
        daemon.register(info).map_err(|e| LanError::Protocol(e.to_string()))?;
        let receiver =
            daemon.browse(LAN_SERVICE_TYPE).map_err(|e| LanError::Protocol(e.to_string()))?;
        let own = fullname.clone();
        std::thread::spawn(move || {
            while let Ok(event) = receiver.recv() {
                match event {
                    mdns_sd::ServiceEvent::ServiceResolved(info) => {
                        if info.get_fullname() == own {
                            continue;
                        }
                        let props: Vec<(&str, &str)> =
                            info.get_properties().iter().map(|p| (p.key(), p.val_str())).collect();
                        let (_version, fp) = parse_txt_properties(props);
                        let host = info
                            .get_addresses()
                            .iter()
                            .next()
                            .map(|a| a.to_string())
                            .unwrap_or_default();
                        let peer = LanPeer {
                            name: info
                                .get_fullname()
                                .trim_end_matches(LAN_SERVICE_TYPE)
                                .trim_end_matches('.')
                                .to_string(),
                            host,
                            port: info.get_port(),
                            ca_fingerprint: fp,
                        };
                        if let Ok(mut snap) = snapshot.lock()
                            && !snap.peers.contains(&peer)
                        {
                            snap.peers.push(peer);
                        }
                    }
                    mdns_sd::ServiceEvent::ServiceRemoved(_ty, name) => {
                        if let Ok(mut snap) = snapshot.lock() {
                            snap.peers.retain(|p| !name.starts_with(&p.name));
                        }
                    }
                    _ => {}
                }
            }
        });
        Ok((daemon, fullname))
    }

    pub fn snapshot(&self) -> LanSnapshot {
        self.snapshot.lock().map(|snap| snap.clone()).unwrap_or_default()
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.listener_addr
    }

    /// Gate close: unregister mDNS, stop accepting. Existing handshake
    /// threads finish on their read timeout; no new connections land.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let (Some(daemon), Some(fullname)) = (self.daemon.take(), self.fullname.take()) {
            let _ = daemon.unregister(&fullname);
            let _ = daemon.shutdown();
        }
        // Wake the accept loop so it observes the stop flag.
        let _ = TcpStream::connect_timeout(&self.listener_addr, Duration::from_millis(300));
        if let Ok(mut snap) = self.snapshot.lock() {
            snap.listening = false;
            snap.peers.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ridge-lan-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn txt_codec_roundtrips_and_rejects_bad_fingerprint() {
        let fp = "a".repeat(64);
        let props = txt_properties(&fp);
        let refs: Vec<(&str, &str)> = props.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let (version, parsed) = parse_txt_properties(refs);
        assert_eq!(version, Some(LAN_PROTOCOL_VERSION));
        assert_eq!(parsed.as_deref(), Some(fp.as_str()));
        let (version, parsed) = parse_txt_properties([("v", "1"), ("fp", "not-a-fingerprint")]);
        assert_eq!(version, Some(1));
        assert_eq!(parsed, None, "invalid fingerprint must not be trusted");
        assert_eq!(fingerprint_short(&fp), "aaaaaaaa…aaaa");
    }

    #[test]
    fn totp_rfc6238_vector_and_window() {
        // RFC 6238 SHA-1 test secret "12345678901234567890".
        let secret = b"12345678901234567890";
        assert_eq!(totp_code(secret, 59), "287082");
        assert!(totp_verify(secret, "287082", 59));
        assert!(totp_verify(secret, "287082", 89), "next step window");
        assert!(!totp_verify(secret, "287082", 200), "expired rejects");
        assert!(!totp_verify(secret, "000000", 59));
        assert!(!totp_verify(secret, "28708", 59), "malformed rejects");
        assert!(!totp_verify(secret, "abcdef", 59));
    }

    #[test]
    fn base32_roundtrip_and_secret_persistence() {
        let data: Vec<u8> = (0u8..20).collect();
        assert_eq!(base32_decode(&base32_encode(&data)).unwrap(), data);
        let dir = temp_dir("secret");
        let first = load_or_create_totp_secret(&dir).unwrap();
        let second = load_or_create_totp_secret(&dir).unwrap();
        assert_eq!(first, second, "secret persists across restarts");
        assert_eq!(first.len(), 20);
    }

    #[test]
    fn identity_fingerprint_is_stable() {
        let dir = temp_dir("identity");
        let first = load_or_create_identity(&dir).unwrap();
        let second = load_or_create_identity(&dir).unwrap();
        assert_eq!(first.fingerprint, second.fingerprint);
        assert!(is_fingerprint_hex(&first.fingerprint));
        assert_eq!(first.fingerprint, fingerprint_hex(&first.cert_der));
    }

    #[test]
    fn snapshot_projection_is_honest() {
        assert!(lan_snapshot_line(false, None).contains("关闭"));
        assert!(lan_snapshot_line(true, None).contains("启动中"));
        let snap = LanSnapshot {
            listening: true,
            port: LAN_PORT,
            local_ip: "192.168.1.9".into(),
            fingerprint: "b".repeat(64),
            peers: vec![LanPeer {
                name: "peer".into(),
                host: "192.168.1.8".into(),
                port: LAN_PORT,
                ca_fingerprint: None,
            }],
            accepted: 2,
            error: None,
        };
        let line = lan_snapshot_line(true, Some(&snap));
        assert!(line.contains("192.168.1.9:5001"), "{line}");
        assert!(line.contains("发现 1 台"), "{line}");
        assert!(line.contains("已接入 2"), "{line}");
        assert_eq!(snap.peers[0].line(), "peer · 192.168.1.8:5001");
    }

    fn start_test_service(tag: &str) -> (LanService, PathBuf) {
        let dir = temp_dir(tag);
        let service = LanService::start(LanServiceConfig {
            device_name: "test-host".into(),
            data_dir: dir.clone(),
            port: 0,
            mdns: false,
        })
        .unwrap();
        (service, dir)
    }

    #[test]
    fn loopback_tls_handshake_totp_then_grant() {
        let (service, dir) = start_test_service("loopback");
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), service.local_addr().port());
        let fp = service.snapshot().fingerprint;
        let secret = load_or_create_totp_secret(&dir).unwrap();
        let key = ed25519_dalek::SigningKey::from_bytes(&[3u8; 32]);

        // Wrong TOTP rejects.
        let err = connect_lan(addr, &fp, "ctrl", &key, Some("000000")).unwrap_err();
        assert!(format!("{err}").contains("totp"), "{err}");

        // Correct TOTP admits and records a grant.
        let code = totp_code(&secret, now_unix());
        let session = connect_lan(addr, &fp, "ctrl", &key, Some(&code)).unwrap();
        assert_eq!(session.device, "test-host");
        assert!(!session.via_grant);

        // Grant path: no TOTP, trust proof only.
        let session = connect_lan(addr, &fp, "ctrl", &key, None).unwrap();
        assert!(session.via_grant, "valid grant must admit without TOTP");

        // A different controller key has no grant and no TOTP: rejects.
        let other = ed25519_dalek::SigningKey::from_bytes(&[4u8; 32]);
        assert!(connect_lan(addr, &fp, "ctrl2", &other, None).is_err());
        service.stop();
    }

    #[test]
    fn fingerprint_mismatch_is_rejected_at_tls() {
        let (service, dir) = start_test_service("pinning");
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), service.local_addr().port());
        let secret = load_or_create_totp_secret(&dir).unwrap();
        let code = totp_code(&secret, now_unix());
        let key = ed25519_dalek::SigningKey::from_bytes(&[5u8; 32]);
        let wrong_fp = "c".repeat(64);
        assert!(
            connect_lan(addr, &wrong_fp, "ctrl", &key, Some(&code)).is_err(),
            "pinned fingerprint mismatch must reject even with valid TOTP"
        );
        // Missing/invalid fingerprint never connects.
        assert!(connect_lan(addr, "xyz", "ctrl", &key, Some(&code)).is_err());
        service.stop();
    }

    #[test]
    fn gate_close_stops_listener() {
        let (service, _dir) = start_test_service("gate");
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), service.local_addr().port());
        assert!(service.snapshot().listening);
        service.stop();
        // Listener thread exits after the wake-up connection; new
        // connections then refuse (allow a brief settle).
        let mut refused = false;
        for _ in 0..20 {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_err() {
                refused = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(refused, "closed gate must refuse new connections");
    }
}
