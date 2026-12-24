# Ridge Next 设计系统规范

批准状态与依据：`specs/l2-product-design-001`（CHG-010）。批准不等于已实现；证据等级 STATIC。本文件是 token、主题与组件视觉规格的**唯一定义处**；产品行为与交互语义见 [`product-ux.md`](product-ux.md)，规范性不变量见 `specs/l2-product-design-001.md`。

## 0. 原则

- Ridge 拥有产品级 token；功能视图中禁止硬编码样式值。
- 键盘行为与无障碍是一等公民（基线见 `product-ux.md` §4.4）。
- 终端排版独立于 UI 排版（字号/字体族是用户设置，见 `product-ux.md` §4.3）。
- M01 单密度；密度档位是后续候选，不提前实现。
- Dock/tabs/split 抽象已由 M00.3 spike 验证，允许进入规范。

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
| `color.fg.faint` | `#6b7382` | 占位、禁用文本 |
| `color.fg.on-accent` | `#ffffff` | accent 底上的文本 |
| `color.border.default` | `#262b34` | 常规边框 |
| `color.border.strong` | `#39404d` | 强调边框 |
| `color.accent.default` | `#4f8cff` | 主色 |
| `color.accent.hover` | `#6ba0ff` | 主色悬停 |
| `color.accent.active` | `#3f78e8` | 主色按下 |
| `color.accent.subtle` | `#16233a` | 主色的低强度底 |
| `color.status.info.fg` / `.bg` | `#58a6ff` / `#102033` | 信息 |
| `color.status.success.fg` / `.bg` | `#3fb950` / `#10231a` | 成功 |
| `color.status.warning.fg` / `.bg` | `#d29922` / `#2a2110` | 警告 |
| `color.status.danger.fg` / `.bg` | `#f85149` / `#2a1214` | 危险 / 错误 |
| `color.overlay.scrim` | `rgba(0,0,0,0.55)` | 模态遮罩 |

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
| `space.1` | 2px | | `radius.sm` | 3px |
| `space.2` | 4px | | `radius.md` | 6px |
| `space.3` | 6px | | `radius.lg` | 10px |
| `space.4` | 8px | | `radius.xl` | 14px |
| `space.5` | 12px | | `radius.full` | 999px |
| `space.6` | 16px | | | |
| `space.7` | 24px | | | |
| `space.8` | 32px | | | |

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

### 1.10 chrome — 壳尺寸常量（初始值）

| token | 初始值 | 说明 |
|---|---|---|
| `chrome.header.height` | 44px | 沿用旧产品初始值 |
| `chrome.rail.width` | 52px | Dock 图标栏，沿用旧产品初始值 |
| `chrome.sidebar.width.default / min / max` | 260 / 180 / 480 px | |
| `chrome.tab.height` | 34px | leaf 视图栈 tab 条（新定初始值） |
| `chrome.pane.header.height` | 9px | pane 标题条，沿用旧产品初始值 |

所有值都是 token 化初始值，实现可调整；调整只改本表，不允许在视图里写死。

### 1.11 material — 玻璃材质（定版，CHG-016）

| token | 初始值 | 用途 |
|---|---|---|
| `material.blur.sm` / `.md` / `.lg` | 8 / 20 / 40 px | sm：sidebar、pane 底；md：header/Dock/浮层；lg：对话框/命令面板 |
| `material.surface.opacity` | 0.62 | chrome 玻璃底透明度 |
| `material.terminal.opacity` | 0.92 | 终端表面深半透（**可读优先**：CJK/代码对比度） |
| `material.tint` | `rgba(79,140,255,0.07)` | accent 透出色 |
| `material.edge` / `material.edge-strong` | `rgba(255,255,255,0.10)` / `rgba(255,255,255,0.22)` | 液态边缘 1px 揽边；浮层叠加 inset 顶缘高光 |
| `material.shadow` | `0 24px 70px rgba(0,0,0,0.5)` | 浮层投影 |

**使用边界（定版）**：header、Dock、浮层、命令面板、composer 用玻璃（`backdrop-filter: blur() saturate(150%)` + 1px 边 + inset 高光）；**终端表面 = 深半透 .92，不做全玻璃**。玻璃出现/消失走 `motion.duration.fast/base`；`prefers-reduced-motion` 时瞬时；焦点环在玻璃面保持可见、不被 blur 吞掉。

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

### 2.2 能力（全量承接）

- **内置主题**：随应用打包、只读；首批实现应按新 token 手工重建旧产品 8 个调色板的语义等价版（endless-dark、boundless-light、dark、sand、grass、soil、wheat、starsky）——这是内容参考，不是格式导入。
- **自定义主题编辑器**：逐 token 取色（含完整 ANSI-16）、背景图 + 透明度、loader 双色、实时预览；自定义主题 id 前缀 `custom-`，存应用数据目录。
- **首帧防闪烁**：启动在首帧绘制前应用"最后激活主题"（由平台层记录），主题切换全程无闪白。
- **作用域隔离**：主题只写本应用；未来 Remote 端不得回写宿主主题。

### 2.3 实现绑定（假设）

zgx 是 retained-mode 原生 GUI，**没有 CSS 变量机制**；token/主题如何绑定到 zgx 的样式系统（主题结构、运行时切换、首帧时机）**待核验 zgx 能力后实现**，见 §8。本规范只固定名字、值与行为，不固定绑定机制。

## 3. 排版

- UI 排版：`font.ui.*`；正文默认 `font.ui.size.md`（13px），辅助信息 `sm/xs`，标题 `lg/xl`。
- 代码排版：`font.code.*`（编辑器与命令输出）。
- **终端排版独立**：终端字体族/字号由用户设置驱动（`product-ux.md` §4.3），不走 `font.ui/code`。

## 4. 密度

M01 单密度：控件高度 `density.control.height`、列表行 `density.row.height`。多密度档位（紧凑/宽松）是后续候选，未批准前不实现。

## 5. 动效

- 时长只取 `motion.duration.*`，缓动只取 `motion.easing.*`；禁止视图内自定义魔数时长。
- 系统 reduced-motion 开启时全部动效取 `motion.reduced.duration`（0ms，瞬时完成，不省略状态变化本身）。

## 6. 焦点可见性

- 一切可交互控件必须有可见焦点指示：`focus.width` 环 + `focus.offset`，颜色 `focus.color`。
- 焦点环不得被裁剪（容器预留 offset 空间）；与 `product-ux.md` §3.4 焦点契约配套——键盘用户在任何焦点域都能看见当前位置。

## 7. 组件族视觉规格

以下组件族与 `product-ux.md` 的行为语义一一对应；此处只定视觉与尺寸，行为不在本节重复定义。

1. **app chrome**：窄 header（内容与命令布局见 product-ux §3.1），高度 `chrome.header.height`，含窗口控制、工作区名/状态、**agent pill 组（`Commune ▾` / `Communion ▾`：下拉菜单 + 注意力状态点，仅指示不抢焦点）**、系统拖拽区；原生菜单为渐进增强。
2. **workspace Dock / 面板 / tabs / split**：Dock 图标栏宽 `chrome.rail.width`，选中态用 `state.selected` + `color.accent` 指示；面板行高 `density.row.height`；tab 条高 `chrome.tab.height`，激活/悬停/关闭钮/注意力点为规定状态；split 分隔线热区 `space.3`、视觉宽 `space.1`。
3. **终端表面 / 搜索 / 右键菜单**：表面色 `terminal.*`；pane 内搜索条用 `color.bg.sunken` + `color.border.default`；右键菜单走共享 menu 组件；退出/错误横幅用 `color.status.*`。
4. **通信 transcript / composer / 内联事件**（成员卡片与 Communion 共用组件，行为见 product-ux §5–§6）：消息气泡与分隔用 `color.bg.surface`/`space` 系列；tool call 为可折叠行；审批按钮组用 `color.status.*`；composer 多行输入用 `color.bg.sunken`；送达状态行（已投递/已写入/不确定）必须与正文有视觉区分（`color.status.info` / `color.fg.muted` / `color.status.warning`）；**成员手风琴卡片**（折叠=名字/位置/最新消息/快发框四要素）与 **Communion 组列表/事件流双层**（组状态徽标用 `color.status.*`，选中组用 `state.selected`）同属本族。
5. **共享控件**：button（主=accent、次=border、危险=danger；高 `density.control.height`）、input、menu（`radius.md` + 阴影）、modal（`color.overlay.scrim` + 焦点陷阱）、toast、命令面板（模糊匹配高亮用 `color.accent.subtle`/`color.accent`）。
6. **无障碍**：所有族遵守 §6 焦点可见性；对比度约束以 `color.fg.*` 对 `color.bg.*` 的 WCAG AA 为目标写入实现验收。

## 8. 待核验假设

- zgx 主题/样式绑定机制（§2.3）：影响实现方式，不影响本规范的 token 定义。
- zgx 原生菜单能力（product-ux §3.1）：影响"原生菜单渐进增强"是否可做。
- 屏幕阅读器端到端验证：M01 按实测证据定级，不在本规范承诺。
- zgx 背景模糊（backdrop blur / saturate）渲染能力：影响 `material.blur` 的实现路径；`material.*` token 与使用边界已定版（§1.11），绑定机制待核验。
