//! Ridge 组件层：桌面已验证的 5 个用法收在这里统一复用。
//!
//! 放置理由：`crates/ridge-ui` 按设计只放零依赖的设计 token，不引 zgx；
//! 现在只有桌面一个消费者，先在桌面内建组件层（本模块 + showcase 展厅），
//! 等 Web 端也要用同一批件时，再把本模块整体搬成 adapter crate，
//! 不提前为不存在的第二个消费者造 crate。
//!
//! 5 个件：
//! 1. 头像登录菜单 `avatar_menu`（未登录小螃蟹、真实账号状态，锚点是裸 `button()`）
//! 2. TabBar `tab_bar`（不换行、长标题省略、当前 tab 不被挤掉）
//! 3. 浮窗 `floating_panel`（绝对定位 + layer，不占布局、不挤后面的内容）
//! 4. 双向滚动区 `scroll_both` / `scroll_area_x` / `scroll_area_y`
//!    （`scroll` + `scroll_x` + `wheel_across`，普通滚轮也能横滚）
//! 5. 设置 pane `settings_pane`（窄了横滚，不裁切）
//!
//! 其中 1/2/5 的实现仍在原模块（chrome/panes/views），这里统一出口，
//! 桌面和展厅都从这里取，保证展厅里看的就是桌面里跑的同一份代码；
//! 3/4 是从 main/views 里抽出的新件，桌面已改用。

use ridge_ui::tokens as tok;
use zgx::{
    compose::prelude::*,
    reactive::Signal,
    scene::{BoxShadow, Color, Transform},
};
use zgx_desktop::WindowBounds;

use crate::panes::{ridge_scroll, ridge_scroll_x, tok_rgb, tok_rgba};

// 组件层出口：展厅/桌面按需取用，未被当前二进制用到的也保留。
#[allow(unused_imports)]
pub use crate::chrome::{AccountView, account_view, avatar_menu};
#[allow(unused_imports)]
pub use crate::panes::scrollable_y as scroll_area_y;
pub use crate::panes::tab_strip as tab_bar;
pub use crate::views::settings_view as settings_pane;

/// 浮窗宽度：按请求宽夹在 220..=360，且不超出窗口（两边各留 8）。
pub fn floating_panel_width(requested: f32, window_w: f32) -> f32 {
    requested.clamp(220., 360.).min((window_w - 16.).max(160.))
}

/// 非模态浮窗外壳：绝对定位在父容器左上、`.layer()` 抬到上层，
/// 不参与布局——开关浮窗不会挤压或重排后面的内容（终端 pane 不会跟着 resize）。
/// 父容器需是定位上下文（桌面 body / 展厅演示区都是满尺寸 div）。
/// 内容自己负责内部滚动；外壳只管位置、宽度、圆角、底色、边框和阴影。
pub fn floating_panel(
    content: View,
    panel_width: Signal<f32>,
    window_bounds: Signal<WindowBounds>,
) -> View {
    column()
        .absolute()
        .layer()
        .top(8.)
        .left(8.)
        .bottom(8.)
        .overflow_hidden()
        .rounded(tok::radius::LG as f32)
        .bg(rgba(tok_rgba(tok::color::BG_PANEL, 0.97)))
        .backdrop_blur(tok::material::BLUR_MD_PX as f32)
        .border(1.)
        .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
        .shadow(BoxShadow {
            color: Color(0, 0, 0, 128),
            offset: Transform { x: 0., y: 16. },
            blur_radius: 24.,
            spread: 0.,
        })
        .reactive_style(move || {
            let window_w = window_bounds.get().size.0 as f32;
            Styles::new().w(floating_panel_width(panel_width.get(), window_w))
        })
        .child(content.grow().min_h(0.).w_full())
}

/// 双向滚动区：竖滚 `scroll` 套横滚 `scroll_x`，横滚带 `wheel_across`
/// （普通鼠标滚轮也能横滚）。内容比视口高/宽时滚动，不裁切、不撑布局。
/// 调用方给内容定最小宽（如设置页 660），标题等要跟着横滚的就放进内容里。
pub fn scroll_both(content: View) -> View {
    component(move |cx| {
        let offset_y = cx.state(0f32);
        let offset_x = cx.state(0f32);
        ridge_scroll(offset_y)
            .grow()
            .w_full()
            .min_w(0.)
            .min_h(0.)
            .child(ridge_scroll_x(offset_x).w_full().min_w(0.).child(content))
    })
}

/// 只有横滚的滚动区（自带 offset，普通滚轮可横滚）。
#[allow(dead_code)] // 组件层出口，桌面暂无纯横滚场景，展厅双向区已覆盖横滚
pub fn scroll_area_x(content: View) -> View {
    component(move |cx| {
        let offset = cx.state(0f32);
        ridge_scroll_x(offset).w_full().min_w(0.).child(content)
    })
}

#[cfg(test)]
mod tests {
    use super::floating_panel_width;

    #[test]
    fn floating_panel_width_clamps_to_window() {
        assert_eq!(floating_panel_width(260., 1280.), 260.);
        assert_eq!(floating_panel_width(100., 1280.), 220.);
        assert_eq!(floating_panel_width(900., 1280.), 360.);
        // 窄窗口：不超出窗口，两边各留 8；再窄也有 160 下限。
        assert_eq!(floating_panel_width(360., 300.), 284.);
        assert_eq!(floating_panel_width(360., 100.), 160.);
    }
}
