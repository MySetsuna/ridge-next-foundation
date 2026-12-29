//! Workspace-share client (CHG-070, remote increment 7).
//!
//! Contract: ridge-cloud `docs/ridge-cloud-protocol.md` §4.5. The owner
//! invites a grantee (username or email) to one workspace on one device;
//! v1 is `operator`-only. The grantee accepts, then exchanges the grant for
//! a 15-minute `workspaceshare` JWT (§3) to join the owner's signaling
//! room; the host independently revalidates via `verify-access` with its
//! device token before authorizing any workspace RPC. Tokens are
//! credentials: Debug-redacted, never logged or projected into the panel.

use std::time::Duration;

use serde::Deserialize;

use crate::cloud::{CloudConfig, CloudError, parse_envelope, validate_device_name};

/// One workspace-share grant as the cloud returns it (§4.5). List rows use
/// the camelCase view; create/accept/decline/revoke return the row shape
/// (snake_case) — both deserialize here via aliases.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WorkspaceShare {
    pub id: String,
    #[serde(default, alias = "ownerUserId")]
    pub owner_user_id: Option<String>,
    #[serde(default, alias = "ownerUsername")]
    pub owner_username: Option<String>,
    #[serde(default, alias = "deviceId")]
    pub device_id: Option<String>,
    #[serde(default, alias = "deviceName")]
    pub device_name: Option<String>,
    #[serde(alias = "workspaceId")]
    pub workspace_id: String,
    #[serde(default, alias = "granteeUserId")]
    pub grantee_user_id: Option<String>,
    #[serde(default, alias = "granteeUsername")]
    pub grantee_username: Option<String>,
    #[serde(default, alias = "granteeEmail")]
    pub grantee_email: Option<String>,
    pub role: String,
    pub status: String,
    #[serde(default, alias = "expiresAt")]
    pub expires_at: Option<String>,
    #[serde(default, alias = "createdAt")]
    pub created_at: Option<String>,
}

impl WorkspaceShare {
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }
    pub fn is_pending(&self) -> bool {
        self.status == "pending"
    }
    /// Panel projection row (pure). Never carries any token.
    pub fn line(&self) -> String {
        let device = self.device_name.as_deref().unwrap_or("?");
        let peer = self
            .grantee_username
            .as_deref()
            .or(self.grantee_email.as_deref())
            .or(self.owner_username.as_deref())
            .unwrap_or("?");
        format!(
            "{device} · 工作区 {} · {peer} · {} · {}",
            short_id(&self.workspace_id),
            self.role,
            self.status
        )
    }
}

fn short_id(id: &str) -> String {
    if id.chars().count() > 8 {
        format!("{}…", id.chars().take(8).collect::<String>())
    } else {
        id.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ShareList {
    pub shares: Vec<WorkspaceShare>,
}

/// The 15-minute workspace-share JWT (§3/§4.5 access-token). Credential:
/// Debug-redacted, held only for the WS handshake, never persisted.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareAccessToken {
    pub token: String,
    pub grant_id: String,
    pub owner_user_id: String,
    pub device_name: String,
    pub workspace_id: String,
    pub role: String,
    pub delegable: bool,
    pub expires_in: u64,
}

impl std::fmt::Debug for ShareAccessToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShareAccessToken")
            .field("token", &"<redacted>")
            .field("grant_id", &self.grant_id)
            .field("device_name", &self.device_name)
            .field("workspace_id", &self.workspace_id)
            .field("role", &self.role)
            .field("delegable", &self.delegable)
            .field("expires_in", &self.expires_in)
            .finish()
    }
}

/// Host-side verified scope from `verify-access` (§4.5): the boundary the
/// host must enforce per RPC. `delegable` is always false in v1.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceScope {
    pub grant_id: String,
    pub grantee_user_id: String,
    pub owner_user_id: String,
    pub device_name: String,
    pub workspace_id: String,
    pub role: String,
    pub delegable: bool,
}

/// Validate a workspace id as a UUID (the cloud parses it as one, §4.5).
/// Desktop workspace names are not UUIDs; the panel asks for the UUID
/// explicitly instead of inventing an identity mapping.
pub fn validate_workspace_id(raw: &str) -> Result<String, CloudError> {
    let id = raw.trim();
    let parts: Vec<&str> = id.split('-').collect();
    let lens = [8usize, 4, 4, 4, 12];
    let ok = parts.len() == 5
        && parts
            .iter()
            .zip(lens)
            .all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()));
    if ok {
        Ok(id.to_ascii_lowercase())
    } else {
        Err(CloudError::Config(format!("workspaceId 不是 UUID：{raw}（分享需要工作区 UUID）")))
    }
}

fn validate_grant_id(raw: &str) -> Result<String, CloudError> {
    validate_workspace_id(raw).map_err(|_| CloudError::Config(format!("grantId 不是 UUID：{raw}")))
}

/// Pure request construction (unit-tested without network): `(url, body)`.
/// v1 is operator-only; any other role is rejected client-side too, so the
/// panel can never offer a viewer share the cloud would refuse.
pub fn create_share_request(
    config: &CloudConfig,
    device_name: &str,
    workspace_id: &str,
    grantee: &str,
) -> Result<(String, String), CloudError> {
    validate_device_name(device_name)?;
    let workspace_id = validate_workspace_id(workspace_id)?;
    let grantee = grantee.trim();
    if grantee.is_empty() {
        return Err(CloudError::Config("受邀账号不能为空".to_string()));
    }
    Ok((
        config.api_url("/workspace-shares"),
        serde_json::json!({
            "deviceName": device_name,
            "workspaceId": workspace_id,
            "grantee": grantee,
            "role": "operator",
        })
        .to_string(),
    ))
}

pub fn list_owner_url(config: &CloudConfig) -> String {
    config.api_url("/workspace-shares")
}

pub fn list_grantee_url(config: &CloudConfig) -> String {
    config.api_url("/workspace-shares/shared-with-me")
}

pub fn grant_action_url(
    config: &CloudConfig,
    grant_id: &str,
    action: &str,
) -> Result<String, CloudError> {
    let id = validate_grant_id(grant_id)?;
    Ok(config.api_url(&format!("/workspace-shares/{id}/{action}")))
}

pub fn revoke_url(config: &CloudConfig, grant_id: &str) -> Result<String, CloudError> {
    let id = validate_grant_id(grant_id)?;
    Ok(config.api_url(&format!("/workspace-shares/{id}")))
}

pub fn parse_share(body: &str) -> Result<WorkspaceShare, CloudError> {
    parse_envelope(body)
}

pub fn parse_share_list(body: &str) -> Result<ShareList, CloudError> {
    parse_envelope(body)
}

pub fn parse_access_token(body: &str) -> Result<ShareAccessToken, CloudError> {
    let token: ShareAccessToken = parse_envelope(body)?;
    if token.role != "operator" || token.delegable {
        return Err(CloudError::Parse(
            "share token role/delegable 不符合 v1 operator 边界".to_string(),
        ));
    }
    Ok(token)
}

fn http(
    method: &str,
    url: &str,
    body: Option<&str>,
    bearer: &str,
    timeout: Duration,
) -> Result<String, CloudError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = match method {
        "GET" => agent.get(url).header("Authorization", &format!("Bearer {bearer}")).call(),
        "DELETE" => agent.delete(url).header("Authorization", &format!("Bearer {bearer}")).call(),
        _ => agent
            .post(url)
            .header("Content-Type", "application/json")
            .header("Authorization", &format!("Bearer {bearer}"))
            .send(body.unwrap_or("{}")),
    }
    .map_err(|e| CloudError::Transport(e.to_string()))?;
    let status = response.status().as_u16();
    let text =
        response.body_mut().read_to_string().map_err(|e| CloudError::Transport(e.to_string()))?;
    if (200..300).contains(&status) {
        Ok(text)
    } else {
        match parse_envelope::<serde_json::Value>(&text) {
            Err(api @ CloudError::Api { .. }) => Err(api),
            _ => Err(CloudError::Http(status)),
        }
    }
}

/// Create a pending share invite (§4.5, owner user JWT). Blocking.
pub fn create_share(
    config: &CloudConfig,
    user_token: &str,
    device_name: &str,
    workspace_id: &str,
    grantee: &str,
    timeout: Duration,
) -> Result<WorkspaceShare, CloudError> {
    let (url, body) = create_share_request(config, device_name, workspace_id, grantee)?;
    parse_share(&http("POST", &url, Some(&body), user_token, timeout)?)
}

/// Shares this account sent (§4.5). Blocking.
pub fn list_owner_shares(
    config: &CloudConfig,
    user_token: &str,
    timeout: Duration,
) -> Result<ShareList, CloudError> {
    parse_share_list(&http("GET", &list_owner_url(config), None, user_token, timeout)?)
}

/// Shares sent to this account (§4.5 shared-with-me). Blocking.
pub fn list_grantee_shares(
    config: &CloudConfig,
    user_token: &str,
    timeout: Duration,
) -> Result<ShareList, CloudError> {
    parse_share_list(&http("GET", &list_grantee_url(config), None, user_token, timeout)?)
}

/// Revoke a pending/active share (§4.5); the cloud kicks online share
/// controllers immediately. Blocking.
pub fn revoke_share(
    config: &CloudConfig,
    user_token: &str,
    grant_id: &str,
    timeout: Duration,
) -> Result<WorkspaceShare, CloudError> {
    parse_share(&http("DELETE", &revoke_url(config, grant_id)?, None, user_token, timeout)?)
}

/// Accept or decline an invite as the grantee (§4.5). Blocking.
pub fn respond_share(
    config: &CloudConfig,
    user_token: &str,
    grant_id: &str,
    accept: bool,
    timeout: Duration,
) -> Result<WorkspaceShare, CloudError> {
    let action = if accept { "accept" } else { "decline" };
    parse_share(&http(
        "POST",
        &grant_action_url(config, grant_id, action)?,
        Some("{}"),
        user_token,
        timeout,
    )?)
}

/// Exchange an active grant for the 15-minute workspace-share JWT (§4.5).
/// The token is for the WS handshake only; never persist it. Blocking.
pub fn fetch_access_token(
    config: &CloudConfig,
    user_token: &str,
    grant_id: &str,
    timeout: Duration,
) -> Result<ShareAccessToken, CloudError> {
    parse_access_token(&http(
        "POST",
        &grant_action_url(config, grant_id, "access-token")?,
        Some("{}"),
        user_token,
        timeout,
    )?)
}

/// Host-side independent revalidation (§4.5 verify-access): device token
/// in, verified workspace scope out. A relay admission never substitutes
/// for this check. Blocking.
pub fn verify_access(
    config: &CloudConfig,
    device_token: &str,
    share_token: &str,
    timeout: Duration,
) -> Result<WorkspaceScope, CloudError> {
    let body = serde_json::json!({ "token": share_token }).to_string();
    parse_envelope(&http(
        "POST",
        &config.api_url("/workspace-shares/verify-access"),
        Some(&body),
        device_token,
        timeout,
    )?)
}

/// Panel projection for the share groups (pure). `None` = not logged in:
/// the honest empty state, never a fabricated share.
pub fn share_lines(list: Option<&ShareList>, sent: bool) -> String {
    match list {
        None => {
            if sent {
                "未登录 · 登录后可把工作区分享给其他账号（operator）".to_string()
            } else {
                "未登录 · 登录后显示分享给我的工作区".to_string()
            }
        }
        Some(list) if list.shares.is_empty() => {
            if sent {
                "暂无已发出的分享".to_string()
            } else {
                "暂无分享给我的 pane / 工作区（跨用户 share）".to_string()
            }
        }
        Some(list) => list.shares.iter().map(|s| s.line()).collect::<Vec<_>>().join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WS: &str = "123e4567-e89b-12d3-a456-426614174000";

    #[test]
    fn create_request_aligns_with_contract() {
        let config = CloudConfig::production();
        let (url, body) =
            create_share_request(&config, "my-laptop", WS, " bob@example.com ").unwrap();
        assert_eq!(url, "https://9527127.xyz/api/v1/workspace-shares");
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["deviceName"], "my-laptop");
        assert_eq!(value["workspaceId"], WS);
        assert_eq!(value["grantee"], "bob@example.com");
        assert_eq!(value["role"], "operator");
        // Non-UUID workspace / empty grantee / bad device are honest errors.
        assert!(create_share_request(&config, "my-laptop", "ridge-next", "bob").is_err());
        assert!(create_share_request(&config, "my-laptop", WS, "  ").is_err());
        assert!(create_share_request(&config, "Bad_Name", WS, "bob").is_err());
    }

    #[test]
    fn parses_list_view_and_row_shapes() {
        let list = parse_share_list(
            r#"{"ok":true,"data":{"shares":[{"id":"123e4567-e89b-12d3-a456-426614174001","ownerUserId":"u1","ownerUsername":"alice","deviceId":"d1","deviceName":"my-laptop","workspaceId":"123e4567-e89b-12d3-a456-426614174000","granteeUserId":"u2","granteeUsername":"bob","granteeEmail":"bob@example.com","role":"operator","status":"active","expiresAt":null,"createdAt":"2026-12-29T00:00:00Z"}]}}"#,
        )
        .unwrap();
        assert_eq!(list.shares.len(), 1);
        assert!(list.shares[0].is_active());
        assert!(list.shares[0].line().contains("my-laptop"));
        assert!(list.shares[0].line().contains("bob"));
        // Create/accept row shape (snake_case, no view fields).
        let row = parse_share(
            r#"{"ok":true,"data":{"id":"123e4567-e89b-12d3-a456-426614174001","owner_user_id":"u1","device_id":"d1","workspace_id":"123e4567-e89b-12d3-a456-426614174000","grantee_user_id":"u2","role":"operator","status":"pending","expires_at":null,"created_at":"2026-12-29T00:00:00Z","accepted_at":null,"revoked_at":null}}"#,
        )
        .unwrap();
        assert!(row.is_pending());
        assert!(
            parse_share_list(r#"{"ok":false,"error":{"code":"UNAUTHORIZED","message":"x"}}"#)
                .is_err()
        );
    }

    #[test]
    fn access_token_is_redacted_and_operator_bounded() {
        let token = parse_access_token(
            r#"{"ok":true,"data":{"token":"secret-jwt","grantId":"g1","ownerUserId":"u1","deviceName":"my-laptop","workspaceId":"123e4567-e89b-12d3-a456-426614174000","role":"operator","delegable":false,"expiresIn":900}}"#,
        )
        .unwrap();
        assert_eq!(token.expires_in, 900);
        assert!(!format!("{token:?}").contains("secret-jwt"));
        // A delegable or non-operator token violates the v1 boundary.
        assert!(parse_access_token(
            r#"{"ok":true,"data":{"token":"t","grantId":"g1","ownerUserId":"u1","deviceName":"d","workspaceId":"w","role":"operator","delegable":true,"expiresIn":900}}"#
        )
        .is_err());
    }

    #[test]
    fn grant_urls_and_honest_projection() {
        let config = CloudConfig::production();
        assert_eq!(
            grant_action_url(&config, WS, "accept").unwrap(),
            format!("https://9527127.xyz/api/v1/workspace-shares/{WS}/accept")
        );
        assert!(revoke_url(&config, "not-a-uuid").is_err());
        assert!(share_lines(None, true).contains("未登录"));
        assert!(share_lines(None, false).contains("未登录"));
        assert!(share_lines(Some(&ShareList { shares: vec![] }), false).contains("暂无"));
    }
}
