//! Kernel PTY sessions (CHG-068, remote increment 5).
//!
//! The kernel owns the PTY lifecycle for remote controllers (product-ux
//! §3.8: UI never owns PTY/Remote). Each controller gets a fresh shell on a
//! real pseudoterminal (ConPTY on Windows via `portable-pty`); disconnect
//! does not kill the session — the child and its bridge threads are retained
//! in [`PtyRegistry`] and output keeps buffering (bounded, see
//! [`crate::bridge::PtyBridge`]). CHG-070: a later controller with the
//! same identity reattaches to the retained session — no duplicate shell,
//! and output buffered while disconnected replays on the new bridge.
//! Retained sessions are never silently reaped while their shell lives.
//!
//! Why not the desktop pane session: zgx `Terminal` exposes only
//! `input(String)` with no raw output bytes in events, and zgx-terminal
//! `Session::write` has no raw output tap (output is parsed into the grid).
//! A raw bidirectional byte stream therefore needs this kernel PTY until zgx
//! exposes a tap upstream.

use std::sync::{Arc, Mutex};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};

use crate::bridge::{DEFAULT_BRIDGE_CAPACITY, PtyBridge, TerminalBridge};

/// One retained PTY session. Dropping the registry entry is the only thing
/// that ends the shell; bridge disconnect never does.
pub struct PtySession {
    pub cid: String,
    /// Stable controller identity for reattach (CHG-070); `cid` alone is
    /// per-connection and changes on reconnect.
    pub identity: String,
    pub command: String,
    /// Template bridge handle: reattach clones its shared PTY state.
    bridge: Mutex<Option<PtyBridge>>,
    child: Mutex<Box<dyn portable_pty::Child + Send + Sync>>,
    // Kept so the pseudoconsole stays open for the session's lifetime.
    _master: Mutex<Box<dyn portable_pty::MasterPty + Send>>,
}

impl PtySession {
    pub fn is_alive(&self) -> bool {
        matches!(self.child.lock().unwrap().try_wait(), Ok(None))
    }
}

/// Retained sessions, shared between the bridge factory and status
/// projection. Disconnect ≠ kill: entries stay until explicitly removed.
#[derive(Default)]
pub struct PtyRegistry {
    sessions: Mutex<Vec<Arc<PtySession>>>,
}

impl PtyRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn session_count(&self) -> usize {
        self.sessions.lock().unwrap().len()
    }

    pub fn live_count(&self) -> usize {
        self.sessions.lock().unwrap().iter().filter(|s| s.is_alive()).count()
    }

    /// Spawn `command_line` (split on whitespace; first token is the
    /// program) on a new PTY and return its bridge. On spawn failure the
    /// caller gets the error and must surface it (kick with reason), never a
    /// fake terminal.
    /// Identity of a retained live session, if one exists (CHG-070).
    pub fn has_identity(&self, identity: &str) -> bool {
        self.sessions.lock().unwrap().iter().any(|s| s.identity == identity && s.is_alive())
    }

    /// Spawn or reattach (CHG-070): a live retained session for `identity`
    /// is reused (second return value `true`) and its buffered output
    /// replays through the returned bridge; otherwise a fresh shell is
    /// spawned. Different identities never share a session.
    pub fn spawn_or_reattach(
        &self,
        identity: &str,
        cid: &str,
        command_line: &str,
    ) -> Result<(Box<dyn TerminalBridge>, bool), String> {
        {
            let sessions = self.sessions.lock().unwrap();
            if let Some(session) = sessions.iter().find(|s| s.identity == identity && s.is_alive())
            {
                let guard = session.bridge.lock().unwrap();
                if let Some(template) = guard.as_ref() {
                    return Ok((Box::new(template.reattach_handle()), true));
                }
            }
        }
        let bridge = self.spawn_bridge_as(identity, cid, command_line)?;
        Ok((bridge, false))
    }

    pub fn spawn_bridge(
        &self,
        cid: &str,
        command_line: &str,
    ) -> Result<Box<dyn TerminalBridge>, String> {
        self.spawn_bridge_as(cid, cid, command_line)
    }

    fn spawn_bridge_as(
        &self,
        identity: &str,
        cid: &str,
        command_line: &str,
    ) -> Result<Box<dyn TerminalBridge>, String> {
        let mut parts = command_line.split_whitespace();
        let program = parts.next().ok_or("empty PTY command")?;
        let pair = native_pty_system()
            .openpty(PtySize { rows: 32, cols: 120, pixel_width: 0, pixel_height: 0 })
            .map_err(|e| format!("openpty: {e}"))?;
        let mut cmd = CommandBuilder::new(program);
        cmd.args(parts);
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            cmd.cwd(home);
        }
        let child = pair.slave.spawn_command(cmd).map_err(|e| format!("spawn {program}: {e}"))?;
        drop(pair.slave);
        let reader = pair.master.try_clone_reader().map_err(|e| format!("pty reader: {e}"))?;
        let writer = pair.master.take_writer().map_err(|e| format!("pty writer: {e}"))?;
        let bridge = PtyBridge::new(reader, writer, DEFAULT_BRIDGE_CAPACITY);
        let session = Arc::new(PtySession {
            cid: cid.to_string(),
            identity: identity.to_string(),
            command: command_line.to_string(),
            child: Mutex::new(child),
            _master: Mutex::new(pair.master),
            bridge: Mutex::new(Some(bridge.reattach_handle())),
        });
        self.sessions.lock().unwrap().push(session);
        Ok(Box::new(bridge))
    }
}

/// Default remote shell command line: PowerShell 7 when present on PATH,
/// else Windows PowerShell, both with local scripts runnable (mirrors the
/// desktop pane policy, CHG-060); `$SHELL` elsewhere.
pub fn default_shell_command() -> String {
    if cfg!(windows) {
        let pwsh = std::env::var_os("PATH").is_some_and(|path| {
            std::env::split_paths(&path).any(|dir| dir.join("pwsh.exe").is_file())
        });
        if pwsh {
            "pwsh.exe -NoLogo -ExecutionPolicy RemoteSigned".to_string()
        } else {
            "powershell.exe -NoLogo -ExecutionPolicy RemoteSigned".to_string()
        }
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_shell_is_never_empty() {
        assert!(!default_shell_command().trim().is_empty());
    }

    #[test]
    fn spawn_failure_is_an_honest_error() {
        let registry = PtyRegistry::new();
        let result = registry.spawn_bridge("c1", "ridge-no-such-program-068 --x");
        assert!(result.is_err(), "missing program must not fake a terminal");
        assert_eq!(registry.session_count(), 0);
    }

    #[test]
    fn real_pty_echo_roundtrip_and_disconnect_keeps_shell() {
        let registry = PtyRegistry::new();
        // A short-lived echo program on a real PTY (not a shell prompt, so
        // the test is deterministic): print a marker and stay alive briefly
        // via ping on Windows / sleep elsewhere is overkill — use the shell
        // itself with an echo command and check output arrives.
        let command = if cfg!(windows) {
            "cmd.exe /c echo ridge-pty-068"
        } else {
            "/bin/sh -c echo-ridge-pty-068"
        };
        let mut bridge = match registry.spawn_bridge("c-test", command) {
            Ok(bridge) => bridge,
            Err(e) => panic!("real PTY spawn failed: {e}"),
        };
        assert_eq!(registry.session_count(), 1);
        let mut seen = Vec::new();
        for _ in 0..200 {
            for chunk in bridge.drain_outbound() {
                seen.extend_from_slice(&chunk);
            }
            if String::from_utf8_lossy(&seen).contains("ridge-pty-068") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(
            String::from_utf8_lossy(&seen).contains("ridge-pty-068"),
            "PTY output missing marker, got: {:?}",
            String::from_utf8_lossy(&seen)
        );
        bridge.on_disconnect("peer-leave");
        assert!(bridge.is_disconnected());
        // Session retained after disconnect (disconnect ≠ kill).
        assert_eq!(registry.session_count(), 1);
    }

    #[test]
    fn reattach_reuses_session_and_replays_buffered_output() {
        let registry = PtyRegistry::new();
        // Long-lived: echo the marker, then stay alive so the retained
        // session is still reattachable after the disconnect.
        let command = if cfg!(windows) {
            "cmd.exe /c echo ridge-reattach-070 & ping -n 30 127.0.0.1"
        } else {
            "/bin/sh -c echo-ridge-reattach-070;sleep-30"
        };
        let (mut first, reattached) =
            registry.spawn_or_reattach("alice-laptop", "c1", command).unwrap();
        assert!(!reattached);
        // Disconnect without draining: output keeps buffering in the
        // retained session (disconnect != kill).
        first.on_disconnect("peer-leave");
        assert!(registry.has_identity("alice-laptop"));
        assert!(!registry.has_identity("bob-phone"));
        std::thread::sleep(std::time::Duration::from_millis(800));
        let (mut second, reattached) =
            registry.spawn_or_reattach("alice-laptop", "c2", command).unwrap();
        assert!(reattached, "same identity must reattach, not respawn");
        assert_eq!(registry.session_count(), 1);
        let mut seen = Vec::new();
        for _ in 0..200 {
            for chunk in second.drain_outbound() {
                seen.extend_from_slice(&chunk);
            }
            if String::from_utf8_lossy(&seen).contains("ridge-reattach-070") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(
            String::from_utf8_lossy(&seen).contains("ridge-reattach-070"),
            "buffered output must replay on reattach, got: {:?}",
            String::from_utf8_lossy(&seen)
        );
    }
}
