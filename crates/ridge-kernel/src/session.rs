//! Login persistence (CHG-069): the user JWT from `POST /auth/login`
//! (§4.1, scope=user) persisted under the kernel data directory so the
//! desktop panel, the controller thread and the CLI entry stop depending
//! on the `RIDGE_USER_TOKEN` dev env var. The env var remains an explicit
//! override (dev/self-hosted). Tokens and passwords are credentials: they
//! live in request bodies and this file only — never in logs, Debug
//! output, or panel/CLI projections.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::cloud::{CloudConfig, CloudError, LoginResponse, login, refresh_session};

/// Environment override for the user JWT (dev/self-hosted). When set and
/// non-empty it wins over the persisted session, matching the pre-CHG-069
/// dev path; production entries persist via [`login_and_persist`].
pub const USER_TOKEN_ENV: &str = "RIDGE_USER_TOKEN";

/// Persisted login session (`session.json` in the kernel data directory,
/// beside `credentials.json`). `user_token` is a credential: Debug is
/// redacted and it is never projected to a frontend.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserSession {
    pub email: String,
    pub username: Option<String>,
    pub user_token: String,
    /// Unix seconds when the login completed.
    pub saved_at_unix: u64,
    /// `exp` claim decoded from the JWT at save time (projection only;
    /// the cloud still verifies the signature on every call).
    pub expires_at_unix: Option<u64>,
    /// ridge_sso refresh cookie (sliding 3d). Absent in pre-fix files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Account plan at last login/refresh (free/premium/trial...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
}

impl std::fmt::Debug for UserSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserSession")
            .field("email", &self.email)
            .field("username", &self.username)
            .field("user_token", &"<redacted>")
            .field("saved_at_unix", &self.saved_at_unix)
            .field("expires_at_unix", &self.expires_at_unix)
            .field("refresh_token", &"<redacted>")
            .field("plan", &self.plan)
            .finish()
    }
}

impl UserSession {
    pub fn from_login(response: &LoginResponse, now_unix: u64) -> Self {
        Self {
            email: response.user.email.clone(),
            username: response.user.username.clone(),
            user_token: response.token.clone(),
            saved_at_unix: now_unix,
            expires_at_unix: jwt_exp(&response.token),
            refresh_token: response.refresh_token.clone(),
            plan: Some(response.user.plan.clone()),
        }
    }

    /// Honest expiry: only a decoded `exp` in the past counts as expired;
    /// an undecodable token is left for the cloud to reject, never
    /// silently treated as valid forever by projection code that checks.
    pub fn is_expired(&self, now_unix: u64) -> bool {
        self.expires_at_unix.is_some_and(|exp| exp <= now_unix)
    }
}

/// Decode the `exp` claim from a JWT payload without verifying the
/// signature (expiry projection only). `None` for malformed tokens.
pub fn jwt_exp(token: &str) -> Option<u64> {
    use base64::Engine;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    value.get("exp")?.as_u64()
}

pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn session_path(dir: &Path) -> PathBuf {
    dir.join("session.json")
}

/// Persist the session under the kernel data directory (created if
/// needed). Same trust level as `credentials.json` beside it.
pub fn save_session(dir: &Path, session: &UserSession) -> Result<(), CloudError> {
    std::fs::create_dir_all(dir).map_err(|e| CloudError::Config(e.to_string()))?;
    let body =
        serde_json::to_string_pretty(session).map_err(|e| CloudError::Parse(e.to_string()))?;
    std::fs::write(session_path(dir), body).map_err(|e| CloudError::Config(e.to_string()))
}

/// Load the session: `Ok(None)` when never logged in; a corrupt file is
/// an honest error, never a fabricated login.
pub fn load_session(dir: &Path) -> Result<Option<UserSession>, CloudError> {
    match std::fs::read_to_string(session_path(dir)) {
        Ok(body) => serde_json::from_str(&body)
            .map(Some)
            .map_err(|e| CloudError::Parse(format!("session file corrupt: {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(CloudError::Config(e.to_string())),
    }
}

/// Remove the persisted session (logout). Missing file is already
/// logged out, not an error.
pub fn clear_session(dir: &Path) -> Result<(), CloudError> {
    match std::fs::remove_file(session_path(dir)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(CloudError::Config(e.to_string())),
    }
}

/// Where the effective user token came from / why there is none. Frontends
/// project this honestly; only `EnvOverride`/`Persisted` carry a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionStatus {
    /// `RIDGE_USER_TOKEN` env override (dev/self-hosted).
    EnvOverride,
    /// Persisted session, not expired.
    Persisted(UserSession),
    /// Persisted session past its `exp`: re-login required.
    Expired(UserSession),
    /// Never logged in on this entry.
    Missing,
    /// Session file exists but cannot be parsed/read.
    Corrupt(String),
}

impl SessionStatus {
    /// The usable user token, if any. Expired sessions yield `None` so
    /// callers surface re-login instead of firing doomed requests.
    pub fn token<'a>(&'a self, env_token: Option<&'a str>) -> Option<&'a str> {
        match self {
            SessionStatus::EnvOverride => env_token,
            SessionStatus::Persisted(session) => Some(&session.user_token),
            _ => None,
        }
    }

    pub fn username(&self) -> Option<&str> {
        match self {
            SessionStatus::Persisted(s) | SessionStatus::Expired(s) => s.username.as_deref(),
            _ => None,
        }
    }

    /// One honest projection line (panel/CLI). Never includes the token.
    pub fn status_line(&self) -> String {
        match self {
            SessionStatus::EnvOverride => "已登录（RIDGE_USER_TOKEN 环境覆盖 · dev）".to_string(),
            SessionStatus::Persisted(s) => {
                let plan = s.plan.as_deref().map(|p| format!(" · {p}")).unwrap_or_default();
                match &s.username {
                    Some(name) => format!("已登录 · {}（{}）{plan}", s.email, name),
                    None => format!("已登录 · {}{plan}", s.email),
                }
            }
            SessionStatus::Expired(s) => {
                format!("登录已过期 · {} · 请重新登录", s.email)
            }
            SessionStatus::Missing => "未登录 · 登录后显示账号设备，不伪造在线".to_string(),
            SessionStatus::Corrupt(reason) => {
                format!("登录凭据异常（{reason}）· 请重新登录")
            }
        }
    }
}

/// Resolve the effective session for one entry: env override wins, then
/// the persisted session (expiry checked against `now_unix`).
pub fn resolve_session(dir: &Path, env_token: Option<&str>, now_unix: u64) -> SessionStatus {
    if env_token.is_some_and(|t| !t.trim().is_empty()) {
        return SessionStatus::EnvOverride;
    }
    match load_session(dir) {
        Ok(Some(session)) if session.is_expired(now_unix) => SessionStatus::Expired(session),
        Ok(Some(session)) => SessionStatus::Persisted(session),
        Ok(None) => SessionStatus::Missing,
        Err(err) => SessionStatus::Corrupt(err.to_string()),
    }
}

/// Convenience wrapper reading the env override from the process.
pub fn resolve_session_from_env(dir: &Path) -> (SessionStatus, Option<String>) {
    let env_token = std::env::var(USER_TOKEN_ENV).ok().filter(|t| !t.trim().is_empty());
    let status = resolve_session(dir, env_token.as_deref(), now_unix());
    (status, env_token)
}

/// Real login (§4.1) + persist into the entry's kernel data directory.
/// Blocking; run off the UI thread. The password is used for the request
/// body only and never stored or logged.
pub fn login_and_persist(
    config: &CloudConfig,
    email: &str,
    password: &str,
    dir: &Path,
    timeout: Duration,
) -> Result<UserSession, CloudError> {
    let response = login(config, email, password, timeout)?;
    let session = UserSession::from_login(&response, now_unix());
    save_session(dir, &session)?;
    Ok(session)
}

/// Resolve and, when the access token is expired (or within 60s),
/// renew it with the persisted refresh cookie and re-persist. This is
/// what gives a paired/logged-in machine durable access capability
/// instead of dying 15 minutes after login.
pub fn ensure_fresh_session(config: &CloudConfig, dir: &Path, timeout: Duration) -> SessionStatus {
    let (status, env_token) = resolve_session_from_env(dir);
    if env_token.is_some_and(|t| !t.trim().is_empty()) {
        return status;
    }
    let session = match &status {
        SessionStatus::Persisted(s) if !s.is_expired(now_unix() + 60) => return status,
        SessionStatus::Persisted(s) | SessionStatus::Expired(s) => s.clone(),
        _ => return status,
    };
    let Some(refresh) = session.refresh_token.clone() else {
        return status;
    };
    match refresh_session(config, &refresh, timeout) {
        Ok(response) => {
            let renewed = UserSession::from_login(&response, now_unix());
            if save_session(dir, &renewed).is_ok() {
                SessionStatus::Persisted(renewed)
            } else {
                SessionStatus::Persisted(renewed)
            }
        }
        Err(_) => status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::CloudUser;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ridge-session-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn fake_jwt(exp: u64) -> String {
        use base64::Engine;
        let enc = |raw: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw);
        format!(
            "{}.{}.{}",
            enc(br#"{"alg":"HS256"}"#),
            enc(format!(r#"{{"sub":"u1","scope":"user","exp":{exp}}}"#).as_bytes()),
            enc(b"sig")
        )
    }

    fn session(exp: u64) -> UserSession {
        UserSession {
            email: "jack@example.com".into(),
            username: Some("jack".into()),
            user_token: fake_jwt(exp),
            saved_at_unix: 100,
            expires_at_unix: Some(exp),
            refresh_token: Some("refresh-secret".into()),
            plan: Some("premium".into()),
        }
    }

    #[test]
    fn session_roundtrip_and_debug_redacted() {
        let dir = temp_dir("roundtrip");
        let saved = session(9_999_999_999);
        save_session(&dir, &saved).unwrap();
        assert_eq!(load_session(&dir).unwrap(), Some(saved.clone()));
        assert!(!format!("{saved:?}").contains(&saved.user_token));
        clear_session(&dir).unwrap();
        assert_eq!(load_session(&dir).unwrap(), None);
        clear_session(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn jwt_exp_decodes_and_rejects_garbage() {
        assert_eq!(jwt_exp(&fake_jwt(12345)), Some(12345));
        assert_eq!(jwt_exp("not-a-jwt"), None);
        assert_eq!(jwt_exp(""), None);
    }

    #[test]
    fn resolve_env_wins_then_persisted_then_expired() {
        let dir = temp_dir("resolve");
        assert_eq!(resolve_session(&dir, None, 1000), SessionStatus::Missing);
        save_session(&dir, &session(2000)).unwrap();
        assert!(matches!(resolve_session(&dir, None, 1000), SessionStatus::Persisted(_)));
        assert!(matches!(resolve_session(&dir, None, 2000), SessionStatus::Expired(_)));
        assert_eq!(resolve_session(&dir, Some("env-token"), 3000), SessionStatus::EnvOverride);
        // Expired yields no usable token; env override passes through.
        let expired = resolve_session(&dir, None, 3000);
        assert_eq!(expired.token(None), None);
        assert_eq!(SessionStatus::EnvOverride.token(Some("env-token")), Some("env-token"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[test]
    fn pre_fix_session_file_without_refresh_still_loads() {
        let dir = temp_dir("legacy");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(session_path(&dir),
            r#"{"email":"a@b.c","username":"jack","user_token":"t","saved_at_unix":1,"expires_at_unix":9999999999}"#).unwrap();
        let loaded = load_session(&dir).unwrap().unwrap();
        assert_eq!(loaded.refresh_token, None);
        assert_eq!(loaded.plan, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn corrupt_session_file_is_honest_error() {
        let dir = temp_dir("corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(session_path(&dir), "{broken").unwrap();
        assert!(matches!(resolve_session(&dir, None, 1000), SessionStatus::Corrupt(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn from_login_extracts_identity_and_exp() {
        let response = LoginResponse {
            token: fake_jwt(777),
            user: CloudUser {
                id: "u1".into(),
                email: "jack@example.com".into(),
                username: Some("jack".into()),
                plan: "free".into(),
                quota: 1,
                enabled_count: 0,
                devices: vec![],
            },
            refresh_token: Some("refresh-secret".into()),
        };
        let session = UserSession::from_login(&response, 100);
        assert_eq!(session.email, "jack@example.com");
        assert_eq!(session.expires_at_unix, Some(777));
        assert!(!session.is_expired(776));
        assert!(session.is_expired(777));
        assert!(session.status_line_for_test().contains("jack@example.com"));
    }

    impl UserSession {
        fn status_line_for_test(&self) -> String {
            SessionStatus::Persisted(self.clone()).status_line()
        }
    }
}
