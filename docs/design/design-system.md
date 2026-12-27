# Ridge Next 设计系统规范

批准状态与依据：`specs/l2-product-design-001`（CHG-010；`material.*` CHG-016；视觉语言与过场 CHG-019；对比度与材质分层 CHG-029）。批准不等于已实现；证据等级 STATIC。本文件是 token、主题与组件视觉规格的**唯一定义处**；产品行为与交互语义见 [`product-ux.md`](product-ux.md)，规范性不变量见 `specs/l2-product-design-001.md`。

## 0. 原则

- Ridge 拥有产品级 token；功能视图中禁止硬编码样式值。
- 键盘行为与无障碍是一等公民（基线见 `product-ux.md` §4.4）。
- 终端排版独立于 UI 排版（字号/字体族是用户设置，见 `product-ux.md` §4.3）。
- M01 单密度；密度档位是后续候选，不提前实现。
- Dock/tabs/split 抽象已由 M00.3 spike 验证，允许进入规范。
- **无直角（CHG-019）**：任何可见元素不得被边线裁出硬直角——容器内**禁用通铺分割线**（edge-to-edge 的 border-top/bottom/right）；分隔一律用**间距**或**底色分层**；确需线时只允许内缩短线（两端浮在 padding 内）。圆角刻度只取 `radius.*`，同级元素弧度一致。
- **简约不简单（CHG-019）**：行与卡片默认**无描边**（底色 + 圆角 + 留白分层）；徽章降级为纯文字/点；气泡无描边；宁可少放信息，字阶与留白承担层级。

## 1. Token 体系

### 1.1 命名规则

- 格式：`<group>.<role>[.<variant|state>]`，全小写、点分层级、**无品牌前缀**（旧 `--rg-*` 命名不沿用）。
- **语义优先**：按用途命名（`color.bg.surface`），不按色相命名（禁止 `gray.200` 之类）。
- 一个规则只在本文件定义一次；主题文件只提供值，不重新定义名字。
- token 分组：`color`（语义色）、`state`（交互态）、`terminal`（终端表面）、`space`、`radius`、`font`、`density`、`motion`、`focus`、`chrome`（壳尺寸常量）、`material`（玻璃材质，CHG-016 定版）。

### 1.2 color — 语义色（dark 基准值，主题可覆盖）

| token | 初始值 | 用途 |
|---|---|---|
| `color.bg.canvas` | `#0f1115` | 应用最底层背景 |
| `color.bg.panel` | `#14171d` | 侧栏 / 面板 |
| `color.bg.surface` | `#1a1e26` | 浮层、卡片、raised 表面 |
| `color.bg.sunken` | `#0b0d11` | 内嵌区：输入框、代码块 |
| `color.fg.default` | `#e6e9ef` | 主文本 |
| `color.fg.muted` | `#9aa3b2` | 次级文本 |
| `color.fg.faint` | `#838c9c` | 占位、禁用文本 |
| `color.fg.on-accent` | `#ffffff` | accent 底上的文本 |
| `color.border.default` | `#262b34` | 常规边框 |
| `color.border.strong` | `#39404d` | 强调边框 |
| `color.accent.default` | `#4f8cff` | focus 环与链接色 |
| `color.accent.hover` | `#6ba0ff` | focus / 链接悬停 |
| `color.accent.active` | `#3f78e8` | focus / 链接按下 |
| `color.accent.fill` | `#2f6ae0` | 主操作底色 |
| `color.accent.fill-hover` | `#3a6fd8` | 主操作悬停底色 |
| `color.accent.fill-active` | `#2b63d9` | 主操作按下底色 |
| `color.accent.subtle` | `#16233a` | 主色的低强度底 |
| `color.status.info.fg` / `.bg` | `#58a6ff` / `#102033` | 信息 |
| `color.status.success.fg` / `.bg` | `#3fb950` / `#10231a` | 成功 |
| `color.status.warning.fg` / `.bg` | `#d29922` / `#2a2110` | 警告 |
| `color.status.danger.fg` / `.bg` | `#f85149` / `#2a1214` | 危险 / 错误 |
| `color.overlay.scrim` | `rgba(0,0,0,0.55)` | 模态遮罩 |

`color.accent.fill` / `.fill-hover` / `.fill-active` 只用于主操作底色，白字对比度分别为 **4.93 / 4.72 / 5.40:1**；`color.accent.default` 保留为 focus 环与链接色。`color.fg.faint` 对 canvas / panel / surface / sunken 的对比度为 **5.58 / 5.30 / 4.93 / 5.74:1**（CHG-029）。

### 1.3 state — 交互态叠加（rgba）

| token | 初始值 |
|---|---|
| `state.hover` | `rgba(255,255,255,0.06)` |
| `state.active` | `rgba(255,255,255,0.10)` |
| `state.selected` | `rgba(79,140,255,0.18)` |
| `state.disabled` | `rgba(255,255,255,0.04)` |

### 1.4 terminal — 终端表面

| token | 初始值 |
|---|---|
| `terminal.bg` | `#0b0d11` |
| `terminal.fg` | `#d7dce4` |
| `terminal.cursor` | `#e6e9ef` |
| `terminal.cursor-text` | `#0b0d11` |
| `terminal.selection.bg` | `rgba(79,140,255,0.35)` |
| `terminal.scrollbar` | `#2a3140` |
| `terminal.scrollbar.hover` | `#3a4356` |
| `terminal.ansi.0` … `terminal.ansi.15` | 标准 16 色（0–7 标准色，8–15 亮色）；每主题必须给出全部 16 值 |

终端字体族/字号**不在此定义**——它们是 `product-ux.md` §4.3 的用户设置。

### 1.5 space / radius

| space | 值 | | radius | 值 |
|---|---|---|---|---|
| `space.1` | 2px | | `radius.sm` | 4px |
| `space.2` | 4px | | `radius.md` | 8px |
| `space.3` | 6px | | `radius.lg` | 12px |
| `space.4` | 8px | | `radius.xl` | 16px |
| `space.5` | 12px | | `radius.full` | 999px |
| `space.6` | 16px | | | |
| `space.7` | 24px | | | |
| `space.8` | 32px | | | |

> radius 刻度 4/8/12/16 为 CHG-019 定版（与原型一致）；所有散值半径一律归一到本表。

### 1.6 font

| token | 值 |
|---|---|
| `font.ui.family` | `"Segoe UI", "PingFang SC", "Noto Sans CJK SC", sans-serif` |
| `font.ui.size.xs / sm / md / lg / xl` | 11 / 12 / 13 / 16 / 20 px |
| `font.ui.weight.regular / medium / semibold` | 400 / 500 / 600 |
| `font.ui.line-height.tight / normal` | 1.2 / 1.45 |
| `font.code.family` | `"Cascadia Mono", "JetBrains Mono", Consolas, monospace` |
| `font.code.size` | 13px |
| `font.code.line-height` | 1.5 |

### 1.7 density（M01 单密度）

| token | 初始值 |
|---|---|
| `density.control.height` | 28px（按钮/输入控件） |
| `density.row.height` | 30px（列表行） |

### 1.8 motion

| token | 值 |
|---|---|
| `motion.duration.fast / base / slow` | 120 / 180 / 240 ms |
| `motion.easing.standard` | `cubic-bezier(0.2, 0, 0, 1)` |
| `motion.easing.exit` | `cubic-bezier(0.4, 0, 1, 1)` |
| `motion.reduced.duration` | 0 ms（系统 reduced-motion 开启时全部动效取此值） |

### 1.9 focus

| token | 值 |
|---|---|
| `focus.width` | 2px |
| `focus.offset` | 2px |
| `focus.color` | 默认取 `color.accent.default`，可被主题独立覆盖 |

### 1.10 chrome — 壳尺寸常量（CHG-019 修订）

| token | 初始值 | 说明 |
|---|---|---|
| `chrome.header.height` | 44px | 窗口 header（窗口控制 + 头像 + 工作区 tabs + pills + 状态） |
| `chrome.tab.height` | 28px | **pane header = tab 条**（悬浮圆角 tab 所在行；CHG-019 由 34px 降高） |
| `chrome.pane.header.height` | 28px | 与 `chrome.tab.height` 合一——pane 头即 tab 条 |
| `chrome.sidebar.width.default / min / max` | 260 / 180 / 480 px | 视图 pane（如 Files 视图）的默认/最小/最大宽；**非常驻侧栏**（IA v3） |

已废除（IA v3，CHG-019）：`chrome.rail.width`——左侧 Dock / rail 整体废除，无对应元素。

所有值都是 token 化初始值，实现可调整；调整只改本表，不允许在视图里写死。

### 1.11 material — 玻璃材质（定版，CHG-016）

| token | 初始值 | 用途 |
|---|---|---|
| `material.blur.sm` / `.md` / `.lg` | 8 / 20 / 40 px | sm：菜单 / composer；md：header / 浮层；lg：对话框 / 命令面板 |
| `material.surface.opacity` | 0.62 | chrome 玻璃底透明度 |
| `material.terminal.opacity` | 0.92 | 终端表面深半透（**可读优先**：CJK/代码对比度） |
| `material.tint` | `rgba(79,140,255,0.07)` | accent 透出色 |
| `material.edge` / `material.edge-strong` | `rgba(255,255,255,0.10)` / `rgba(255,255,255,0.22)` | 液态边缘 1px 揽边；浮层叠加 inset 顶缘高光 |
| `material.shadow` | `0 24px 70px rgba(0,0,0,0.5)` | 浮层投影 |

**使用边界（CHG-029 定版）**：玻璃只用于 header、浮层、菜单、命令面板与 composer（`backdrop-filter: blur() saturate(150%)` + 1px 边 + inset 高光）。玻璃的 edge / inset 只作用于容器表面；容器内部的行、卡片与气泡保持底色分层，**无描边、无渐变、无阴影**。浮层只使用一个 `material.shadow`。**终端表面 = 深半透 .92，不使用全玻璃，也不加 edge 或阴影**。玻璃出现/消失走 `motion.duration.fast/base`；`prefers-reduced-motion` 时瞬时；焦点环在玻璃面保持可见、不被 blur 吞掉。

## 2. 主题系统

### 2.1 格式（版本化 JSON）

```json
{
  "version": 1,
  "themes": [
    {
      "id": "ridge-dark",
      "label": "Ridge Dark",
      "type": "dark",
      "colors": { "color.bg.canvas": "#0f1115", "…": "全部 color/state/terminal token（含 terminal.ansi.0–15）" },
      "background": { "image": null, "opacity": 0 },
      "loader": { "primary": "#4f8cff", "secondary": "#14171d" }
    }
  ]
}
```

- `colors` 的 key **只能是 §1 定义的 token 名**（token 表是名字的唯一来源）；`type` ∈ `dark|light`；`background.image` 为 `null` 或图片路径/资源；`loader` 为首帧加载指示双色。
- 文件格式与旧 `ridge.theme` **不兼容、不导入**（数据零迁移，见 `product-ux.md` §9）。
- **落地位置（CHG-038）**：用户主题文件在 `%APPDATA%/RidgeNext/themes/*.json`，每个文件可含多个主题条目；目录缺失属正常首启（静默）。
- **诚实加载（CHG-038）**：损坏 / 未知版本的主题文件在状态行与设置视图中**可见报告**（文件名 + 原始字节数），不重写、不静默替换；`colors` 含未知 token 或缺少任一 `terminal.ansi.0–15` 的条目被拒绝并同样报告。
- **当前主题持久化（CHG-038）**：激活的主题 id 存 `settings.json` 的 `theme` 字段（缺省 = 内置 `ridge-dark`），启动时在首帧绘制前应用（承接 §2.2 防闪烁）。

### 2.2 能力（全量承接）

- **内置主题**：随应用打包、只读；首批实现应按新 token 手工重建旧产品 8 个调色板的语义等价版（endless-dark、boundless-light、dark、sand、grass、soil、wheat、starsky）——这是内容参考，不是格式导入。**M01 现状（CHG-038）**：内置仅 `ridge-dark`（design-system §1 dark 基准值的 token 级重建），8 调色板重建为后续候选，未排期。
- **自定义主题编辑器**：逐 token 取色（含完整 ANSI-16）、背景图 + 透明度、loader 双色、实时预览；自定义主题 id 前缀 `custom-`，存应用数据目录。
- **首帧防闪烁**：启动在首帧绘制前应用"最后激活主题"（由平台层记录），主题切换全程无闪白。
- **作用域隔离**：主题只写本应用；未来 Remote 端不得回写宿主主题。

### 2.3 实现绑定（CHG-037/038 落地）

zgx 是 retained-mode 原生 GUI，**没有 CSS 变量机制**；已核验并落地的绑定（`apps/ridge-desktop/src/main.rs`）：

- **注册**：每个主题（内置 `ridge-dark` + 每个有效用户主题条目）按 id 注册为一个 zgx `Theme`；design-system token → zgx theme token 的映射以 §1 dark 基准值为回退，用户主题只覆盖其 `colors` 给出的 token（`focus.ring` 继续由系统 token 覆盖指向 `color.accent.default`，CHG-037）。
- **切换**：设置视图切换即重注册目标主题并设为当前（zgx 内建控件——菜单、输入框、调色板——跟随），同时对所有活动终端会话重放 `terminal.*` 覆盖（终端颜色 = 主题 `terminal.*` token，未给出的槽位回退 design-system 基准）。
- **首帧时机**：启动时在首帧绘制前按 `settings.json` 的 `theme` 应用当前主题（§2.2 防闪烁）。
- **已知限制**：自绘视图（Files/Search/Settings 等）仍消费 `ridge-ui` 常量（§2.3 无 CSS 变量机制的约束），切换只驱动终端表面与 zgx 内建控件；自绘视图的运行时换肤是后续候选。

## 3. 排版

- UI 排版：`font.ui.*`；正文默认 `font.ui.size.md`（13px），辅助信息 `sm/xs`，标题 `lg/xl`。
- **字阶层级（CHG-019）**：同一屏至少三级可辨——小节标签 `xs`（11px、600、字距 .14em、muted）/ 卡片与行标题 `sm`（12–13px、600）/ 正文 `sm–md`、注释 `xs`（faint）。禁止满屏同号同重；层级优先用字阶与留白承担，不靠边框堆叠。
- 代码排版：`font.code.*`（编辑器与命令输出）；pane header 的 OSC·cwd 标题行用 code 族缩至 10–11px。
- **终端排版独立**：终端字体族/字号由用户设置驱动（`product-ux.md` §4.3），不走 `font.ui/code`。

## 4. 密度

M01 单密度：控件高度 `density.control.height`、列表行 `density.row.height`。多密度档位（紧凑/宽松）是后续候选，未批准前不实现。

## 5. 动效

- 时长只取 `motion.duration.*`，缓动只取 `motion.easing.*`；禁止视图内自定义魔数时长。
- 系统 reduced-motion 开启时全部动效取 `motion.reduced.duration`（0ms，瞬时完成，不省略状态变化本身）。

### 5.1 启动过场（loader，CHG-019 定版）

- **总时长 ~1.45s 进主壳**（提速×2 后的定版值）；笔画与山体**同步起笔**（~190/175ms），单笔 70ms，核心字标 ~0.8s 写完。
- **字标 = 艺术签名体逐笔绘制**（19 笔：斜切、跳动基线、R 花缀、t 飞尾、装饰花线），**单色 `#e9edf4`**、不花哨。
- 画面构成（定版构图）：仪表环 + 三层山体 + 标尺 + 提示符与光标 + 签名字标；**清残留点位**（无四角刻度、无内圈点线、无标尺中点）。
- **白点修复**：全部笔画 `opacity:0` 基态 + 绘制关键帧补 opacity——`stroke-linecap: round` 圆头越界在起笔前整体不可见。
- loader 双色仍由主题 `loader.primary / secondary` 提供（§2.1）；reduced-motion 下全程瞬时。

## 6. 焦点可见性

- 一切可交互控件必须有可见焦点指示：`focus.width` 环 + `focus.offset`，颜色 `focus.color`。
- 焦点环不得被裁剪（容器预留 offset 空间）；与 `product-ux.md` §3.4 焦点契约配套——键盘用户在任何焦点域都能看见当前位置。

## 7. 组件族视觉规格

以下组件族与 `product-ux.md` 的行为语义一一对应；此处只定视觉与尺寸，行为不在本节重复定义。

1. **app chrome**：header（内容与命令布局见 product-ux §3.1），高度 `chrome.header.height`，从左到右 = 窗口控制（贴左上角）、**账号头像**（24px 圆形人形 glyph + 右下绿色登录状态点；弹窗菜单与共享 menu 同款：登录态行 / 远程 · 接入▸ / 远程 · 被接入▸ / 设置 `Ctrl+,` / 退出登录[danger]）、**工作区 tabs**（当前项高亮 + ▾ 折叠下拉，行内含就地重命名输入态）、**agent pill 组（`Commune ▾` / `Communion ▾`：下拉菜单 + 注意力状态点，仅指示不抢焦点）**、状态区、`⌘⇧P` 提示、系统拖拽区；原生菜单为渐进增强。
2. **视图 / tabs / split（CHG-019）**：Dock 已废除（product-ux §3.2）；**tab = 悬浮圆角胶囊**（`radius.md`、上下留 margin、**无分隔线、无激活下划线**——激活态 = `state.selected` 底色胶囊；关闭钮 / 注意力点为规定状态）；tab 条高 `chrome.tab.height`（28px）；**pane header 右侧 = 活动终端标题行**（OSC 标题、无则前台进程名 · 缩略 cwd，code 族 10–11px，省略号收尾）+ **agent 运行中徽标**（绿脉冲点 + `agent` 胶囊）；**窄屏 ≤1180px 标题行只留 osc 或 cwd 其一**（有真 OSC 留 osc；无则进程名让位、cwd 顶上）；split 分隔热区 `space.3`、视觉宽 `space.1`。
3. **终端表面 / 搜索 / 右键菜单**：表面色 `terminal.*`；pane 内搜索条用 `color.bg.sunken` + `color.border.default`；退出/错误横幅用 `color.status.*`；**右键菜单统一规格（CHG-019）**：共享 `.wsmenu` = `radius.lg` 玻璃底 + 6px 内边距，标题行 `.wt`（xs / faint / 字距 .14em），动作行 `.wi`（`radius.md` hover 底）+ 右置提示 `.d`（xs / faint），分组用**内缩 1px `.wsep` 线**（两端不碰壁，或直接用间距），危险项 `.wi.danger` = `color.status.danger`，触发方式写在容器 `title`（hover 可见、不占画面）；**通铺分割线禁用**（§0）。
4. **通信 transcript / composer / 内联事件**（成员卡片与 Communion 共用组件，行为见 product-ux §5–§6）：消息气泡 = **无描边**、`radius.md` 圆角底色块（我方消息 = accent 低强度底，对侧 = `color.bg.surface`）；时序事件卡 = 平底圆角彩色 `radius.md`（**无左色条**，色彩只在低比例底与标签文字）；tool call 为可折叠行；审批按钮组用 `color.status.*`；composer 多行输入用 `color.bg.sunken`；送达状态行（已投递/已写入/不确定）必须与正文有视觉区分（`color.status.info` / `color.fg.muted` / `color.status.warning`）；**成员卡片**（折叠 = **单行**：头像/名字/能力档位/运行状态——档位与状态是纯文字与点、**无描边徽章**；展开 = 底色加深 + 卡内消息区有界滚动 + composer + 定位）与 **Communion 组列表/事件流双层**（组行 = **组色圆点** + 圆角底色行，选中只用 `state.selected` 底色、**无左侧亮色条**；组状态摘要用 `color.status.*`）同属本族；**组簇** = 组色圆点簇头 + 组色平染（低比例纯色、无渐变无边框）。
5. **共享控件**：button（主=`color.accent.fill`、次=border、危险=danger；高 `density.control.height`）、input、menu（统一规格见第 3 条）、modal（`color.overlay.scrim` + 焦点陷阱）、toast、**分段控件 seg**（三态切换 / 面板双 tab 共用：`radius.md` 容器 + `radius.sm` 内键，激活 = accent 低强度底）、**全局滚动条**（8px 细、`radius.full` thumb `rgba(255,255,255,.16)`、hover `.28`、透明轨道）、命令面板（模糊匹配高亮用 `color.accent.subtle`/`color.accent`）。
6. **无障碍**：所有族遵守 §6 焦点可见性；对比度约束以 `color.fg.*` 对 `color.bg.*` 的 WCAG AA 为目标写入实现验收。

## 8. 待核验假设

- zgx 主题/样式绑定机制（§2.3）：**已核验（CHG-021）**——zgx 提供 `Themed<T>` / `theme_scope` 与 `Into<Themed<Color>>` 绑定，token 常量直接喂 `rgb()/rgba()`；M01 单主题（dark 基准）走常量路径，主题切换沿 theme 系统。
- zgx 原生菜单能力（product-ux §3.1）：**已核验（CHG-021）——能力具备**：`Application::set_menus(Vec<AppMenu>)` 应用菜单栏 + `show_context_menu` 右键菜单；按"渐进增强"原则后置采用（命令面板与共享 `menu` 组件是正式路径）。
- 屏幕阅读器端到端验证：M01 按实测证据定级，不在本规范承诺。
- zgx 背景模糊（backdrop blur / saturate）渲染能力：**已核验（CHG-021）**——`.backdrop_blur()` 可用，scene/video 层有 backdrop 测试与基准；`material.*` 使用边界已定版（§1.11）。
