# 交接文档 — Ridge Next Desktop（2025-12，M00 收尾与 UI 对齐阶段）

> 给后续接手的 agent。请先读 `AGENTS.md`、`docs/design/design-system.md`、`docs/design/product-ux.md`、`docs/roadmap/01-product-shell.md`，再读本文。

## 1. 当前状态（已落地）

- 技术栈：Rust workspace，桌面壳在 `apps/ridge-desktop`，token 源在 `crates/ridge-ui`。
  zgx 通过 path 依赖本地 checkout `D:\Coding\zgx`（`apps/ridge-desktop/Cargo.toml`），不是 release 依赖。
- SpecTree 治理：`specs/` 与 `changes/` 是唯一权威；`specs/` 禁止手改，只能通过 `.spectree/proposals/CHG-NNN.json` + `./stc.cmd apply CHG-NNN --confirm`。
- 已完成 CHG-029 ～ CHG-054（主题 token 桥接、无边框圆角窗口、终端颜色 token 化、键盘激活、焦点环（ridge 侧自建 `panes::focus_control`）、Win10 ConPTY 自动准备、UI kit `ui.rs`、tabstrip 对齐原型等）。
- **CHG-038..040 已完成（2026-12-26）**：主题 JSON（`APPDATA/RidgeNext/themes/*.json` 诚实加载/报错）、应用内自建命令面板（玻璃浮层 + 匹配高亮）、动效与全局滚动条。
  - 动效原语 `panes::Transition`（信号 + 16ms 任务 ticker，`motion.fast/base` + `ease_standard/ease_exit`，reduced-motion 实时取系统偏好）：Commune/Communion 面板与 remote 滑层双向渐变，命令面板仅入场（引擎 modal 无出口钩子）。
  - 滚动条：几何 `panes::scrollbar_style()`（8px、full 圆角、无轨道、平台无关）+ 颜色主题 token（`tok::scrollbar::THUMB/THUMB_ACTIVE/TRACK` 经 `register_ridge_theme` 注册）。**下一个队列项是 CHG-041（设置视图升级）**。
- 真窗口自动化脚本（均通过）：
  - `scripts/windows-ridge-desktop-smoke.ps1`（真实 PTY 往返 + `RIDGE_PTY_OK`）
  - `scripts/windows-ridge-visual-regression.ps1`（启动、截图、header 高度/luma、焦点环 accent 像素、Ctrl+Shift+P 打开设置）
- 事件/渲染要点：
  - 聚焦环：zgx `.focus()` 对普通容器不画环，因此应用在 `panes::focus_control` 自建焦点状态（`reactive_style` 2px accent outline）。
  - 主题：`main.rs::register_ridge_theme` 把 `ridge-ui` token 注册成 zgx 主题 `ridge-dark`；`themes.set_system_tokens` 覆盖内建 token。
  - 键盘：自定义控件统一走 `panes::key_activate`（Enter/Space）；命令面板快捷键 `Ctrl+Shift+P` 在 `EventPhase::Capture` 匹配。

## 2. 环境与工具注意点（重要）

- 宿主是 **Windows 10 (19045)**，`cmd /c ver` 输出本地化（`[版本 10.0.19045.x]`）；`conpty.rs::parse_build` 已支持本地化文本。
- Windows 正在运行的 `ridge-desktop.exe` 会独占 `target/debug/ridge-desktop.exe`，导致 `cargo build/test` 报 `os error 5 / 拒绝访问`。**改代码前先 `taskkill //F //IM ridge-desktop.exe`**。
- PowerShell 5.1 的坑：`Expand-Archive` 不支持 nupkg（用 `[System.IO.Compression.ZipFile]::ExtractToDirectory`）；`curl` 需临时 `$ErrorActionPreference='Continue'`；`Get-FileHash` 可能缺失（用 `.NET SHA256`）；`Start-Process` 重定向读 `ExitCode` 前要缓存 `$process.Handle` 并 `WaitForExit()`；抢前台用 `AttachThreadInput` 的 `ForceForeground`。
- **不要留临时脚本在仓库**（`*.tmp.js`、`conv.tmp.js` 之类的文件会触发 `POLICY_E_UNAUTHORIZED_DIFF` 阻止 `stc lock`）。截图也放 `%TEMP%` 或 `.tmpimg/` 并在 lock 前删除。
- 前台噪声的真实形态（2026-12-26 记录）：本机可能被其他应用（如 `D:\Douyin AR\orionkit.exe`，窗口名 Muse）**整段会话**占据前台，此时两条官方 RUNTIME 脚本也会间歇失败（SetForegroundWindow/AttachThreadInput 被拒），且 PostMessage 合成键盘对 zgx/winit 无效（依赖真实激活与异步键态）。遇此先确认前台所属进程，再决定重跑；不要为此改脚本断言。
- `stc.cmd` 的 node 探针偶发「另一个程序正在使用此文件」→ 直接重试即可（瞬时占用，非仓库问题）。
- `stc verify --run-tests` 的测试命令是 `cargo test --workspace`；`stc lock` 会检查当前 diff 是否在 lock 的 allowedPaths 内，新文件必须在节点 codeTargets 内（先改 proposal→apply 扩展节点，或把节点加进 change 的 `affects:`）。

## 3. 施工路线图（队列顺序）

`./stc.cmd next` 当前指向 **CHG-038**，之后依次：

| CHG | 内容 | 关键点 / 已知限制 |
|---|---|---|
| 038 | 主题系统二阶段：`APPDATA/RidgeNext/themes/*.json` 加载、设置切换、损坏/未知版本报告 | 复用 CHG-037 的 token→zgx 主题桥接；文件损坏要诚实报告原始字节（design-system §2） |
| 039 | 命令面板视觉规格 | 决定 D3=3A：不用 `zgx_components::command_palette`（无样式钩子），在 `main.rs`/新文件自建；中文 placeholder、radius 8、输入 28px、命中 `color.accent.subtle` |
| 040 | 动效与滚动条 | zgx 无 CSS transition/easing 接口 → 实现为：全局 reduced-motion 瞬时切换 + 信号驱动的面板过渡 + 全局 `ScrollbarStyle`（8px、`radius.full`、thumb `rgba(255,255,255,.16)`/hover `.28`、透明轨道） |
| 041 | 设置视图升级 | 左侧分区导航 + 右侧内容；28px range 控件；终端 16 色 swatch；scrollback 仍标注“待 zgx 接口，当前不生效”（D1） |
| 042 | 禁用态 `state.disabled` | token 已存在，接入控件；`scrollback` 这类待接口项使用 |
| 043 | 右键上下文菜单 | zgx `WindowContext::show_context_menu`；动作复用现有动作集（关闭/右分割/下分割/重命名） |
| 045 | 跨 pane 拖拽停靠 | 现有 tab 已有 `on_drag`/`on_drop` 重排，补齐跨 pane 停靠 + 预览辉光（design-system §3.7 例外） |
| 046 | 清理 `stc audit` 存量警告 | 21 MISSING_TEST + 19 UNCOVERED_FILE，补 test_targets / 文件归属 |

### 3.0 用户反馈队列（CHG-056..060，DRAFT 已提交待审）

| CHG | 内容 | 关键点 |
|---|---|---|
| 056 | tabstrip 换行修复 | 多 tab 仍出现第二行：`keyed(...)` 区域与 trailing 标题宽度约束，补 `nowrap`/横向裁剪 |
| 057 | 成员/历史单例视图 | 打开独立成员/历史 pane 后 Commune 面板对应页让位，关闭后恢复；禁止双实例 |
| 058 | pane resize | 分隔条拖拽/键盘 resize + 终端 PTY resize（行列同步重排） |
| 059 | OS 基础 header/窗口行为 | 无边框自绘缺少系统菜单/Snap Layouts/任务栏行为；选择补齐系统行为或恢复原生标题栏并记录决定 |
| 060 | 终端 shell 完整性与脚本执行 | PowerShell/cmd 完整交互、`.ps1`/`.cmd` 脚本执行、Ctrl+C、回显/宽字符、与 resize 联动 |

> 这些 CHG 为 DRAFT；下一个 agent 应先 `./stc.cmd next` 确认顺序（仍先做 038–046 队列，或按用户指令优先处理 056..060）。

### 3.1 UI 对齐原型的待办（可并入 039/041 或单独开 CHG）

对照原型 `D:\Coding\ridge-next-prototype\index.html` 与 `screenshots/02.png`，剩余未对齐项：

1. **split 分隔条**：原型为 `rgba(255,255,255,.09)` 的 2px 细线；zgx `SplitOptions` 无颜色参数，需查 zgx 主题 token 或提上游（`D:\Coding\zgx` 是本地 checkout，接口级小改动可接受）。
2. **header pill**：`◆`、`✦` 仍是字符字形，应换 `ui.rs` 的矢量图标（参考 `ICON_CHEVRON_DOWN` 的 24×24 无底色按钮做法）。
3. **tab hover 细节**：未选中 tab hover 变 `fg.default`；`✕` 目前仅选中 tab 显示（原型是 hover 或选中显示）——需要 hover 状态信号（可扩展 `focus_control` 暴露 hover 信号，zgx 有 `PointerEnter`/`PointerLeave`）。
4. **侧栏间距**：Commune/Communion 分组标题、空态行与原型 frame 的精确间距与圆角逐项核对。
5. 图标尺寸档位统一（12/13/14）与 1.5px stroke 的视觉微调。
6. `⌘⇧P` 键提示目前显示为 `⌘⇧P`（Windows 上应为 `Ctrl+Shift+P` 的语义——检查 chrome.rs 里的实现）。

## 4. 每次改动的标准流程

```bash
# 1) 建/改 change（新文件 changes/CHG-NNN.md，affects 写节点 id，Allowed paths 写文件）
./stc.cmd approve CHG-NNN
./stc.cmd lock CHG-NNN
# 2) 改代码（只能用 lock 的 allowedPaths 内的文件）
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace --all-targets
cargo test --workspace
./stc.cmd verify CHG-NNN --run-tests
/usr/bin/env powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/windows-ridge-visual-regression.ps1  # 视觉改动后
./stc.cmd complete
./stc.cmd next
```

- 证据分级：STATIC / UNIT / BUILD / RUNTIME / E2E / SOAK / RELEASE，验收表里必须写真实等级，别把 RUNTIME 断言降级成 warning（用户明确反对）。
- 任何 `stc verify` 失败都要先看完整输出（Windows 上 cargo 被独占时也会报 test failed）。

## 5. 已知坑 / 设计决策记录

- D1=1A：`scrollback` 设置项当前不生效，界面诚实标注；后续通过 zgx 接口（`TerminalOptions.scrollback`）补。
- D2=2A：动效不引入框架级动画，采用 reduced-motion 全局 + 信号驱动过渡。
- D3=3A：命令面板自建，不用 `zgx-components::command_palette`。
- D4=4A：主题分两阶段（037 桥接 / 038 JSON）。
- zgx 已知缺口：无 CSS transition/easing API；`TerminalOptions` 缺 `scrollback`/`font_family`；`.focus()` 变体对容器不生效；内建控件 focus 偏移 1px（设计 2px，已记录）。
