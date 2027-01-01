//! ridge-cloud protocol client (contract authority:
//! `ridge-cloud/docs/ridge-cloud-protocol.md`).
//!
//! Increment 1 (CHG-064): configuration, §2 envelope parsing, §4.6 health
//! probing over real HTTPS, §1.1 naming validation + tenant host building,
//! and §4.4 device-pairing response shapes. Login, signaling WebSocket and
//! the WebRTC/E2EE channel land in later increments; nothing here fabricates
//! a session or an online state.

use std::time::Duration;

use serde::Deserialize;

/// Production base zone (contract §1).
pub const DEFAULT_BASE_URL: &str = "https://9527127.xyz";
/// Environment override for local/self-hosted cloud instances.
pub const BASE_URL_ENV: &str = "RIDGE_CLOUD_BASE_URL";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudConfig {
    base_url: String,
}

impl Default for CloudConfig {
    fn default() -> Self {
        Self::from_env()
    }
}

impl CloudConfig {
    pub fn from_env() -> Self {
        match std::env::var(BASE_URL_ENV) {
            Ok(raw) if !raw.trim().is_empty() => {
                Self::new(&raw).unwrap_or_else(|_| Self::production())
            }
            _ => Self::production(),
        }
    }

    pub fn production() -> Self {
        Self { base_url: DEFAULT_BASE_URL.to_string() }
    }

    /// Accepts `http(s)://host[:port]` with no path; trailing slash trimmed.
    pub fn new(raw: &str) -> Result<Self, CloudError> {
        let trimmed = raw.trim().trim_end_matches('/');
        let rest = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .ok_or_else(|| CloudError::Config(format!("base url must be http(s): {raw}")))?;
        if rest.is_empty() || rest.contains('/') || rest.contains(char::is_whitespace) {
            return Err(CloudError::Config(format!("base url must be scheme + host only: {raw}")));
        }
        Ok(Self { base_url: trimmed.to_string() })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn api_url(&self, path: &str) -> String {
        format!("{}/api/v1{}", self.base_url, path)
    }

    /// Tenant entry for one device (contract §1): `{device}-{username}.{zone}`.
    /// The zone is derived from the base URL host.
    pub fn tenant_host(&self, device: &str, username: &str) -> Result<String, CloudError> {
        validate_device_name(device)?;
        validate_username(username)?;
        let host = self
            .base_url
            .split("://")
            .nth(1)
            .unwrap_or_default()
            .split(':')
            .next()
            .unwrap_or_default();
        Ok(format!("{device}-{username}.{host}"))
    }
}

/// Contract §1.1: `^[a-z0-9]{3,20}$` (no hyphens, so tenant labels split
/// unambiguously on the last hyphen).
pub fn validate_username(username: &str) -> Result<(), CloudError> {
    let ok = (3..=20).contains(&username.len())
        && username.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    if ok {
        Ok(())
    } else {
        Err(CloudError::Config(format!("username must be 3-20 chars of [a-z0-9]: {username}")))
    }
}

/// Contract §1.1: `^[a-z0-9]([a-z0-9-]*[a-z0-9])?$`, 3-30 chars, no `--`.
pub fn validate_device_name(device: &str) -> Result<(), CloudError> {
    let bytes = device.as_bytes();
    let edge_ok = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let ok = (3..=30).contains(&device.len())
        && bytes.first().is_some_and(|b| edge_ok(*b))
        && bytes.last().is_some_and(|b| edge_ok(*b))
        && !device.contains("--")
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-');
    if ok {
        Ok(())
    } else {
        Err(CloudError::Config(format!(
            "device name must be 3-30 chars of [a-z0-9-], no leading/trailing/double hyphen: {device}"
        )))
    }
}

/// A valid device name derived from the machine name, for pre-filling
/// the desktop pairing form: lowercase, anything outside `[a-z0-9-]`
/// becomes a hyphen, runs collapse, edges trim, 3..=30 chars. Falls
/// back to `home-pc` when nothing usable remains.
pub fn default_device_name(machine: &str) -> String {
    let mut out = String::new();
    for c in machine.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut name = out.trim_matches('-').to_string();
    name.truncate(30);
    let name = name.trim_end_matches('-').to_string();
    if validate_device_name(&name).is_ok() {
        name
    } else {
        "home-pc".to_string()
    }
}

#[derive(Debug)]
pub enum CloudError {
    Config(String),
    Transport(String),
    Http(u16),
    /// Contract §2 error envelope: stable `code`, human `message`.
    Api {
        code: String,
        message: String,
    },
    Parse(String),
}

impl std::fmt::Display for CloudError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Config(msg) => write!(f, "config: {msg}"),
            Self::Transport(msg) => write!(f, "transport: {msg}"),
            Self::Http(status) => write!(f, "http {status}"),
            Self::Api { code, message } => write!(f, "{code}: {message}"),
            Self::Parse(msg) => write!(f, "parse: {msg}"),
        }
    }
}

impl std::error::Error for CloudError {}

#[derive(Debug, Deserialize)]
struct Envelope<T> {
    ok: bool,
    data: Option<T>,
    error: Option<EnvelopeError>,
}

#[derive(Debug, Deserialize)]
struct EnvelopeError {
    code: String,
    message: String,
}

/// Parse a contract §2 envelope body into its `data` payload.
pub fn parse_envelope<T: for<'de> Deserialize<'de>>(body: &str) -> Result<T, CloudError> {
    let envelope: Envelope<T> =
        serde_json::from_str(body).map_err(|e| CloudError::Parse(e.to_string()))?;
    if envelope.ok {
        envelope.data.ok_or_else(|| CloudError::Parse("ok envelope without data".to_string()))
    } else {
        match envelope.error {
            Some(err) => Err(CloudError::Api { code: err.code, message: err.message }),
            None => Err(CloudError::Parse("error envelope without error".to_string())),
        }
    }
}

/// Contract §4.6 health payload.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Health {
    pub version: String,
    #[serde(rename = "uptimeSecs")]
    pub uptime_secs: u64,
}

/// Real HTTPS health probe. Blocking; callers run it off the UI thread and
/// project the result (the panel never owns the connection).
pub fn probe_health(config: &CloudConfig, timeout: Duration) -> Result<Health, CloudError> {
    let agent: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(timeout)).build().into();
    let mut response = agent.get(&config.api_url("/health")).call().map_err(|e| match e {
        ureq::Error::StatusCode(status) => CloudError::Http(status),
        other => CloudError::Transport(other.to_string()),
    })?;
    let body =
        response.body_mut().read_to_string().map_err(|e| CloudError::Transport(e.to_string()))?;
    parse_envelope(&body)
}

/// Contract §4.4 `POST /device/code` response.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PairingCode {
    pub pairing_code: String,
    pub poll_token: String,
    pub expires_in: u64,
}

/// Contract §4.4 `POST /device/poll` response states. The device token in
/// `Bound` is a credential: persist it in the kernel data directory, never
/// log it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PollStatus {
    Pending,
    Expired,
    Bound { token: String, device_name: String, username: String },
}

#[derive(Debug, Deserialize)]
struct PollBody {
    status: String,
    token: Option<String>,
    device_name: Option<String>,
    username: Option<String>,
}

pub fn parse_poll_status(body: &str) -> Result<PollStatus, CloudError> {
    let poll: PollBody = parse_envelope(body)?;
    match poll.status.as_str() {
        "pending" => Ok(PollStatus::Pending),
        "expired" => Ok(PollStatus::Expired),
        "bound" => Ok(PollStatus::Bound {
            token: poll
                .token
                .ok_or_else(|| CloudError::Parse("bound without token".to_string()))?,
            device_name: poll
                .device_name
                .ok_or_else(|| CloudError::Parse("bound without device_name".to_string()))?,
            username: poll
                .username
                .ok_or_else(|| CloudError::Parse("bound without username".to_string()))?,
        }),
        other => Err(CloudError::Parse(format!("unknown poll status: {other}"))),
    }
}

// ---- Increment 2 (CHG-065): login, device bind/pairing, credentials ----
// Contract §4.1 / §4.4. Tokens are credentials: they travel in request
// bodies/headers and the kernel data directory only — never in logs, Debug
// output, or panel projections.

/// Contract §4.1 `user` object (shared shape).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CloudUser {
    pub id: String,
    pub email: String,
    pub username: Option<String>,
    pub plan: String,
    pub quota: u32,
    #[serde(rename = "enabledCount")]
    pub enabled_count: u32,
    #[serde(default)]
    pub devices: Vec<CloudDevice>,
}

/// One device row in `user.devices` / `GET /devices` (§4.4).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CloudDevice {
    pub name: String,
    #[serde(rename = "createdAt")]
    pub created_at: u64,
    pub enabled: bool,
}

/// `POST /auth/login` response: 15-minute access token + user (§3/§4.1).
/// The access token is short-lived; only the device token is persisted.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct LoginResponse {
    pub token: String,
    pub user: CloudUser,
    /// ridge_sso refresh cookie from Set-Cookie (native only, never in
    /// JSON body). Without it the 15-min access token cannot renew and
    /// local login silently dies.
    #[serde(skip)]
    pub refresh_token: Option<String>,
}

impl std::fmt::Debug for LoginResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginResponse")
            .field("token", &"<redacted>")
            .field("user", &self.user)
            .finish()
    }
}

/// `POST /device/bind` response (§4.4 self-service bind): the long-lived
/// device JWT (180d, §3) plus the public tenant entry.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct BindResponse {
    pub token: String,
    pub device_name: String,
    pub username: String,
    pub public_entry: String,
}

impl std::fmt::Debug for BindResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BindResponse")
            .field("token", &"<redacted>")
            .field("device_name", &self.device_name)
            .field("username", &self.username)
            .field("public_entry", &self.public_entry)
            .finish()
    }
}

/// Pure request construction (unit-tested without network): `(url, json body)`.
pub fn login_request(config: &CloudConfig, email: &str, password: &str) -> (String, String) {
    (
        config.api_url("/auth/login"),
        serde_json::json!({ "email": email, "password": password }).to_string(),
    )
}

pub fn bind_request(
    config: &CloudConfig,
    device_name: &str,
) -> Result<(String, String), CloudError> {
    validate_device_name(device_name)?;
    Ok((
        config.api_url("/device/bind"),
        serde_json::json!({ "device_name": device_name }).to_string(),
    ))
}

pub fn device_code_request(config: &CloudConfig) -> (String, String) {
    (config.api_url("/device/code"), "{}".to_string())
}

pub fn poll_request(config: &CloudConfig, poll_token: &str) -> (String, String) {
    (config.api_url("/device/poll"), serde_json::json!({ "poll_token": poll_token }).to_string())
}

pub fn parse_sso_cookie(set_cookie: &str) -> Option<String> {
    let first = set_cookie.split(';').next()?.trim();
    let (name, value) = first.split_once('=')?;
    (name.trim() == "ridge_sso" && !value.trim().is_empty()).then(|| value.trim().to_string())
}

fn post_json(
    url: &str,
    body: &str,
    bearer: Option<&str>,
    timeout: Duration,
) -> Result<String, CloudError> {
    post_json_cookies(url, body, bearer, timeout).map(|(text, _)| text)
}

fn post_json_cookies(
    url: &str,
    body: &str,
    bearer: Option<&str>,
    timeout: Duration,
) -> Result<(String, Vec<String>), CloudError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into();
    let mut request = agent.post(url).header("Content-Type", "application/json");
    if let Some(token) = bearer {
        request = request.header("Authorization", &format!("Bearer {token}"));
    }
    let mut response = request.send(body).map_err(|e| CloudError::Transport(e.to_string()))?;
    let status = response.status().as_u16();
    let cookies: Vec<String> = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok().map(str::to_string))
        .collect();
    let text =
        response.body_mut().read_to_string().map_err(|e| CloudError::Transport(e.to_string()))?;
    if (200..300).contains(&status) {
        Ok((text, cookies))
    } else {
        // Error bodies still carry the §2 envelope with a stable code.
        match parse_envelope::<serde_json::Value>(&text) {
            Err(api @ CloudError::Api { .. }) => Err(api),
            _ => Err(CloudError::Http(status)),
        }
    }
}

/// Real login (§4.1). Blocking; run off the UI thread. The password and the
/// returned access token must never be logged.
pub fn login(
    config: &CloudConfig,
    email: &str,
    password: &str,
    timeout: Duration,
) -> Result<LoginResponse, CloudError> {
    let (url, body) = login_request(config, email, password);
    let (text, cookies) = post_json_cookies(&url, &body, None, timeout)?;
    let mut response: LoginResponse = parse_envelope(&text)?;
    response.refresh_token = cookies.iter().find_map(|c| parse_sso_cookie(c));
    Ok(response)
}

/// Renew short access token via persisted refresh cookie
/// (GET /auth/session, sliding 3-day server session).
pub fn refresh_session(
    config: &CloudConfig,
    refresh_token: &str,
    timeout: Duration,
) -> Result<LoginResponse, CloudError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent
        .get(&config.api_url("/auth/session"))
        .header("Cookie", &format!("ridge_sso={refresh_token}"))
        .call()
        .map_err(|e| CloudError::Transport(e.to_string()))?;
    let status = response.status().as_u16();
    let cookies: Vec<String> = response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok().map(str::to_string))
        .collect();
    let text =
        response.body_mut().read_to_string().map_err(|e| CloudError::Transport(e.to_string()))?;
    if !(200..300).contains(&status) {
        return match parse_envelope::<serde_json::Value>(&text) {
            Err(api @ CloudError::Api { .. }) => Err(api),
            _ => Err(CloudError::Http(status)),
        };
    }
    let mut parsed: LoginResponse = parse_envelope(&text)?;
    parsed.refresh_token = cookies
        .iter()
        .find_map(|c| parse_sso_cookie(c))
        .or_else(|| Some(refresh_token.to_string()));
    Ok(parsed)
}

/// Self-service device bind (§4.4): access token in, device token out.
pub fn bind_device(
    config: &CloudConfig,
    access_token: &str,
    device_name: &str,
    timeout: Duration,
) -> Result<BindResponse, CloudError> {
    let (url, body) = bind_request(config, device_name)?;
    parse_envelope(&post_json(&url, &body, Some(access_token), timeout)?)
}

/// Device Code Flow start (§4.4, for headless/CLI entry).
pub fn request_pairing_code(
    config: &CloudConfig,
    timeout: Duration,
) -> Result<PairingCode, CloudError> {
    let (url, body) = device_code_request(config);
    parse_envelope(&post_json(&url, &body, None, timeout)?)
}

/// Device Code Flow poll (§4.4); callers poll every ~2s until bound/expired.
pub fn poll_pairing(
    config: &CloudConfig,
    poll_token: &str,
    timeout: Duration,
) -> Result<PollStatus, CloudError> {
    let (url, body) = poll_request(config, poll_token);
    parse_poll_status(&post_json(&url, &body, None, timeout)?)
}

/// Which frontend entry owns this kernel data directory. Desktop and CLI
/// data directories are isolated (desktop-cli-kernel-architecture, pattern
/// A): installing/running one never overwrites the other's credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelEntry {
    Desktop,
    Cli,
}

/// Environment override for the kernel data directory (tests/self-hosted).
pub const DATA_DIR_ENV: &str = "RIDGE_KERNEL_DATA_DIR";

/// Kernel data directory for one entry: `%APPDATA%\RidgeNext\kernel` for the
/// desktop, `%APPDATA%\RidgeNextCli\kernel` for the CLI (Windows); XDG data
/// equivalents elsewhere. `RIDGE_KERNEL_DATA_DIR` wins when set.
pub fn kernel_data_dir(entry: KernelEntry) -> std::path::PathBuf {
    if let Ok(raw) = std::env::var(DATA_DIR_ENV)
        && !raw.trim().is_empty()
    {
        return std::path::PathBuf::from(raw);
    }
    let app = match entry {
        KernelEntry::Desktop => "RidgeNext",
        KernelEntry::Cli => "RidgeNextCli",
    };
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    #[cfg(not(windows))]
    let base =
        std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| {
            std::env::var_os("HOME")
                .map(|h| std::path::PathBuf::from(h).join(".local/share"))
                .unwrap_or_else(|| std::path::PathBuf::from("."))
        });
    base.join(app).join("kernel")
}

/// Persisted device enrollment. `device_token` is a credential: Debug is
/// redacted and it is never projected into the panel.
#[derive(Clone, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct Credentials {
    pub username: String,
    pub device_name: String,
    pub public_entry: String,
    pub device_token: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .field("device_name", &self.device_name)
            .field("public_entry", &self.public_entry)
            .field("device_token", &"<redacted>")
            .finish()
    }
}

impl From<&BindResponse> for Credentials {
    fn from(bind: &BindResponse) -> Self {
        Self {
            username: bind.username.clone(),
            device_name: bind.device_name.clone(),
            public_entry: bind.public_entry.clone(),
            device_token: bind.token.clone(),
        }
    }
}

fn credentials_path(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join("credentials.json")
}

/// Persist credentials under the kernel data directory (created if needed).
pub fn save_credentials(dir: &std::path::Path, creds: &Credentials) -> Result<(), CloudError> {
    std::fs::create_dir_all(dir).map_err(|e| CloudError::Config(e.to_string()))?;
    let body = serde_json::to_string_pretty(creds).map_err(|e| CloudError::Parse(e.to_string()))?;
    std::fs::write(credentials_path(dir), body).map_err(|e| CloudError::Config(e.to_string()))
}

/// Load credentials: `Ok(None)` when never enrolled; a corrupt file is an
/// honest error, never a fabricated enrollment.
pub fn load_credentials(dir: &std::path::Path) -> Result<Option<Credentials>, CloudError> {
    match std::fs::read_to_string(credentials_path(dir)) {
        Ok(body) => serde_json::from_str(&body)
            .map(Some)
            .map_err(|e| CloudError::Parse(format!("credentials file corrupt: {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(CloudError::Config(e.to_string())),
    }
}

/// Panel account projection (pure): enrolled identity or the honest
/// not-enrolled stage. Never includes the token.
pub fn account_status_line(creds: Option<&Credentials>) -> String {
    match creds {
        Some(c) => {
            format!("已配对 · 账号 {} · 设备 {} · {}", c.username, c.device_name, c.public_entry)
        }
        None => "未登录/未配对 · 登录后绑定本机设备获得公网入口".to_string(),
    }
}

// ---- Increment 4 (CHG-067): ICE servers (§5.2) ----

/// One ICE server entry from `GET /api/v1/ice-servers` (§5.2). TURN entries
/// carry time-limited credentials when the cloud deploys TURN; v1 returns
/// STUN only. Clients must fetch this list instead of hardcoding servers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct IceServer {
    pub urls: Vec<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub credential: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IceServersPayload {
    #[serde(rename = "iceServers")]
    ice_servers: Vec<IceServer>,
}

/// Parse an ice-servers envelope body (pure, unit-tested).
pub fn parse_ice_servers(body: &str) -> Result<Vec<IceServer>, CloudError> {
    Ok(parse_envelope::<IceServersPayload>(body)?.ice_servers)
}

/// Fetch ICE servers with a bearer token (device JWT for the host role).
/// Blocking; run off the UI thread.
pub fn fetch_ice_servers(
    config: &CloudConfig,
    bearer: &str,
    timeout: Duration,
) -> Result<Vec<IceServer>, CloudError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = agent
        .get(&config.api_url("/ice-servers"))
        .header("Authorization", &format!("Bearer {bearer}"))
        .call()
        .map_err(|e| CloudError::Transport(e.to_string()))?;
    let status = response.status().as_u16();
    let text =
        response.body_mut().read_to_string().map_err(|e| CloudError::Transport(e.to_string()))?;
    if (200..300).contains(&status) {
        parse_ice_servers(&text)
    } else {
        match parse_envelope::<serde_json::Value>(&text) {
            Err(api @ CloudError::Api { .. }) => Err(api),
            _ => Err(CloudError::Http(status)),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_to_production_and_validates() {
        assert_eq!(CloudConfig::production().base_url(), DEFAULT_BASE_URL);
        assert_eq!(
            CloudConfig::new("https://example.com/").unwrap().base_url(),
            "https://example.com"
        );
        assert!(CloudConfig::new("example.com").is_err());
        assert!(CloudConfig::new("https://example.com/path").is_err());
        assert_eq!(
            CloudConfig::production().api_url("/health"),
            "https://9527127.xyz/api/v1/health"
        );
    }

    #[test]
    fn tenant_host_follows_contract_naming() {
        let config = CloudConfig::production();
        assert_eq!(
            config.tenant_host("my-laptop", "alice").unwrap(),
            "my-laptop-alice.9527127.xyz"
        );
        assert!(config.tenant_host("-bad", "alice").is_err());
        assert!(config.tenant_host("a--b", "alice").is_err());
        assert!(config.tenant_host("my-laptop", "al-ice").is_err());
        assert!(config.tenant_host("my-laptop", "ab").is_err());
    }

    #[test]
    fn envelope_parses_health_and_errors() {
        let health: Health =
            parse_envelope(r#"{"ok":true,"data":{"version":"0.0.7","uptimeSecs":42}}"#).unwrap();
        assert_eq!(health.version, "0.0.7");
        assert_eq!(health.uptime_secs, 42);
        let err = parse_envelope::<Health>(
            r#"{"ok":false,"error":{"code":"NOT_PREMIUM","message":"no"}}"#,
        )
        .unwrap_err();
        assert!(matches!(err, CloudError::Api { code, .. } if code == "NOT_PREMIUM"));
        assert!(parse_envelope::<Health>("not json").is_err());
    }

    #[test]
    fn poll_status_parses_all_states() {
        assert_eq!(
            parse_poll_status(r#"{"ok":true,"data":{"status":"pending"}}"#).unwrap(),
            PollStatus::Pending
        );
        assert_eq!(
            parse_poll_status(r#"{"ok":true,"data":{"status":"expired"}}"#).unwrap(),
            PollStatus::Expired
        );
        let bound = parse_poll_status(
            r#"{"ok":true,"data":{"status":"bound","token":"t","device_name":"d1x","username":"alice"}}"#,
        )
        .unwrap();
        assert!(matches!(bound, PollStatus::Bound { device_name, .. } if device_name == "d1x"));
        assert!(parse_poll_status(r#"{"ok":true,"data":{"status":"bound"}}"#).is_err());
    }

    #[test]
    fn auth_requests_follow_contract_shapes() {
        let config = CloudConfig::production();
        let (url, body) = login_request(&config, "a@b.com", "pw");
        assert_eq!(url, "https://9527127.xyz/api/v1/auth/login");
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["email"], "a@b.com");
        let (url, body) = bind_request(&config, "my-laptop").unwrap();
        assert_eq!(url, "https://9527127.xyz/api/v1/device/bind");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap()["device_name"],
            "my-laptop"
        );
        assert!(bind_request(&config, "-bad").is_err());
        assert_eq!(device_code_request(&config).0, "https://9527127.xyz/api/v1/device/code");
        assert!(poll_request(&config, "pt").1.contains("pt"));
    }

    #[test]
    fn login_and_bind_responses_parse_and_redact() {
        let login: LoginResponse = parse_envelope(
            r#"{"ok":true,"data":{"token":"secret-access","user":{"id":"u1","email":"a@b.com","username":"alice","plan":"free","quota":2,"enabledCount":1,"devices":[{"name":"my-laptop","createdAt":1690000000,"enabled":true}]}}}"#,
        )
        .unwrap();
        assert_eq!(login.user.username.as_deref(), Some("alice"));
        assert_eq!(login.user.devices[0].name, "my-laptop");
        assert!(!format!("{login:?}").contains("secret-access"));
        let bind: BindResponse = parse_envelope(
            r#"{"ok":true,"data":{"token":"secret-device","device_name":"my-laptop","username":"alice","public_entry":"https://my-laptop-alice.9527127.xyz"}}"#,
        )
        .unwrap();
        assert!(!format!("{bind:?}").contains("secret-device"));
        let creds = Credentials::from(&bind);
        assert!(!format!("{creds:?}").contains("secret-device"));
        assert!(account_status_line(Some(&creds)).contains("my-laptop-alice"));
        assert!(account_status_line(None).contains("未登录"));
        // §2 error envelope keeps its stable code (e.g. bind gate).
        let err = parse_envelope::<BindResponse>(
            r#"{"ok":false,"error":{"code":"USERNAME_REQUIRED","message":"set username first"}}"#,
        )
        .unwrap_err();
        assert!(matches!(err, CloudError::Api { code, .. } if code == "USERNAME_REQUIRED"));
    }

    #[test]
    #[test]
    fn sso_cookie_parsed_from_set_cookie() {
        assert_eq!(
            parse_sso_cookie("ridge_sso=abc123; Domain=.9527127.xyz; HttpOnly; Secure"),
            Some("abc123".to_string())
        );
        assert_eq!(parse_sso_cookie("other=1; Path=/"), None);
        assert_eq!(parse_sso_cookie("ridge_sso=; Max-Age=0"), None);
    }

    fn credentials_roundtrip_and_corrupt_is_honest() {
        let dir = std::env::temp_dir().join(format!("ridge-kernel-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_credentials(&dir).unwrap(), None);
        let creds = Credentials {
            username: "alice".into(),
            device_name: "my-laptop".into(),
            public_entry: "https://my-laptop-alice.9527127.xyz".into(),
            device_token: "secret-device".into(),
        };
        save_credentials(&dir, &creds).unwrap();
        assert_eq!(load_credentials(&dir).unwrap(), Some(creds));
        std::fs::write(dir.join("credentials.json"), "not json").unwrap();
        assert!(load_credentials(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        // Desktop/CLI data directories are isolated (pattern A).
        assert_ne!(kernel_data_dir(KernelEntry::Desktop), kernel_data_dir(KernelEntry::Cli));
    }

    #[test]
    fn default_device_name_is_always_bindable() {
        assert_eq!(default_device_name("WIN-E3T2907OD78"), "win-e3t2907od78");
        assert_eq!(default_device_name("My PC (home)"), "my-pc-home");
        assert_eq!(default_device_name("---"), "home-pc");
        assert_eq!(default_device_name("ab"), "home-pc");
        let long = default_device_name(&"a".repeat(60));
        assert!(validate_device_name(&long).is_ok(), "{long}");
    }
}
