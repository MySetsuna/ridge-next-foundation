//! `ridge` CLI entry (CHG-069, desktop-cli-kernel-architecture pattern A):
//! a second frontend over the same `ridge-kernel` the desktop shell uses.
//! Own data directory (`RidgeNextCli`), own credentials; runtime sharing
//! with the desktop happens through kernel discovery, never by reading
//! the desktop's credential files.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ridge_kernel::cloud::{
    CloudConfig, Credentials, KernelEntry, PollStatus, account_status_line, kernel_data_dir,
    load_credentials, poll_pairing, probe_health, request_pairing_code, save_credentials,
};
use ridge_kernel::controller::{
    ControllerEvent, device_lines, fetch_devices, run_controller, run_controller_wss,
};
use ridge_kernel::discovery::probe;
use ridge_kernel::session::{
    SessionStatus, clear_session, ensure_fresh_session, login_and_persist, resolve_session_from_env,
};

const TIMEOUT: Duration = Duration::from_secs(10);

fn cli_dir() -> PathBuf {
    kernel_data_dir(KernelEntry::Cli)
}

fn desktop_dir() -> PathBuf {
    kernel_data_dir(KernelEntry::Desktop)
}

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    Version,
    Login { email: Option<String> },
    Logout,
    Status,
    Devices,
    Remote { device: String, relay: bool },
    Pair { desktop: bool },
    Host { desktop: bool },
}

/// Pure argument parsing (unit-tested): unknown input is an honest error
/// with usage, never a guessed command.
fn parse_args(args: &[String]) -> Result<Command, String> {
    let mut iter = args.iter();
    match iter.next().map(String::as_str) {
        None | Some("--help") | Some("-h") | Some("help") => Ok(Command::Help),
        Some("--version") | Some("-V") | Some("version") => Ok(Command::Version),
        Some("login") => {
            let mut email = None;
            while let Some(arg) = iter.next() {
                match arg.as_str() {
                    "--email" => {
                        email = Some(iter.next().cloned().ok_or("--email 需要一个邮箱参数")?);
                    }
                    other if other.starts_with("--email=") => {
                        email = Some(other["--email=".len()..].to_string());
                    }
                    other => return Err(format!("login 不认识的参数：{other}")),
                }
            }
            Ok(Command::Login { email })
        }
        Some("logout") => Ok(Command::Logout),
        Some("status") => Ok(Command::Status),
        Some("devices") => Ok(Command::Devices),
        Some("pair") => {
            let mut desktop = false;
            for arg in iter {
                match arg.as_str() {
                    "--desktop" => desktop = true,
                    other => return Err(format!("pair 不认识的参数：{other}")),
                }
            }
            Ok(Command::Pair { desktop })
        }
        Some("host") => {
            let mut desktop = false;
            for arg in iter {
                match arg.as_str() {
                    "--desktop" => desktop = true,
                    other => return Err(format!("host 不认识的参数：{other}")),
                }
            }
            Ok(Command::Host { desktop })
        }
        Some("remote") => {
            let device = iter.next().cloned().ok_or("remote 需要设备名：ridge remote <device>")?;
            let mut relay = false;
            for arg in iter {
                match arg.as_str() {
                    // CHG-077: WSS relay fallback for networks where ICE
                    // gathers zero candidates; default stays WebRTC.
                    "--relay" => relay = true,
                    other => return Err(format!("remote 不认识的参数：{other}")),
                }
            }
            Ok(Command::Remote { device, relay })
        }
        Some(other) => Err(format!("不认识的命令：{other}")),
    }
}

fn print_help() {
    println!(
        "ridge — Ridge Next 命令行入口（与桌面端共享 ridge-kernel，数据目录隔离）\n\
         \n\
         用法：ridge <命令> [参数]\n\
         \n\
         命令：\n\
         \x20 login [--email <邮箱>]  登录 ridge-cloud 并持久化到 CLI 数据目录\n\
         \x20                         密码从 RIDGE_PASSWORD 环境变量或终端输入读取，不落盘\n\
         \x20 logout                 清除 CLI 持久化登录\n\
         \x20 status                 cloud 可达 / 登录 / 配对 / 桌面与 CLI 内核发现状态\n\
         \x20 devices                列出账号设备（需登录）\n\
         \x20 remote <device> [--relay] 连接远端设备终端（需登录，Ctrl+C 断开≠杀会话；\n\
         \x20                        --relay 走 WSS relay 兜底，ICE 全零网络用）\n\
         \x20 pair [--desktop]       生成配对码绑定本机设备（默认 CLI 目录，--desktop 桌面目录）\n\
         \x20 host [--desktop]       信令 host 上线（显式运行即开公网闸，Ctrl+C 下线）\n\
         \x20 --help                 本帮助\n\
         \x20 --version              版本\n\
         \n\
         环境变量：\n\
         \x20 RIDGE_CLOUD_BASE_URL   覆盖 cloud 地址（自托管）\n\
         \x20 RIDGE_USER_TOKEN       user JWT 覆盖（dev，优先于持久化登录）\n\
         \x20 RIDGE_KERNEL_DATA_DIR  覆盖内核数据目录（测试/自托管）"
    );
}

fn read_line(prompt: &str) -> String {
    print!("{prompt}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    line.trim().to_string()
}

fn cmd_login(email: Option<String>) -> i32 {
    let email = email.unwrap_or_else(|| read_line("邮箱："));
    if email.is_empty() {
        eprintln!("邮箱不能为空");
        return 2;
    }
    let password = match std::env::var("RIDGE_PASSWORD") {
        Ok(p) if !p.is_empty() => p,
        _ => read_line("密码（输入可见，建议用 RIDGE_PASSWORD 环境变量）："),
    };
    if password.is_empty() {
        eprintln!("密码不能为空");
        return 2;
    }
    let config = CloudConfig::from_env();
    match login_and_persist(&config, &email, &password, &cli_dir(), TIMEOUT) {
        Ok(session) => {
            println!("{}", SessionStatus::Persisted(session).status_line());
            println!("登录已持久化到 CLI 数据目录（与桌面端隔离）");
            0
        }
        Err(err) => {
            eprintln!("登录失败：{err}");
            1
        }
    }
}

fn cmd_status() -> i32 {
    let config = CloudConfig::from_env();
    match probe_health(&config, Duration::from_secs(8)) {
        Ok(health) => println!("ridge-cloud 可达（v{}）· {}", health.version, config.base_url()),
        Err(err) => println!("ridge-cloud 不可达（{err}）· {}", config.base_url()),
    }
    let session = ensure_fresh_session(&config, &cli_dir(), TIMEOUT);
    println!("CLI 登录：{}", session.status_line());
    match load_credentials(&cli_dir()) {
        Ok(creds) => println!("CLI 配对：{}", account_status_line(creds.as_ref())),
        Err(err) => println!("CLI 配对：凭据文件异常（{err}）"),
    }
    // Runtime discovery: probe both entries; whoever hosts is reported
    // live, absence/staleness/version drift are honest lines.
    println!("桌面内核：{}", probe(&desktop_dir()).status_line(KernelEntry::Desktop));
    println!("CLI 内核：{}", probe(&cli_dir()).status_line(KernelEntry::Cli));
    0
}

/// Resolve a usable user token or print the honest reason. Returns
/// `(token, username)`.
fn require_login() -> Result<(String, Option<String>), i32> {
    let config = CloudConfig::from_env();
    let session = ensure_fresh_session(&config, &cli_dir(), TIMEOUT);
    let (_s, env_token) = resolve_session_from_env(&cli_dir());
    match session.token(env_token.as_deref()) {
        Some(token) => Ok((token.to_string(), session.username().map(str::to_string))),
        None => {
            eprintln!("{} · 先运行 ridge login", session.status_line());
            Err(2)
        }
    }
}

fn cmd_devices() -> i32 {
    let (token, _username) = match require_login() {
        Ok(pair) => pair,
        Err(code) => return code,
    };
    let config = CloudConfig::from_env();
    match fetch_devices(&config, &token, TIMEOUT) {
        Ok(list) => {
            let lines = device_lines(&list);
            if lines.is_empty() {
                println!("账号下暂无设备（配额 {} · 已启用 {}）", list.quota, list.enabled_count);
            } else {
                for line in lines {
                    println!("{line}");
                }
            }
            0
        }
        Err(err) => {
            eprintln!("设备列表获取失败：{err}");
            1
        }
    }
}

fn cmd_remote(device: &str, relay: bool) -> i32 {
    let (token, username) = match require_login() {
        Ok(pair) => pair,
        Err(code) => return code,
    };
    let username = match username
        .or_else(|| load_credentials(&cli_dir()).ok().flatten().map(|creds| creds.username))
        .or_else(|| std::env::var("RIDGE_USERNAME").ok().filter(|u| !u.trim().is_empty()))
    {
        Some(name) => name,
        None => {
            eprintln!("缺少 username（登录会话/配对凭据/RIDGE_USERNAME 均无）· 无法拼租户入口");
            return 2;
        }
    };
    // stdin bytes -> kernel controller; remote output -> stdout. Closing
    // stdin (Ctrl+C/EOF) ends the controller session; the remote PTY
    // survives on the host (断开≠杀).
    let (input_tx, input_rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin().lock();
        let mut buf = [0u8; 4096];
        loop {
            match stdin.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if input_tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    let config = CloudConfig::from_env();
    let on_event = |event| match event {
        ControllerEvent::State(state) => {
            eprintln!("{}", ridge_kernel::controller::controller_status_line(&state));
        }
        ControllerEvent::Received(bytes) => {
            let mut stdout = std::io::stdout().lock();
            let _ = stdout.write_all(&bytes);
            let _ = stdout.flush();
        }
    };
    let final_state = if relay {
        run_controller_wss(&config, &username, device, &token, input_rx, on_event)
    } else {
        run_controller(&config, &username, device, &token, input_rx, on_event)
    };
    eprintln!("{}", ridge_kernel::controller::controller_status_line(&final_state));
    0
}

/// Device Code Flow pairing (CHG-072, contract §4.4): print the code for
/// the activate page, poll until bound/expired, persist the device token
/// in the chosen entry's kernel data directory. The token never prints.
fn cmd_pair(desktop: bool) -> i32 {
    let config = CloudConfig::from_env();
    let code = match request_pairing_code(&config, TIMEOUT) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("配对码生成失败：{err}");
            return 1;
        }
    };
    println!("配对码：{}", code.pairing_code);
    println!(
        "打开 {}/activate 输入配对码批准（{} 秒内有效）",
        config.base_url().trim_end_matches('/'),
        code.expires_in
    );
    println!("建议设备名：home2（避开已有设备名，以批准页填写为准）");
    println!("等待批准…");
    let _ = std::io::stdout().flush();
    let deadline = Instant::now() + Duration::from_secs(code.expires_in.max(1));
    loop {
        match poll_pairing(&config, &code.poll_token, TIMEOUT) {
            Ok(PollStatus::Pending) => {}
            Ok(PollStatus::Expired) => {
                eprintln!("配对码已过期，重新运行 ridge pair");
                return 1;
            }
            Ok(PollStatus::Bound { token, device_name, username }) => {
                let public_entry = config
                    .tenant_host(&device_name, &username)
                    .map(|host| format!("https://{host}"))
                    .unwrap_or_default();
                let creds =
                    Credentials { username, device_name, public_entry, device_token: token };
                let dir = if desktop { desktop_dir() } else { cli_dir() };
                return match save_credentials(&dir, &creds) {
                    Ok(()) => {
                        println!("绑定成功：{}", account_status_line(Some(&creds)));
                        println!("凭据已落{}数据目录", if desktop { "桌面" } else { "CLI" });
                        0
                    }
                    Err(err) => {
                        eprintln!("绑定成功但凭据落盘失败：{err}");
                        1
                    }
                };
            }
            Err(err) => eprintln!("poll 失败（{err}），继续重试…"),
        }
        if Instant::now() >= deadline {
            eprintln!("配对码已过期，重新运行 ridge pair");
            return 1;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// Signaling host (CHG-073): explicit run opens the public gate; the
/// kernel loop owns the WS, WebRTC peers and PTY sessions, this entry
/// only projects state/note lines. Unpaired is an honest error.
fn cmd_host(desktop: bool) -> i32 {
    let dir = if desktop { desktop_dir() } else { cli_dir() };
    let creds = match load_credentials(&dir) {
        Ok(Some(creds)) => creds,
        Ok(None) => {
            eprintln!(
                "未配对 · 先运行 ridge pair{} 绑定本机设备",
                if desktop { " --desktop" } else { "" }
            );
            return 2;
        }
        Err(err) => {
            eprintln!("凭据文件异常：{err}");
            return 1;
        }
    };
    println!("host 上线中：{}", account_status_line(Some(&creds)));
    let _ = std::io::stdout().flush();
    let registry = std::sync::Arc::new(ridge_kernel::pty::PtyRegistry::new());
    let factory_registry = registry.clone();
    let identity = format!("{}-controller", creds.username);
    let config = CloudConfig::from_env();
    ridge_kernel::signaling::run_host_rtc(
        &creds,
        &config,
        Box::new(move |cid: &str| {
            factory_registry
                .spawn_or_reattach(&identity, cid, &ridge_kernel::pty::default_shell_command())
                .map(|(bridge, _reattached)| bridge)
        }),
        |state| {
            println!("{}", ridge_kernel::signaling::signal_status_line(state));
            let _ = std::io::stdout().flush();
        },
        |note| {
            println!("{note}");
            let _ = std::io::stdout().flush();
        },
    );
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match parse_args(&args) {
        Ok(Command::Help) => {
            print_help();
            0
        }
        Ok(Command::Version) => {
            println!("ridge {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Ok(Command::Login { email }) => cmd_login(email),
        Ok(Command::Logout) => match clear_session(&cli_dir()) {
            Ok(()) => {
                println!("已清除 CLI 持久化登录");
                0
            }
            Err(err) => {
                eprintln!("清除登录失败：{err}");
                1
            }
        },
        Ok(Command::Status) => cmd_status(),
        Ok(Command::Devices) => cmd_devices(),
        Ok(Command::Remote { device, relay }) => cmd_remote(&device, relay),
        Ok(Command::Pair { desktop }) => cmd_pair(desktop),
        Ok(Command::Host { desktop }) => cmd_host(desktop),
        Err(reason) => {
            eprintln!("{reason}\n");
            print_help();
            2
        }
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(raw: &[&str]) -> Vec<String> {
        raw.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parse_help_version_and_commands() {
        assert_eq!(parse_args(&args(&[])), Ok(Command::Help));
        assert_eq!(parse_args(&args(&["--help"])), Ok(Command::Help));
        assert_eq!(parse_args(&args(&["--version"])), Ok(Command::Version));
        assert_eq!(parse_args(&args(&["status"])), Ok(Command::Status));
        assert_eq!(parse_args(&args(&["devices"])), Ok(Command::Devices));
        assert_eq!(
            parse_args(&args(&["login", "--email", "a@b.c"])),
            Ok(Command::Login { email: Some("a@b.c".into()) })
        );
        assert_eq!(
            parse_args(&args(&["login", "--email=a@b.c"])),
            Ok(Command::Login { email: Some("a@b.c".into()) })
        );
        assert_eq!(
            parse_args(&args(&["remote", "home-pc"])),
            Ok(Command::Remote { device: "home-pc".into(), relay: false })
        );
        assert_eq!(
            parse_args(&args(&["remote", "home-pc", "--relay"])),
            Ok(Command::Remote { device: "home-pc".into(), relay: true })
        );
    }

    #[test]
    fn parse_errors_are_honest() {
        assert!(parse_args(&args(&["remote"])).is_err());
        assert!(parse_args(&args(&["remote", "home-pc", "--bogus"])).is_err());
        assert!(parse_args(&args(&["bogus"])).is_err());
        assert!(parse_args(&args(&["login", "--bogus"])).is_err());
        assert!(parse_args(&args(&["login", "--email"])).is_err());
    }

    #[test]
    fn host_args_parse() {
        assert_eq!(parse_args(&args(&["host"])), Ok(Command::Host { desktop: false }));
        assert_eq!(parse_args(&args(&["host", "--desktop"])), Ok(Command::Host { desktop: true }));
        assert!(parse_args(&args(&["host", "--bogus"])).is_err());
    }

    #[test]
    fn pair_args_parse() {
        assert_eq!(parse_args(&args(&["pair"])), Ok(Command::Pair { desktop: false }));
        assert_eq!(parse_args(&args(&["pair", "--desktop"])), Ok(Command::Pair { desktop: true }));
        assert!(parse_args(&args(&["pair", "--bogus"])).is_err());
    }
}
