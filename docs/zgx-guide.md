# zgx 使用指南（Ridge 沉淀）

> 2026-12-31 系统学习后沉淀。zgx 是 zeronsh 的 Rust retained-mode GUI 框架，本地 `D:\Coding\zgx` HEAD `09144063f` 与上游 main 一致，版本 0.4.1（2026-12-21）。官网 https://zgx.zeron.sh/ ，GitHub https://github.com/zeronsh/zgx ，crates.io/docs.rs 同源。**第三方生态基本为零**：无社区组件库/插件，只有官方 crate 族；深度依赖等于单上游、无社区兜底。`zgx-dom` 未发布（publish=false），Web 端必须 git/checkout 依赖。API 1.0 前可破坏变更。
>
> 原则（zgx AGENTS.md）：**Fix zgx, not around it**——app 里发现的 bug 在引擎修并加测试，不要绕。先读 README，再读要碰的那篇 docs。

## 1. 总模型

- 入口 `use zgx::compose::prelude::*;`，桌面 `zgx_desktop::{Application, WindowOptions}`，`Application::new().window(...).run(|cx| cx.render(view))`。
- retained tree + 细粒度 signal：组件构造一次；构造期读 signal 不订阅，只有 `text_signal`/`reactive_style`/`switch/keyed` selector/`disabled_when` 等 tracked 回调订阅。等值写入不更新。不要重建整树刷新。
- `component(|cx|...)`：`cx.state` 本地状态、`cx.service::<T>()`、`cx.tasks()`、`cx.theme()`。跨卸载保留的状态放 service/model 按 key 索引。
- 调试：`ZGX_INSPECT=1` 布局检查器；`ZGX_LAYOUT_WARNINGS=1` 报塌陷/被 clip/百分比 indefinite。

## 2. 布局常识（Ridge 此前缺的）

- row/column 默认 cross 轴 stretch、flex-shrink=1（只让到 min-content）。固定侧栏/图标/关闭钮 `.shrink_0()`。
- **min 尺寸链**：能缩到 0 必须每一层 flex 祖先给 `.min_w(0.)`/`.min_h(0.)`（CSS min-width:0 对应物）。包 truncate 标签的盒子也要 min_w(0)。
- 可伸缩 pane：`.grow().flex_basis(0.).min_w(0.).min_h(0.)`。只写 grow() 时 basis=内容长，长内容挤压固定 header；header 另加 shrink_0。
- 长标题省略：label `.truncate().min_w(0.)` + 中间层 row/switch `.min_w(0.).grow()` + 关闭钮 shrink_0。
- 百分比 `.w_percent(50.)`=50%；只对 definite 父尺寸有效，scroll 内容轴 indefinite，h_full 回退内容高。
- border-box；焦点环用 border_over/outline 不占位。`absolute` 相对最近 relative 祖先，不是窗口 portal。`scale` 是合成变换，`zoom` 是真重布局。
- 主题语义 token `tok::BACKGROUND` 等；自有 token 先 declare 再用，未声明解析为空。

## 3. 滚动与 overflow（设置页横滚的正解）

- 没有 `overflow:auto` 样式；滚动是组件：`scroll(offset)` 竖、`scroll_x(offset)` 横（对标 overflow-x:auto）。`.overflow_hidden()` 只裁剪、不滚动、不出滚动条。
- scroll 无 definite 尺寸 = 视口等于内容、根本不滚。必须给 h/w、stretch 或 grow+flex_basis(0)+min_h(0)。
- 滚动条默认隐藏：`.scrollbar(true)`/`.scrollbar_style(...)` overlay 不占位。只能加 scroll/virtual list/text_area。
- `scroll_x` 只吃横向 delta；普通鼠标滚轮横滚必须 `.wheel_across()`。`.overscroll_contain()` 防串滚，`.follow_end(true)` 贴底。
- 双向滚动嵌套两层 scroll+scroll_x，内层给 definite 交叉尺寸。标题区要横滚必须包进 scroll_x 内，不能做兄弟节点。
- 大列表用 virtual_list 系列，不要 scroll 挂全部子级。

## 4. 菜单/浮层（头像菜单无反应的根因）

- `menu(label, open, anchor)`：**anchor 必须是裸 `button()`**（无 on_click）。row/div 无 listener 时 mount_press 直接返回，点了没反应。内容放进 button 里；tooltip 放链最后仍保留 menu button 语义。
- menu_item 激活先关菜单链恢复焦点再跑 on_click。`.placement()` 自动翻转 clamp；`.lazy()` 首次打开构建。
- `context_menu(|ev| vec![...])` 右键构建，空 vec 放行；工具栏式加 `.context_menu_below(true)`。
- `modal/popover` 都是模态 dialog（抢焦点、Esc/背景关）。**非模态浮窗不要用**：用 `.layer()`/`.top_layer()` 或 relative+absolute。Commune/Communion 浮窗属此类。
- tooltip 必须链尾；样式链在 tooltip 后作用于面板。

## 5. observe_size 与终端 fit

- `on_mount(|h| h.observe_size())` 得 Signal<(f32,f32)>，effect 必须 `handle.retain(effect)`。不要用观测尺寸反写自身尺寸（LayoutFeedbackError）。
- 终端跟随 pane：`.w_full().grow().flex_basis(0.).min_w(0.).min_h(0.)`，祖先链每层 min 0，observe_size 在 zgx-terminal 内部 fit。不要给终端固定 w/h。
- zgx-terminal fit：cols=floor((w-20)/cell_w)，rows=floor((h-12)/cell_h)，PAD 10/6，默认字号 13，measure 量 "0000000000"，cell 吸附整像素。Session::resize 同尺寸去抖，reflow+通知 ConPTY。
- 远程 PTY 写死 120x32 是 Ridge kernel 问题，与 zgx 无关，需补 resize 协议；远端尺寸读 TerminalState.columns/rows 同步，不要自己算。
- IME：隐藏 editor 在光标处组字，Windows TSF 默认，候选框定位光标；中文开箱可用，Ridge 不自理组字。焦点须在终端 editor，根节点 focus 会丢 IME。
- 远端流接入缺口：Session::replay/feed 是 doc(hidden) bench API；正式路径实现 `zgx::terminal::TerminalBackend` trait 或推动上游转正。

## 6. 套件清单

- **zgx-components**（`zgx_components::prelude::*`）：tabs（溢出滚动+末尾菜单、closable、拖拽重排、tabs_with keep 保活/on_tear_off 拖出成窗——终端 tab 首选）、select/select_live、combobox、toast（Toaster+toast_host，带 action）、command_palette（模糊过滤）、data_grid、tree、calendar/date_picker、segmented/stepper/disclosure/accordion。原语在 zgx::compose。
- **zgx-desktop**：窗口/菜单/对话框/剪贴板/IME/无障碍/wgpu(DX12)。feature `terminal` 自绘终端全平台，`ghostty` 仅 macOS。WindowOptions 含 titlebar/glass/min_size/frame_autosave；WindowContext 给 viewport Signal、windows.open 多窗口、dialogs。Windows 需 MSVC；无边框 Titlebar::Inset/Hidden；终端图片协议需自带 conpty.dll+OpenConsole.exe。
- **zgx-dom**：wasm DOM 后端，浏览器布局/滚动/IME 原生；new and partial，GPU 内容占位，终端可用性未验证，不要假设。
- **zgx-text**：cosmic-text 塑形/测量，CJK fallback 决定中文显示；一般不直接依赖。
- **zgx-script/Luau**：热重载脚本、ui.* 组件；插件每脚本独立 VM 但权限与主脚本平等，授权宿主自理。
- **zgx-module**：原生 cdylib 热加载，1.0 前 ABI 不稳定。
- 其余：zgx-gpu（wgpu 绘制）、zgx-3d、zgx-audio、zgx-video、zgx-fx、zgx-run（zgx new/test/run CLI）。

## 7. Ridge 开发规约（由此定）

1. 动 UI 前先查本指南 + zgx 对应 docs（layout/styling/composition/actions/application/dom/windows/plugins/modules），不凭 Web 经验猜。
2. 优先用现成件：tabs/toast/palette/select/scroll_x/menu(button anchor)/layer 浮窗；缺件先判断是 zgx bug（引擎修+测试）还是 Ridge 组合问题。
3. 每次布局改动过一遍：min_w/min_h 链、shrink_0、flex_basis(0)、definite 尺寸、truncate 链。
4. 中文字符串写入 PC 源码必须 base64 传输并回读校验，防字面 ??（2026-12-31 实踩 24 处）。
5. 升级 zgx 前看 changelog，API 可破坏；zgx-dom 走 checkout 锁定 commit。
