//! The Remote slide-over (`product-ux.md` §3.8, settled CHG-019): the
//! account avatar menu opens this right-side panel — it overlays the
//! workspace without switching views, is a single instance, and carries the
//! two tabs (connect / accept) on one chrome.
//!
//! Every state is honest (invariants 1/3/7): no gateway service is wired in
//! M01, so the gate switches read as *preferences* beside an explicit
//! "service not running" line, the device and connection groups show their
//! empty states, the QR block says it is generated at enrollment time, and
//! pressing connect reports the §3.8 boundary (transport belongs to
//! kernel/RTP1) instead of fabricating a session.

use std::rc::Rc;

use ridge_ui::tokens as tok;
use zgx::{compose::prelude::*, reactive::Signal};

use crate::panes::{
    active_wash, focus_ring, hover_wash, key_activate, tok_rgb, tok_rgb_alpha, tok_rgba,
};

/// Share group data color (design-system §6 / CHG-029 exception: group colors
/// are flat data tints, not product tokens).
const SHARE_GROUP_TINT: u32 = 0xc9a6ff;
/// The same group's low-ratio flat background.
const SHARE_GROUP_BG: u32 = 0x10a06aff;
/// Slide-over glass: the panel surface at 95% so text over terminal output
/// stays legible (design-system §1.11 glass container).
const PANEL_GLASS_OPACITY: f32 = 0.95;

/// The panel's live state, owned by the shell (signals survive renders).
#[derive(Clone)]
pub struct RemoteState {
    /// Appear/disappear (§5, CHG-040): the slide-over mounts, fades and
    /// slides in from the right over `motion.duration.base`, and fades out
    /// over `motion.duration.fast` before unmounting — instant under the
    /// system reduced-motion preference, with the state change intact.
    pub fade: crate::panes::Transition,
    /// Real account projection shared with the header avatar: remote
    /// controls stay disabled (with a hover explanation) until logged in.
    pub account: Signal<crate::chrome::AccountView>,
    /// `false` = 接入 (connect), `true` = 被接入 (accept).
    pub accept: Signal<bool>,
    // Connect tab.
    pub address: Signal<String>,
    pub totp: Signal<String>,
    pub advanced: Signal<bool>,
    pub connect_note: Signal<String>,
    // Accept tab (session-scoped preferences until the gateway lands).
    pub gate_lan: Signal<bool>,
    pub gate_public: Signal<bool>,
    /// Kernel cloud-probe projection (CHG-064): real ridge-cloud health
    /// result or the honest unreachable reason; never a fabricated online.
    pub cloud_status: Signal<String>,
    /// Kernel enrollment projection (CHG-065): paired account/device/public
    /// entry from persisted credentials, or the honest not-enrolled stage.
    /// Never carries the device token.
    pub account_status: Signal<String>,
    /// Whether this machine is paired (device credentials on disk).
    /// A paired host may open the public gate even when the login
    /// session has expired: the device token is what the host uses.
    pub paired: Signal<bool>,
    /// Pairing form: device name to bind this machine as, the honest
    /// result line, and the intent sink to the kernel thread.
    pub pair_device: Signal<String>,
    pub pair_status: Signal<String>,
    pub on_pair: Rc<dyn Fn(String)>,
    /// Kernel signaling projection (CHG-066): host WS state line from
    /// ridge-kernel; not-enrolled reads honestly, never fabricated online.
    pub signal_status: Signal<String>,
    /// Kernel controller projection (CHG-068): real GET /devices result
    /// lines joined, or the honest not-logged-in empty state. Never a
    /// fabricated device or online flag.
    pub devices_status: Signal<String>,
    /// Controller session status line from the kernel thread (CHG-068);
    /// only ever a projection of real signaling/E2EE state.
    pub controller_status: Signal<String>,
    /// Connect intent sink: the panel asks, the kernel thread owns the
    /// connection (§3.8). Argument is the device name from the address
    /// field / device list.
    pub on_connect: Rc<dyn Fn(String)>,
    /// Login form (CHG-069): email + masked password signals; the intent
    /// goes to the kernel thread, which owns login + persistence (§3.8).
    /// The password is cleared on submit and never projected or logged.
    pub login_email: Signal<String>,
    pub login_password: Signal<String>,
    /// Kernel login projection: persisted-session status or login result.
    pub login_status: Signal<String>,
    /// Runtime-discovery projection (CHG-069): which entry hosts the
    /// kernel status service, or the honest absent/stale/mismatch line.
    pub discovery_status: Signal<String>,
    /// Login intent sink: (email, password) to the kernel thread.
    pub on_login: Rc<dyn Fn(String, String)>,
    // Workspace-share (CHG-070): send-side form + honest projections.
    pub share_grantee: Signal<String>,
    pub share_workspace: Signal<String>,
    pub share_grant_id: Signal<String>,
    /// Sent-shares projection from the kernel thread (or not-logged-in).
    pub share_status: Signal<String>,
    /// Received-shares projection (shared-with-me).
    pub shared_with_me: Signal<String>,
    /// Share intents to the kernel thread: (kind, a, b) =
    /// ("create", grantee, workspace_uuid) / ("revoke", grant_id, "") /
    /// ("refresh", "", "").
    pub on_share: Rc<dyn Fn(String, String, String)>,
    /// Remote terminal view (CHG-070): rendered controller output text
    /// from the kernel adapter, plus the input line back to it.
    pub remote_output: Signal<String>,
    pub remote_input: Signal<String>,
    pub on_remote_input: Rc<dyn Fn(String)>,
    /// LAN gate projection (CHG-070): honest not-listening stage.
    pub lan_status: Signal<String>,
    /// QR payload while the LAN service is really listening
    /// (`ridge://lan?host=..&port=..&fp=..`); empty otherwise.
    pub lan_endpoint: Signal<String>,
}

/// Remote controls require login: disabled + hover explanation otherwise.
trait RemoteGate {
    fn remote_gate(self, logged_in: bool) -> View;
}
impl RemoteGate for View {
    fn remote_gate(self, logged_in: bool) -> View {
        if logged_in { self } else { self.disabled(true).tooltip("需要登录后才能使用远程功能") }
    }
}

fn logged_in(state: &RemoteState) -> bool {
    state.account.with_untracked(|account| account.logged_in)
}

fn label(content: &str) -> View {
    text(content)
        .text_size(tok::font::UI_SIZE_XS as f32)
        .letter_spacing(1.4)
        .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
}

fn heading(content: &str) -> View {
    text(content)
        .text_size(tok::font::UI_SIZE_SM as f32)
        .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT)))
}

fn note(content: &str) -> View {
    text(content)
        .text_size(tok::font::UI_SIZE_XS as f32)
        .text_color(rgb(tok_rgb(tok::color::FG_FAINT)))
}

/// Honest empty state for a device/connection group.
fn empty_row(content: &str) -> View {
    row()
        .w_full()
        .px(tok::space::S5 as f32)
        .py(tok::space::S4 as f32)
        .rounded(tok::radius::MD as f32)
        .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
        .child(
            text(content)
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
        )
}

/// Device-list projection row: real kernel lines or honest empty state.
fn empty_row_signal(content: Signal<String>) -> View {
    row()
        .w_full()
        .px(tok::space::S5 as f32)
        .py(tok::space::S4 as f32)
        .rounded(tok::radius::MD as f32)
        .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
        .child(
            text_signal(move || content.get())
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
        )
}

fn section(head: &str, count: &str, tint: u32) -> View {
    row()
        .w_full()
        .items_center()
        .gap(tok::space::S4 as f32)
        .child(label(head))
        .child(text(count).text_size(tok::font::UI_SIZE_XS as f32).text_color(rgb(tint)))
}

/// Segmented control shared by the two tabs (same family as the panel
/// `seg` in the design system).
fn seg_tab(title: &str, active: bool, on_click: impl Fn() + 'static) -> View {
    let activate: Rc<dyn Fn()> = Rc::new(on_click);
    let key = activate.clone();
    key_activate(
        div()
            .px(tok::space::S5 as f32)
            .py(tok::space::S2 as f32)
            .rounded(tok::radius::SM as f32)
            .bg(if active { rgba(tok_rgb_alpha(tok::state::SELECTED)) } else { rgba(0x00000000) })
            .child(text(title).text_size(tok::font::UI_SIZE_XS as f32).text_color(rgb(tok_rgb(
                if active { tok::color::FG_DEFAULT } else { tok::color::FG_MUTED },
            ))))
            .hover(hover_wash)
            .active(active_wash)
            .focusable(true)
            .focus(focus_ring),
        key,
    )
    .on_click(move || activate())
}

fn input(placeholder: &str, value: Signal<String>, wide: bool) -> View {
    let field = text_input(placeholder, value).h(30.);
    if wide { field.grow() } else { field.w(96.) }
}

/// Minimal login form (CHG-069): email + masked password + login button.
/// The kernel thread performs login and persists the user JWT in the
/// desktop kernel data directory; the panel only projects the result.
fn login_section(state: &RemoteState) -> View {
    if logged_in(state) {
        let label = state.account.with_untracked(|account| account.label.clone());
        let login_status = state.login_status.clone();
        return column()
            .w_full()
            .gap(tok::space::S3 as f32)
            .p(tok::space::S5 as f32)
            .rounded(tok::radius::LG as f32)
            .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
            .border(1.)
            .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
            .child(heading("账号"))
            .child(note(&label))
            .child({
                text_signal(move || login_status.get())
                    .text_size(tok::font::UI_SIZE_XS as f32)
                    .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
            });
    }
    let email = state.login_email.clone();
    let password = state.login_password.clone();
    let login_status = state.login_status.clone();
    let on_login = state.on_login.clone();
    let email_for_submit = state.login_email.clone();
    let password_for_submit = state.login_password.clone();
    column()
        .w_full()
        .gap(tok::space::S4 as f32)
        .p(tok::space::S5 as f32)
        .rounded(tok::radius::LG as f32)
        .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
        .border(1.)
        .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
        .child(heading("账号登录"))
        .child(
            row()
                .w_full()
                .gap(tok::space::S4 as f32)
                .items_center()
                .child(input("邮箱", email, true))
                .child(text_input("密码", password).secure(true).h(30.).grow())
                .child(
                    button()
                        .h(30.)
                        .px(tok::space::S5 as f32)
                        .rounded(tok::radius::MD as f32)
                        .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
                        .child(text("登录").text_size(tok::font::UI_SIZE_SM as f32))
                        .on_click(move || {
                            let email = email_for_submit.with_untracked(|e| e.trim().to_string());
                            let password = password_for_submit.with_untracked(|p| p.clone());
                            // Clear immediately: the password lives only
                            // in the kernel thread's login request.
                            password_for_submit.set(String::new());
                            if !email.is_empty() && !password.is_empty() {
                                on_login(email, password);
                            }
                        }),
                ),
        )
        .child({
            text_signal(move || login_status.get())
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
        })
}

/// Workspace-share send side (CHG-070, §4.5): invite form + sent/received
/// projections. The kernel thread owns the cloud calls; unlogged-in reads
/// honestly from the projection, never a fabricated share.
fn share_section(state: &RemoteState) -> View {
    let grantee = state.share_grantee.clone();
    let workspace = state.share_workspace.clone();
    let grant_id = state.share_grant_id.clone();
    let share_status = state.share_status.clone();
    let shared_with_me = state.shared_with_me.clone();
    let on_share = state.on_share.clone();
    let grantee_submit = state.share_grantee.clone();
    let workspace_submit = state.share_workspace.clone();
    let grant_submit = state.share_grant_id.clone();
    let on_share_create = on_share.clone();
    let on_share_revoke = on_share.clone();
    column()
        .w_full()
        .gap(tok::space::S4 as f32)
        .p(tok::space::S5 as f32)
        .rounded(tok::radius::LG as f32)
        .bg(rgba(SHARE_GROUP_BG))
        .border(1.)
        .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
        .child(heading("分享工作区给…（跨用户 · operator）"))
        .child(
            row()
                .w_full()
                .gap(tok::space::S4 as f32)
                .items_center()
                .child(input("受邀账号/邮箱", grantee, true))
                .child(input("工作区 UUID", workspace, true))
                .child(
                    button()
                        .h(30.)
                        .px(tok::space::S5 as f32)
                        .rounded(tok::radius::MD as f32)
                        .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
                        .child(text("分享").text_size(tok::font::UI_SIZE_SM as f32))
                        .remote_gate(logged_in(state))
                        .on_click(move || {
                            let grantee = grantee_submit.with_untracked(|g| g.trim().to_string());
                            let workspace =
                                workspace_submit.with_untracked(|w| w.trim().to_string());
                            if !grantee.is_empty() && !workspace.is_empty() {
                                on_share_create("create".into(), grantee, workspace);
                            }
                        }),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(tok::space::S4 as f32)
                .items_center()
                .child(input("grant UUID（撤销）", grant_id, true))
                .child(
                    button()
                        .h(30.)
                        .px(tok::space::S5 as f32)
                        .rounded(tok::radius::MD as f32)
                        .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                        .child(text("撤销").text_size(tok::font::UI_SIZE_SM as f32))
                        .remote_gate(logged_in(state))
                        .on_click(move || {
                            let id = grant_submit.with_untracked(|g| g.trim().to_string());
                            if !id.is_empty() {
                                on_share_revoke("revoke".into(), id, String::new());
                            }
                        }),
                )
                .child(
                    button()
                        .h(30.)
                        .px(tok::space::S5 as f32)
                        .rounded(tok::radius::MD as f32)
                        .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                        .child(text("刷新").text_size(tok::font::UI_SIZE_SM as f32))
                        .remote_gate(logged_in(state))
                        .on_click(move || {
                            on_share("refresh".into(), String::new(), String::new());
                        }),
                ),
        )
        .child({
            text_signal(move || share_status.get())
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
        })
        .child(section("分享给我的", "跨用户", SHARE_GROUP_TINT))
        .child({
            text_signal(move || shared_with_me.get())
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
        })
}

/// Remote terminal mount (CHG-070): read-only rendered output from the
/// kernel adapter (zgx Terminal has no output-injection surface) plus an
/// input line sent back through the controller channel.
fn remote_terminal_section(state: &RemoteState) -> View {
    let output = state.remote_output.clone();
    let input_signal = state.remote_input.clone();
    let input_submit = state.remote_input.clone();
    let on_remote_input = state.on_remote_input.clone();
    column()
        .w_full()
        .gap(tok::space::S4 as f32)
        .p(tok::space::S5 as f32)
        .rounded(tok::radius::LG as f32)
        .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
        .border(1.)
        .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
        .child(heading("远端终端（只读视图）"))
        .child({
            text_signal(move || {
                let text = output.get();
                if text.is_empty() {
                    "连接远端设备后，终端输出在此挂载（ANSI 已剥离）".to_string()
                } else {
                    text
                }
            })
            .text_size(tok::font::UI_SIZE_XS as f32)
            .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT)))
        })
        .child(
            row()
                .w_full()
                .gap(tok::space::S4 as f32)
                .items_center()
                .child(input("输入命令回车发送", input_signal, true))
                .child(
                    button()
                        .h(30.)
                        .px(tok::space::S5 as f32)
                        .rounded(tok::radius::MD as f32)
                        .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
                        .child(text("发送").text_size(tok::font::UI_SIZE_SM as f32))
                        .remote_gate(logged_in(state))
                        .on_click(move || {
                            let line = input_submit.with_untracked(|l| l.clone());
                            input_submit.set(String::new());
                            on_remote_input(line);
                        }),
                ),
        )
}

/// The connect (出站) tab: one-line quick form, the folded four-step
/// wizard outline, and the two source groups with honest empty states.
fn connect_tab(state: &RemoteState) -> View {
    let advanced = state.advanced.clone();
    let address = state.address.clone();
    let totp = state.totp.clone();
    let note_signal = state.connect_note.clone();
    let on_connect = state.on_connect.clone();
    let address_for_connect = state.address.clone();
    column()
        .w_full()
        .gap(tok::space::S4 as f32)
        .child(
            column()
                .w_full()
                .gap(tok::space::S4 as f32)
                .p(tok::space::S5 as f32)
                .rounded(tok::radius::LG as f32)
                .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                .border(1.)
                .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .child(heading("快速连接"))
                        .child(div().grow())
                        .child(
                            text("高级向导 ▸")
                                .text_size(tok::font::UI_SIZE_XS as f32)
                                .text_color(rgb(tok_rgb(tok::color::FG_FAINT)))
                                .on_click({
                                    let advanced = advanced.clone();
                                    move || {
                                        advanced.update(|open| *open = !*open);
                                    }
                                }),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .gap(tok::space::S4 as f32)
                        .items_center()
                        .child(input("地址", address, true))
                        .child(input("6 位 TOTP", totp, false))
                        .child(
                            button()
                                .h(30.)
                                .px(tok::space::S5 as f32)
                                .rounded(tok::radius::MD as f32)
                                .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
                                .child(text("连接").text_size(tok::font::UI_SIZE_SM as f32))
                                .remote_gate(logged_in(state))
                                .on_click({
                                    let note = note_signal.clone();
                                    let on_connect = on_connect.clone();
                                    let address = address_for_connect.clone();
                                    move || {
                                        let device =
                                            address.with_untracked(|a| a.trim().to_string());
                                        if device.is_empty() {
                                            note.set(
                                                "先填设备名（或从下方账号设备列表选一台填入）再连接"
                                                    .to_string(),
                                            );
                                        } else {
                                            // Kernel thread owns transport
                                            // (§3.8); status returns via
                                            // controller_status projection.
                                            note.set(format!("已请求连接 {device} · 状态见下方"));
                                            on_connect(device);
                                        }
                                    }
                                }),
                        ),
                )
                .child(switch(
                    move || advanced.get(),
                    move |open: bool, _cx: &mut Context| {
                        if !open {
                            return div();
                        }
                        column()
                            .w_full()
                            .gap(tok::space::S2 as f32)
                            .child(note("① 选方式：云 {device}-{username} / LAN 地址 :5001"))
                            .child(note("② 认证：云 = 账号 + 配对码；LAN = 6 位 TOTP（/verify）"))
                            .child(note("③ 连接：wss 握手 JWT(role) + capabilities，TLS 强制"))
                            .child(note("④ 落位：拓扑投影重建 → B1 挂 pane / B2 接管工作区"))
                    },
                ))
                .child({
                    let note_signal = note_signal.clone();
                    text_signal(move || {
                        let text = note_signal.get();
                        if text.is_empty() {
                            "地址 + 动态码即可连接；传输、凭据与拓扑由 kernel/RTP1 管理（§3.8）"
                                .to_string()
                        } else {
                            text
                        }
                    })
                    .text_size(tok::font::UI_SIZE_XS as f32)
                    .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
                }),
        )
        .child(login_section(state))
        .child(section("我的设备", "账号", tok_rgb(tok::color::FG_FAINT)))
        .child({
            let devices_status = state.devices_status.clone();
            empty_row_signal(devices_status)
        })
        .child({
            let controller_status = state.controller_status.clone();
            text_signal(move || controller_status.get())
                .text_size(tok::font::UI_SIZE_XS as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
        })
        .child(remote_terminal_section(state))
        .child(share_section(state))
        .child(note("host ≠ SSH · 断开 ≠ 杀（远端 PTY 存活）"))
}

/// QR enrollment state: never a bare placeholder. Each stage says what is
/// missing (login, gate, service) and the ready stage renders a real QR
/// of the LAN endpoint the kernel is actually listening on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QrState {
    LoggedOut,
    GateOff,
    StartingOrFailed,
    Ready,
}

fn qr_state(logged_in: bool, gate_lan: bool, endpoint: &str) -> QrState {
    match (logged_in, gate_lan, endpoint.is_empty()) {
        (false, _, _) => QrState::LoggedOut,
        (true, false, _) => QrState::GateOff,
        (true, true, true) => QrState::StartingOrFailed,
        (true, true, false) => QrState::Ready,
    }
}

fn qr_canvas(payload: String) -> View {
    let modules: Vec<bool> = match qrcode::QrCode::new(payload.as_bytes()) {
        Ok(code) => {
            code.to_colors().into_iter().map(|color| color == qrcode::Color::Dark).collect()
        }
        Err(_) => Vec::new(),
    };
    let width = (modules.len() as f32).sqrt() as usize;
    canvas(move |(w, h)| {
        let mut draw = Canvas::new();
        let mut bg = Path::builder();
        bg.move_to(0., 0.).line_to(w, 0.).line_to(w, h).line_to(0., h);
        if let Ok(path) = bg.build() {
            draw.fill(path, rgb(0xffffff));
        }
        if width == 0 {
            return draw;
        }
        let quiet = 2usize;
        let cell = w.min(h) / (width + quiet * 2) as f32;
        let mut fg = Path::builder();
        for (index, dark) in modules.iter().enumerate() {
            if !dark {
                continue;
            }
            let x = ((index % width) + quiet) as f32 * cell;
            let y = ((index / width) + quiet) as f32 * cell;
            fg.move_to(x, y).line_to(x + cell, y).line_to(x + cell, y + cell).line_to(x, y + cell);
        }
        if let Ok(path) = fg.build() {
            draw.fill(path, rgb(0x111111));
        }
        draw
    })
    .w(132.)
    .h(132.)
    .rounded(tok::radius::MD as f32)
    .overflow_hidden()
}

fn qr_section(state: &RemoteState) -> View {
    let account = state.account.clone();
    let gate = state.gate_lan.clone();
    let endpoint = state.lan_endpoint.clone();
    let status = state.lan_status.clone();
    switch(
        move || (account.get().logged_in, gate.get(), endpoint.get(), status.get()),
        move |(logged_in, gate_lan, endpoint, status): (bool, bool, String, String),
              _cx: &mut Context| {
            let (box_text, title, detail): (Option<String>, &str, String) =
                match qr_state(logged_in, gate_lan, &endpoint) {
                    QrState::LoggedOut => (
                        Some("\u{1f980}".to_string()),
                        "扫码绑定",
                        "未登录：登录后开启局域网生成二维码".to_string(),
                    ),
                    QrState::GateOff => (
                        Some("QR".to_string()),
                        "扫码绑定",
                        "未开启局域网：打开上方局域网闸后生成".to_string(),
                    ),
                    QrState::StartingOrFailed => {
                        (Some("…".to_string()), "扫码绑定", status.clone())
                    }
                    QrState::Ready => (None, "扫码绑定", endpoint.clone()),
                };
            let qr_box = match box_text {
                Some(text) => div()
                    .w(132.)
                    .h(132.)
                    .rounded(tok::radius::MD as f32)
                    .border(1.)
                    .border_color(rgb(tok_rgb(tok::color::BORDER_STRONG)))
                    .items_center()
                    .justify_center()
                    .child(note(&text)),
                None => qr_canvas(endpoint.clone()),
            };
            row()
                .w_full()
                .gap(tok::space::S5 as f32)
                .items_center()
                .p(tok::space::S5 as f32)
                .rounded(tok::radius::LG as f32)
                .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                .border(1.)
                .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
                .child(qr_box)
                .child(
                    column()
                        .grow()
                        .min_w(0.)
                        .gap(tok::space::S2 as f32)
                        .child(heading(title))
                        .child(
                            text(detail)
                                .truncate()
                                .min_w(0.)
                                .text_size(tok::font::UI_SIZE_XS as f32)
                                .text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
                        )
                        .child(note("扫码含局域网地址与指纹；连接时仍需 6 位动态码验证")),
                )
        },
    )
}

/// The accept (入站) tab: dual gates as preferences beside the honest
/// service status, QR enrollment labeled at-generation-time, and the
/// device/connection groups with honest empty states.
/// Pairing this machine (the missing desktop entry): logged in and not
/// yet paired shows the device-name form; paired shows the bound
/// identity and public entry. The kernel thread does the bind and
/// starts the host loop, so no restart is needed after pairing.
fn pair_section(state: &RemoteState) -> View {
    let paired = state.paired.with_untracked(|p| *p);
    let account_status = state.account_status.clone();
    let pair_status = state.pair_status.clone();
    let mut card = column()
        .w_full()
        .gap(tok::space::S4 as f32)
        .p(tok::space::S5 as f32)
        .rounded(tok::radius::LG as f32)
        .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
        .border(1.)
        .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
        .child(heading("本机配对"));
    if paired {
        card = card
            .child({
                text_signal(move || account_status.get())
                    .text_size(tok::font::UI_SIZE_XS as f32)
                    .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
            })
            .child(note("打开下方公网开关后，用公网入口在浏览器登录即可连接本机终端"));
    } else if !logged_in(state) {
        card = card.child(note("先在上方登录账号，再把本机绑定为一台设备，获得公网入口"));
    } else {
        let device = state.pair_device.clone();
        let device_submit = state.pair_device.clone();
        let on_pair = state.on_pair.clone();
        card = card
            .child(note("给本机起个设备名（小写字母、数字和连字符），绑定后获得公网入口"))
            .child(
                row()
                    .w_full()
                    .gap(tok::space::S4 as f32)
                    .items_center()
                    .child(input("设备名，如 home-pc", device, true))
                    .child(
                        button()
                            .h(30.)
                            .px(tok::space::S5 as f32)
                            .rounded(tok::radius::MD as f32)
                            .bg(rgba(tok_rgb_alpha(tok::state::SELECTED)))
                            .child(text("绑定本机").text_size(tok::font::UI_SIZE_SM as f32))
                            .on_click(move || {
                                let name =
                                    device_submit.with_untracked(|d| d.trim().to_string());
                                if !name.is_empty() {
                                    on_pair(name);
                                }
                            }),
                    ),
            );
    }
    card.child({
        text_signal(move || pair_status.get())
            .text_size(tok::font::UI_SIZE_XS as f32)
            .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
    })
}

fn accept_tab(state: &RemoteState) -> View {
    let gate_lan = state.gate_lan.clone();
    let gate_public = state.gate_public.clone();
    column()
        .w_full()
        .gap(tok::space::S4 as f32)
        .child(login_section(state))
        .child(pair_section(state))
        .child(
            column()
                .w_full()
                .p(tok::space::S5 as f32)
                .rounded(tok::radius::LG as f32)
                .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                .border(1.)
                .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .child(heading("启动远端接入"))
                        .child(div().grow())
                        .child(
                            text("两闸独立 · 主入口")
                                .text_size(tok::font::UI_SIZE_XS as f32)
                                .text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
                        ),
                )
                .child(
                    column()
                        .w_full()
                        .gap(tok::space::S3 as f32)
                        .py(tok::space::S4 as f32)
                        .child(
                            row()
                                .w_full()
                                .items_center()
                                .gap(tok::space::S4 as f32)
                                .child(
                                    column()
                                        .grow()
                                        .gap(tok::space::S1 as f32)
                                        .child(heading("局域网允许接入"))
                                        .child(note("监听 :5001 · TLS 自签 CA · mDNS 广播")),
                                )
                                .child(checkbox("允许", gate_lan).remote_gate(logged_in(state))),
                        )
                        .child(
                            row()
                                .w_full()
                                .items_center()
                                .gap(tok::space::S4 as f32)
                                .child(
                                    column()
                                        .grow()
                                        .gap(tok::space::S1 as f32)
                                        .child(heading("公网允许接入"))
                                        .child(note("ridge-cloud 登录 → 信令 · E2EE 就绪")),
                                )
                                .child(
                                    checkbox("允许", gate_public).remote_gate(
                                        logged_in(state)
                                            || state.paired.with_untracked(|p| *p),
                                    ),
                                ),
                        ),
                )
                .child({
                    let cloud_status = state.cloud_status.clone();
                    text_signal(move || cloud_status.get())
                        .text_size(tok::font::UI_SIZE_XS as f32)
                        .text_color(rgb(tok_rgb(tok::color::STATUS_WARNING_FG)))
                })
                .child({
                    let account_status = state.account_status.clone();
                    text_signal(move || account_status.get())
                        .text_size(tok::font::UI_SIZE_XS as f32)
                        .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
                })
                .child({
                    let signal_status = state.signal_status.clone();
                    text_signal(move || signal_status.get())
                        .text_size(tok::font::UI_SIZE_XS as f32)
                        .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
                })
                .child({
                    let discovery_status = state.discovery_status.clone();
                    text_signal(move || discovery_status.get())
                        .text_size(tok::font::UI_SIZE_XS as f32)
                        .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
                })
                .child({
                    let lan_status = state.lan_status.clone();
                    text_signal(move || lan_status.get())
                        .text_size(tok::font::UI_SIZE_XS as f32)
                        .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
                })
                .child(note("关一不影响另一；关闭 = 拒新连接 + 断开该路现有连接")),
        )
        .child(qr_section(state))
        .child(section("已授权设备", "0", tok_rgb(tok::color::FG_FAINT)))
        .child(empty_row("暂无授权设备 · 撤销即失效"))
        .child(section("当前连接", "0", tok_rgb(tok::color::FG_FAINT)))
        .child(empty_row("暂无活动连接 · 每连接独立视图（输入带 controller_id）"))
        .child(note("服务端裁剪能力面 · 断网 ≠ 终端消失 · epoch 重绑需显式重发现"))
}

/// The slide-over itself: right side under the header, single instance,
/// Escape/✕ close it; it never switches the workspace view (§3.8). It
/// appears with a short task-driven fade/slide from the right and fades
/// back out before unmounting (§5, CHG-040).
pub fn remote_panel(state: RemoteState) -> View {
    let mounted = state.fade.mounted();
    switch(
        {
            let mounted = mounted.clone();
            move || mounted.get()
        },
        {
            let state = state.clone();
            move |on: bool, _cx: &mut Context| {
                if !on {
                    return div();
                }
                let accept = state.accept.clone();
                let fade = state.fade.clone();
                let close = fade.clone();
                column()
                    .absolute()
                    .top(tok::chrome::HEADER_HEIGHT as f32)
                    .right(0.)
                    .bottom(0.)
                    .w(408.)
                    .max_w(408.)
                    .min_w(0.)
                    .p(tok::space::S5 as f32)
                    .gap(tok::space::S4 as f32)
                    .bg(rgba(tok_rgba(tok::color::BG_PANEL, PANEL_GLASS_OPACITY)))
                    .backdrop_blur(tok::material::BLUR_MD_PX as f32)
                    .rounded_corners(Corners {
                        top_left: tok::radius::XL as f32,
                        top_right: 0.,
                        bottom_right: 0.,
                        bottom_left: tok::radius::XL as f32,
                    })
                    .border(1.)
                    .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
                    .child(
                        row()
                            .w_full()
                            .items_center()
                            .gap(tok::space::S4 as f32)
                            .child(
                                text("远程")
                                    .text_size(tok::font::UI_SIZE_LG as f32)
                                    .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT))),
                            )
                            .child(
                                row()
                                    .gap(tok::space::S1 as f32)
                                    .p(tok::space::S1 as f32)
                                    .rounded(tok::radius::MD as f32)
                                    .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                                    .child(seg_tab("接入", !accept.with_untracked(|a| *a), {
                                        let accept = accept.clone();
                                        move || {
                                            accept.set(false);
                                        }
                                    }))
                                    .child(seg_tab("被接入", accept.with_untracked(|a| *a), {
                                        let accept = accept.clone();
                                        move || {
                                            accept.set(true);
                                        }
                                    })),
                            )
                            .child(div().grow())
                            .child({
                                let activate: Rc<dyn Fn()> = {
                                    let close = close.clone();
                                    Rc::new(move || {
                                        close.close();
                                    })
                                };
                                let key = activate.clone();
                                key_activate(
                                    div()
                                        .w(24.)
                                        .h(24.)
                                        .rounded(tok::radius::SM as f32)
                                        .items_center()
                                        .hover(hover_wash)
                                        .active(active_wash)
                                        .focusable(true)
                                        .focus(focus_ring)
                                        .child(
                                            text("✕")
                                                .text_size(tok::font::UI_SIZE_XS as f32)
                                                .text_color(rgb(tok_rgb(tok::color::FG_MUTED))),
                                        ),
                                    key,
                                )
                                .on_click(move || activate())
                            }),
                    )
                    .child(switch(
                        {
                            let accept = state.accept.clone();
                            let account = state.account.clone();
                            let paired = state.paired.clone();
                            move || (accept.get(), account.get().logged_in, paired.get())
                        },
                        {
                            let state = state.clone();
                            move |(is_accept, _logged_in, _paired): (bool, bool, bool),
                                  _cx: &mut Context| {
                                let body = if is_accept {
                                    accept_tab(&state)
                                } else {
                                    connect_tab(&state)
                                };
                                crate::panes::scrollable_y(body.w_full())
                            }
                        },
                    ))
                    .child({
                        let close = state.fade.clone();
                        row()
                            .w_full()
                            .items_center()
                            .child(note("Esc 关闭 ·不切换工作区视图"))
                            .child(div().grow())
                            .child({
                                let activate: Rc<dyn Fn()> = {
                                    let close = close.clone();
                                    Rc::new(move || {
                                        close.close();
                                    })
                                };
                                let key = activate.clone();
                                key_activate(
                                    text("✕")
                                        .text_size(tok::font::UI_SIZE_XS as f32)
                                        .text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
                                    key,
                                )
                                .on_click(move || activate())
                            })
                    })
                    // The fade/slide rides the compositor (opacity + translate),
                    // so the panel's layout and its siblings never relayout.
                    .reactive_style(fade.style())
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{QrState, qr_state};

    #[test]
    fn qr_state_covers_login_gate_and_ready() {
        assert_eq!(qr_state(false, true, "ridge://lan"), QrState::LoggedOut);
        assert_eq!(qr_state(true, false, ""), QrState::GateOff);
        assert_eq!(qr_state(true, true, ""), QrState::StartingOrFailed);
        assert_eq!(qr_state(true, true, "ridge://lan"), QrState::Ready);
    }
}
