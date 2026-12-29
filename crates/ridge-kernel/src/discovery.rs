//! Runtime discovery (CHG-069, desktop-cli-kernel-architecture pattern A):
//! whichever entry (desktop / CLI) starts first hosts a tiny localhost
//! status service and publishes a discovery file (version / entry / pid /
//! port / token) in its kernel data directory; the other entry probes the
//! file and reuses the live status instead of starting a second host.
//! Sharing happens at runtime over the local port, never by sharing
//! credential files across the isolated data directories.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::cloud::{CloudError, KernelEntry};
use crate::session::now_unix;

/// Kernel version both entries must agree on (same workspace, same
/// version — pattern A version alignment). A discovery record from a
/// different version is reported, never silently reused.
pub const KERNEL_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Published discovery record (`discovery.json` in the hosting entry's
/// kernel data directory). `token` authenticates the local status port;
/// Debug is redacted.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryRecord {
    pub version: String,
    /// `"desktop"` or `"cli"`.
    pub entry: String,
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub started_at_unix: u64,
}

impl std::fmt::Debug for DiscoveryRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiscoveryRecord")
            .field("version", &self.version)
            .field("entry", &self.entry)
            .field("pid", &self.pid)
            .field("port", &self.port)
            .field("token", &"<redacted>")
            .field("started_at_unix", &self.started_at_unix)
            .finish()
    }
}

pub fn entry_name(entry: KernelEntry) -> &'static str {
    match entry {
        KernelEntry::Desktop => "desktop",
        KernelEntry::Cli => "cli",
    }
}

pub fn discovery_path(dir: &Path) -> PathBuf {
    dir.join("discovery.json")
}

pub fn write_record(dir: &Path, record: &DiscoveryRecord) -> Result<(), CloudError> {
    std::fs::create_dir_all(dir).map_err(|e| CloudError::Config(e.to_string()))?;
    let body =
        serde_json::to_string_pretty(record).map_err(|e| CloudError::Parse(e.to_string()))?;
    std::fs::write(discovery_path(dir), body).map_err(|e| CloudError::Config(e.to_string()))
}

/// `Ok(None)` when no host ever published here; corrupt is honest error.
pub fn read_record(dir: &Path) -> Result<Option<DiscoveryRecord>, CloudError> {
    match std::fs::read_to_string(discovery_path(dir)) {
        Ok(body) => serde_json::from_str(&body)
            .map(Some)
            .map_err(|e| CloudError::Parse(format!("discovery file corrupt: {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(CloudError::Config(e.to_string())),
    }
}

pub fn remove_record(dir: &Path) {
    let _ = std::fs::remove_file(discovery_path(dir));
}

/// Status snapshot the hosting entry serves to probing peers. Booleans
/// only — no tokens, no account secrets cross the local port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusSnapshot {
    pub version: String,
    pub entry: String,
    pub pid: u32,
    pub uptime_secs: u64,
    pub paired: bool,
    pub logged_in: bool,
}

impl StatusSnapshot {
    pub fn status_line(&self) -> String {
        format!(
            "{} 内核运行中（pid {} · v{} · 已运行 {}s · {} · {}）",
            self.entry,
            self.pid,
            self.version,
            self.uptime_secs,
            if self.paired { "已配对" } else { "未配对" },
            if self.logged_in { "已登录" } else { "未登录" },
        )
    }
}

/// Probe outcome for one entry's discovery file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeResult {
    /// Host answered the status port with a matching version.
    Live(StatusSnapshot),
    /// Record exists but nothing answers (host exited / crashed).
    Stale(DiscoveryRecord),
    /// No record: that entry never hosted here.
    Absent,
    /// Record exists but cannot be parsed/read.
    Corrupt(String),
    /// Host is live but on a different kernel version: reported, not
    /// reused (pattern A version alignment).
    VersionMismatch { record_version: String, expected: String },
}

impl ProbeResult {
    pub fn status_line(&self, entry: KernelEntry) -> String {
        match self {
            ProbeResult::Live(snapshot) => snapshot.status_line(),
            ProbeResult::Stale(record) => format!(
                "{} 内核未运行（发现文件残留 pid {} · v{}）",
                entry_name(entry),
                record.pid,
                record.version
            ),
            ProbeResult::Absent => format!("{} 内核未运行（无发现文件）", entry_name(entry)),
            ProbeResult::Corrupt(reason) => {
                format!("{} 发现文件异常（{reason}）", entry_name(entry))
            }
            ProbeResult::VersionMismatch { record_version, expected } => format!(
                "{} 内核版本不一致（运行中 v{record_version} · 本入口 v{expected}）· 不复用，请对齐版本",
                entry_name(entry)
            ),
        }
    }
}

fn random_token() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        // Fallback entropy: pid + time. Localhost-only, short-lived.
        let seed = (std::process::id() as u64) ^ now_unix().rotate_left(17);
        bytes[..8].copy_from_slice(&seed.to_le_bytes());
        bytes[8..].copy_from_slice(&seed.rotate_left(29).to_le_bytes());
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Handle to a hosted discovery service. Dropping it removes the
/// discovery file; the accept thread exits with the process.
pub struct DiscoveryHost {
    dir: PathBuf,
    pub record: DiscoveryRecord,
}

impl Drop for DiscoveryHost {
    fn drop(&mut self) {
        remove_record(&self.dir);
    }
}

/// Start hosting: bind an ephemeral localhost port, publish the record,
/// serve `STATUS <token>` lines with the live snapshot from `provider`.
pub fn start_host(
    dir: &Path,
    entry: KernelEntry,
    provider: impl Fn() -> (bool, bool) + Send + Sync + 'static,
) -> Result<DiscoveryHost, CloudError> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| CloudError::Config(format!("discovery bind: {e}")))?;
    let port = listener.local_addr().map_err(|e| CloudError::Config(e.to_string()))?.port();
    let record = DiscoveryRecord {
        version: KERNEL_VERSION.to_string(),
        entry: entry_name(entry).to_string(),
        pid: std::process::id(),
        port,
        token: random_token(),
        started_at_unix: now_unix(),
    };
    write_record(dir, &record)?;
    let token = record.token.clone();
    let entry_label = record.entry.clone();
    let started = record.started_at_unix;
    let provider = Arc::new(provider);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let token = token.clone();
            let entry_label = entry_label.clone();
            let provider = provider.clone();
            std::thread::spawn(move || {
                let _ = serve_one(stream, &token, &entry_label, started, &*provider);
            });
        }
    });
    Ok(DiscoveryHost { dir: dir.to_path_buf(), record })
}

fn serve_one(
    stream: TcpStream,
    token: &str,
    entry_label: &str,
    started_at_unix: u64,
    provider: &(dyn Fn() -> (bool, bool) + Send + Sync),
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut writer = stream;
    if line.trim() == format!("STATUS {token}") {
        let (paired, logged_in) = provider();
        let snapshot = StatusSnapshot {
            version: KERNEL_VERSION.to_string(),
            entry: entry_label.to_string(),
            pid: std::process::id(),
            uptime_secs: now_unix().saturating_sub(started_at_unix),
            paired,
            logged_in,
        };
        let body = serde_json::to_string(&snapshot).unwrap_or_else(|_| "{}".into());
        writeln!(writer, "OK {body}")
    } else {
        writeln!(writer, "ERR unauthorized")
    }
}

/// Probe one entry's discovery file and, if present, its status port.
pub fn probe(dir: &Path) -> ProbeResult {
    let record = match read_record(dir) {
        Ok(Some(record)) => record,
        Ok(None) => return ProbeResult::Absent,
        Err(err) => return ProbeResult::Corrupt(err.to_string()),
    };
    if record.version != KERNEL_VERSION {
        return ProbeResult::VersionMismatch {
            record_version: record.version.clone(),
            expected: KERNEL_VERSION.to_string(),
        };
    }
    match query_status(&record) {
        Some(snapshot) => ProbeResult::Live(snapshot),
        None => ProbeResult::Stale(record),
    }
}

fn query_status(record: &DiscoveryRecord) -> Option<StatusSnapshot> {
    let stream = TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], record.port)),
        Duration::from_millis(800),
    )
    .ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut writer = stream.try_clone().ok()?;
    writeln!(writer, "STATUS {}", record.token).ok()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let body = line.trim().strip_prefix("OK ")?;
    serde_json::from_str(body).ok()
}

/// Claim-or-probe (pattern A): if a same-version host is already live in
/// `dir`, reuse it (`Ok(None)` + the live snapshot); otherwise start
/// hosting here. A stale record is replaced; a version mismatch is an
/// honest error, never a silent takeover.
pub fn claim_or_probe(
    dir: &Path,
    entry: KernelEntry,
    provider: impl Fn() -> (bool, bool) + Send + Sync + 'static,
) -> Result<(Option<DiscoveryHost>, ProbeResult), CloudError> {
    match probe(dir) {
        live @ ProbeResult::Live(_) => Ok((None, live)),
        ProbeResult::VersionMismatch { record_version, expected } => {
            Err(CloudError::Config(format!(
                "discovery version mismatch: running v{record_version}, this entry v{expected}"
            )))
        }
        _ => {
            let host = start_host(dir, entry, provider)?;
            let snapshot = StatusSnapshot {
                version: KERNEL_VERSION.to_string(),
                entry: entry_name(entry).to_string(),
                pid: std::process::id(),
                uptime_secs: 0,
                paired: false,
                logged_in: false,
            };
            Ok((Some(host), ProbeResult::Live(snapshot)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ridge-discovery-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn record_roundtrip_and_debug_redacted() {
        let dir = temp_dir("roundtrip");
        let record = DiscoveryRecord {
            version: KERNEL_VERSION.into(),
            entry: "desktop".into(),
            pid: 42,
            port: 12345,
            token: "secret-token".into(),
            started_at_unix: 100,
        };
        write_record(&dir, &record).unwrap();
        assert_eq!(read_record(&dir).unwrap(), Some(record.clone()));
        assert!(!format!("{record:?}").contains("secret-token"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_absent_corrupt_stale_and_version_mismatch() {
        let dir = temp_dir("probe-states");
        assert_eq!(probe(&dir), ProbeResult::Absent);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(discovery_path(&dir), "{broken").unwrap();
        assert!(matches!(probe(&dir), ProbeResult::Corrupt(_)));
        // Stale: valid record, port nobody listens on.
        let stale = DiscoveryRecord {
            version: KERNEL_VERSION.into(),
            entry: "cli".into(),
            pid: 42,
            port: 1,
            token: "t".into(),
            started_at_unix: 100,
        };
        write_record(&dir, &stale).unwrap();
        assert_eq!(probe(&dir), ProbeResult::Stale(stale.clone()));
        // Version mismatch wins over liveness.
        let old = DiscoveryRecord { version: "0.0.0-old".into(), ..stale };
        write_record(&dir, &old).unwrap();
        assert!(matches!(probe(&dir), ProbeResult::VersionMismatch { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_serves_status_with_token_auth_and_claim_reuses() {
        let dir = temp_dir("host");
        let (host, first) = claim_or_probe(&dir, KernelEntry::Desktop, || (true, false)).unwrap();
        let host = host.expect("first claim hosts");
        assert!(matches!(first, ProbeResult::Live(_)));
        // Probe sees the live snapshot with provider booleans.
        match probe(&dir) {
            ProbeResult::Live(snapshot) => {
                assert_eq!(snapshot.entry, "desktop");
                assert!(snapshot.paired);
                assert!(!snapshot.logged_in);
            }
            other => panic!("expected Live, got {other:?}"),
        }
        // Wrong token is rejected by the status port.
        let mut forged = host.record.clone();
        forged.token = "forged".into();
        assert_eq!(query_status(&forged), None);
        // Second claim reuses instead of hosting a rival.
        let (second_host, second) =
            claim_or_probe(&dir, KernelEntry::Desktop, || (false, false)).unwrap();
        assert!(second_host.is_none());
        assert!(matches!(second, ProbeResult::Live(_)));
        // Dropping the host removes the discovery file.
        drop(host);
        assert_eq!(probe(&dir), ProbeResult::Absent);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
