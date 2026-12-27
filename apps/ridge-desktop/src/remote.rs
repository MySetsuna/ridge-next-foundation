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

/// The connect (出站) tab: one-line quick form, the folded four-step
/// wizard outline, and the two source groups with honest empty states.
fn connect_tab(state: &RemoteState) -> View {
    let advanced = state.advanced.clone();
    let address = state.address.clone();
    let totp = state.totp.clone();
    let note_signal = state.connect_note.clone();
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
                                .on_click({
                                    let note = note_signal.clone();
                                    move || {
                                        note.set(
                                            "连接与传输归 kernel/RTP1（§3.8 边界）；网关服务随 remote 增量接入，当前不发起连接"
                                                .to_string(),
                                        );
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
                            "地址 + 动态码即可连接；传输、凭据与拓扑由 kernel/RTP1 管理（§3.8）".to_string()
                        } else {
                            text
                        }
                    })
                    .text_size(tok::font::UI_SIZE_XS as f32)
                    .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
                }),
        )
        .child(section("我的设备", "0", tok_rgb(tok::color::FG_FAINT)))
        .child(empty_row("暂无已接入设备 · 随 remote 增量显示（账号设备列表 / LAN 发现）"))
        .child(section("分享给我的", "0", SHARE_GROUP_TINT))
        .child(
            row()
                .w_full()
                .px(tok::space::S5 as f32)
                .py(tok::space::S4 as f32)
                .rounded(tok::radius::MD as f32)
                .bg(rgba(SHARE_GROUP_BG))
                .child(
                    text("暂无分享给我的 pane / 工作区（跨用户 share）")
                        .text_size(tok::font::UI_SIZE_XS as f32)
                        .text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
                ),
        )
        .child(note("host ≠ SSH · 断开 ≠ 杀（远端 PTY 存活）"))
}

/// The accept (入站) tab: dual gates as preferences beside the honest
/// service status, QR enrollment labeled at-generation-time, and the
/// device/connection groups with honest empty states.
fn accept_tab(state: &RemoteState) -> View {
    let gate_lan = state.gate_lan.clone();
    let gate_public = state.gate_public.clone();
    column()
        .w_full()
        .gap(tok::space::S4 as f32)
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
                                .child(checkbox("允许", gate_lan)),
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
                                .child(checkbox("允许", gate_public)),
                        ),
                )
                .child(
                    text("服务未运行（remote 增量前）· 开关为接入偏好，不伪造在线（不变量 7）")
                        .text_size(tok::font::UI_SIZE_XS as f32)
                        .text_color(rgb(tok_rgb(tok::color::STATUS_WARNING_FG))),
                )
                .child(note("关一不影响另一；关闭 = 拒新连接 + 断开该路现有连接")),
        )
        .child(
            row()
                .w_full()
                .gap(tok::space::S5 as f32)
                .items_center()
                .p(tok::space::S5 as f32)
                .rounded(tok::radius::LG as f32)
                .bg(rgba(tok_rgb_alpha(tok::state::HOVER)))
                .border(1.)
                .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
                .child(
                    div()
                        .w(72.)
                        .h(72.)
                        .rounded(tok::radius::MD as f32)
                        .border(1.)
                        .border_color(rgb(tok_rgb(tok::color::BORDER_STRONG)))
                        .items_center()
                        .justify_center()
                        .child(note("QR")),
                )
                .child(
                    column()
                        .grow()
                        .gap(tok::space::S2 as f32)
                        .child(heading("扫码绑定"))
                        .child(note("扫码 → 输 6 位码 → /verify → token"))
                        .child(note("二维码与动态码随 TOTP 绑定增量生成（不伪造）")),
                ),
        )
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
                            move || accept.get()
                        },
                        {
                            let state = state.clone();
                            move |is_accept: bool, _cx: &mut Context| {
                                let body = if is_accept {
                                    accept_tab(&state)
                                } else {
                                    connect_tab(&state)
                                };
                                body.grow().w_full()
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
