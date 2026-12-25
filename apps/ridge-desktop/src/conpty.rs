//! Windows 10 ConPTY provisioning (CHG-047).
//!
//! Windows 10's inbox ConPTY strips the DECSET mouse-reporting sequences a
//! program sends, so terminal mouse reporting fails; Windows Terminal's
//! `conpty.dll` + `OpenConsole.exe` (loaded by zgx from the executable's
//! directory or `PATH`) fix it. Windows 11 needs nothing.
//!
//! Dev builds call [`ensure_pair_in_dev`] at startup: on Windows 10 without
//! the pair beside the binary it runs `scripts/windows-conpty-provision.ps1`
//! once (the script caches under `%LOCALAPPDATA%\RidgeNext\conpty`, so later
//! starts - and any other checkout - download nothing). The same script is
//! the hook a future installer calls with `-TargetDir <install dir>`.

/// Windows build number parsed from `cmd /c ver` output; the text is
/// localized, but the version between the brackets keeps the numeric shape
/// (`Microsoft Windows [Version 10.0.19045.4651]` or `… [版本
/// 10.0.19045.6466]`). 0 when unreadable.
pub fn parse_build(ver_output: &str) -> u32 {
    let Some(open) = ver_output.find('[') else { return 0 };
    let rest = &ver_output[open + 1..];
    let Some(close) = rest.find(']') else { return 0 };
    let inner = &rest[..close];
    let Some(version) = inner.split_whitespace().last() else { return 0 };
    version.split('.').nth(2).and_then(|part| part.trim().parse().ok()).unwrap_or(0)
}

/// The host's Windows build number (0 when it cannot be read).
pub fn windows_build() -> u32 {
    let Ok(output) = std::process::Command::new("cmd").args(["/c", "ver"]).output() else {
        return 0;
    };
    parse_build(&String::from_utf8_lossy(&output.stdout))
}

/// Whether the host needs Windows Terminal's ConPTY pair (Windows 10).
pub fn needs_conpty_pair() -> bool {
    let build = windows_build();
    build != 0 && build < 22000
}

fn pair_present(dir: &std::path::Path) -> bool {
    dir.join("conpty.dll").is_file() && dir.join("OpenConsole.exe").is_file()
}

/// Dev-mode startup hook: on Windows 10, make sure the ConPTY pair sits
/// beside this executable, downloading it once into the cache if missing.
/// Never fails the app: the inbox ConPTY remains the fallback.
pub fn ensure_pair_in_dev() {
    if !cfg!(windows) || !cfg!(debug_assertions) {
        return;
    }
    if !needs_conpty_pair() {
        return;
    }
    let Some(dir) =
        std::env::current_exe().ok().and_then(|path| path.parent().map(|d| d.to_path_buf()))
    else {
        return;
    };
    if pair_present(&dir) {
        return;
    }
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("scripts")
        .join("windows-conpty-provision.ps1");
    if !script.is_file() {
        return;
    }
    println!("CONPTY provision: Windows 10 terminal pair missing, provisioning ...");
    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .arg("-TargetDir")
        .arg(&dir)
        .status();
    match status {
        Ok(status) if status.success() => println!("CONPTY provision: ready"),
        Ok(status) => println!(
            "CONPTY provision: script exited {status}; terminal falls back to the inbox ConPTY"
        ),
        Err(error) => println!("CONPTY provision: could not run the script: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_windows_build_number() {
        assert_eq!(parse_build("Microsoft Windows [Version 10.0.19045.4651]"), 19045);
        assert_eq!(parse_build("Microsoft Windows [Version 10.0.22631.4169]"), 22631);
        // Localized cmd output keeps the numeric version shape.
        assert_eq!(parse_build("Microsoft Windows [版本 10.0.19045.6466]"), 19045);
        assert_eq!(parse_build("garbage"), 0);
    }
}
