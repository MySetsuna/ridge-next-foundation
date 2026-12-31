//! 组件展厅：`ridge-desktop --showcase` 打开（`--showcase=avatar-open`
//! 初始展开头像菜单，供截图检查）。展厅里用的全是桌面同一份组件
//! （`crate::components` 出口），不是另写的演示件；状态是展厅自己的
//! 本地信号，不读真实账号、不写任何文件。
//!
//! 对照原型：主壳/终端 pane（02/03）、Commune 浮窗（05）、设置（11）。

use std::rc::Rc;

use ridge_core::layout::HistoryMode;
use ridge_ui::tokens as tok;
use zgx::{compose::prelude::*, reactive::Signal};
use zgx_desktop::WindowBounds;

use crate::components;
use crate::panes::{UiTab, tok_rgb};
use crate::views::ThemeSlots;

fn section_label(title: &str) -> View {
    text(title.to_string())
        .text_size(tok::font::UI_SIZE_SM as f32)
        .text_color(rgb(tok_rgb(tok::color::FG_MUTED)))
}

fn boxed(content: View) -> View {
    div()
        .border(1.)
        .border_color(rgb(tok_rgb(tok::color::BORDER_DEFAULT)))
        .rounded(tok::radius::LG as f32)
        .bg(rgb(tok_rgb(tok::color::BG_PANEL)))
        .overflow_hidden()
        .child(content)
}

/// 展厅根视图。`window_bounds` 给浮窗算宽度（和桌面同一信号）。
pub fn showcase_view(window_bounds: Signal<WindowBounds>, avatar_open: bool) -> View {
    component(move |cx| {
        // 1) 头像登录菜单：未登录真实状态（小螃蟹 + 未登录）。
        // 菜单的 open 信号初始 true 不会展开（没有打开动作），
        // avatar-open 模式下挂载后延时置 true，模拟真实点击打开。
        let avatar_open_signal = cx.state(false);
        if avatar_open {
            let open = avatar_open_signal.clone();
            cx.tasks().spawn(async move {
                zgx::timer::sleep(std::time::Duration::from_millis(400)).await;
                open.set(true);
            });
        }
        let account = cx.state(components::account_view(None, None, false, "未登录"));
        let noop: Rc<dyn Fn()> = Rc::new(|| {});
        let avatar = components::avatar_menu(
            avatar_open_signal,
            account,
            noop.clone(),
            noop.clone(),
            noop.clone(),
            noop.clone(),
            noop,
        );

        // 2) TabBar：8 个长标题挤在 560 宽里，当前是最后一个——
        //    不换行、省略、当前 tab 完整可见。
        let tab_ids: Vec<String> = (1..=8)
            .map(|n| format!("very-long-workspace-file-name-{n}-for-truncation.rs"))
            .collect();
        let tabs = cx.state(tab_ids.iter().map(|id| UiTab::file(id.clone())).collect::<Vec<_>>());
        let selected = cx.state(tab_ids.last().cloned().unwrap_or_default());
        let tab_bar = components::tab_bar(
            tabs,
            selected,
            Rc::new(|_| {}),
            Rc::new(|_| {}),
            Rc::new(|_, _| {}),
            Rc::new(|_, _| {}),
            None,
        );

        // 3) 浮窗：Commune 面板浮在演示内容上，不挤布局。
        let member_tab = cx.state(true);
        let history_mode = cx.state(HistoryMode::GroupedByCwd);
        let empty_tabs = cx.state(Vec::<UiTab>::new());
        let panel_width = cx.state(280f32);
        let floating = components::floating_panel(
            crate::panels::commune_panel_view(
                member_tab,
                history_mode,
                empty_tabs.clone(),
                empty_tabs,
            ),
            panel_width,
            window_bounds.clone(),
        );
        let mut behind = column().w_full().h_full().p(tok::space::S5 as f32).gap(6.);
        for n in 1..=8 {
            behind = behind.child(
                text(format!("浮窗后面的内容第 {n} 行 · 开关浮窗时这里不重排 · 这一行写得足够长，浮窗盖住左边，右边仍然露出来"))
                    .text_size(tok::font::UI_SIZE_SM as f32)
                    .text_color(rgb(tok_rgb(tok::color::FG_FAINT))),
            );
        }
        let floating_demo =
            div().w_full().h_full().min_w(0.).min_h(0.).child(behind).child(floating);

        // 4) 双向滚动区：内容 720x520，视口约 380x240，横竖都能滚。
        let mut grid = column().w(720.).p(tok::space::S5 as f32).gap(6.);
        for n in 1..=24 {
            grid = grid.child(
                text(format!(
                    "双向滚动内容第 {n} 行 · 这一行故意写得很长很长很长，超出视口宽度后靠横滚看全，普通滚轮也能横滚"
                ))
                .text_size(tok::font::UI_SIZE_SM as f32)
                .text_color(rgb(tok_rgb(tok::color::FG_MUTED))),
            );
        }
        let scroll_demo = components::scroll_both(grid);

        // 5) 设置 pane：塞进 620 宽的框（内容最小宽 660），靠横滚看全。
        let settings = components::settings_pane(
            cx.state("13".to_string()),
            cx.state("2000".to_string()),
            cx.state(String::new()),
            cx.state(String::new()),
            cx.state(String::new()),
            ThemeSlots {
                active: cx.state("ridge-dark".to_string()),
                list: vec![("ridge-dark".to_string(), "Ridge Dark".to_string())],
                on_switch: Rc::new(|_| {}),
                note: String::new(),
            },
        );

        column()
            .w_full()
            .h_full()
            .min_w(0.)
            .min_h(0.)
            .p(tok::space::S6 as f32)
            .gap(tok::space::S5 as f32)
            .bg(rgb(tok_rgb(tok::color::BG_CANVAS)))
            .child(
                row()
                    .w_full()
                    .items_center()
                    .gap(tok::space::S5 as f32)
                    .child(
                        text("组件展厅")
                            .text_size(tok::font::UI_SIZE_XL as f32)
                            .text_color(rgb(tok_rgb(tok::color::FG_DEFAULT))),
                    )
                    .child(section_label(
                        "桌面同一份组件 · 对照原型 02/03 主壳、05 Commune、11 设置",
                    ))
                    .child(div().grow().min_w(0.))
                    .child(section_label("头像（未登录）"))
                    .child(avatar),
            )
            .child(section_label("TabBar：8 个长标题 / 560 宽，当前是最后一个"))
            .child(boxed(tab_bar).w(560.).shrink_0())
            .child(
                row()
                    .w_full()
                    .h(248.)
                    .shrink_0()
                    .gap(tok::space::S5 as f32)
                    .child(
                        column()
                            .grow()
                            .flex_basis(0.)
                            .min_w(0.)
                            .min_h(0.)
                            .gap(tok::space::S3 as f32)
                            .child(section_label("浮窗 layer：Commune 浮在内容上，不挤布局"))
                            .child(boxed(floating_demo).grow().min_h(0.)),
                    )
                    .child(
                        column()
                            .w(400.)
                            .shrink_0()
                            .min_h(0.)
                            .gap(tok::space::S3 as f32)
                            .child(section_label("双向滚动区：scroll + scroll_x + wheel_across"))
                            .child(boxed(scroll_demo).grow().min_h(0.)),
                    ),
            )
            .child(section_label("设置 pane：620 宽框内横滚（内容最小宽 660）"))
            .child(boxed(settings).w(620.).grow().min_h(0.))
    })
}
