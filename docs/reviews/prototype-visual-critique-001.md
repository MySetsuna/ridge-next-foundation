# Ridge Next 原型视觉层级与材质评鉴（CHG-029）

状态：Revise 已实施，证据见文末。日期：2026-12-25。

范围：Ridge Next M01 产品画布的设计系统、静态交互原型及其 Rust token 镜像。仓库内权威定义为 `docs/design/design-system.md`；原型文件 `D:\Coding\ridge-next-prototype\index.html` 在仓库外，不进入 Git。本文不把原型运行结果冒充 Ridge 桌面应用 E2E。

## 1. 约束基线与四项裁决

约束来自已批准的 `L2-PRODUCT-DESIGN-001` 与 CHG-016 / CHG-019 / CHG-029：

- 保留玻璃语言，但玻璃只用于 header、浮层、菜单、命令面板与 composer；终端保持深半透 `.92` 和可读优先。
- 保留 CHG-019 的无直角、无通铺分割线、底色分层、radius 4/8/12/16 与 pane header 28px。
- 终端字体族与字号是用户设置，不用 UI 字阶替代；CJK、代码和 ANSI 内容必须可读。
- M01 维持单密度：控件 28px、行高 30px；产品画布间距只取 2/4/6/8/12/16/24/32px。
- 一个规则只在权威正文定义一次，报告引用而不另造 token。

本次沿用并记录四项用户裁决：

1. 保留 CHG-016 的玻璃定版，只清理越界使用。
2. `docs/design/design-system.md` 是唯一视觉权威，报告和原型不是第二套规范。
3. 允许通过 CHG-029 修正对比度 token 值，并同步 Rust 镜像与 WCAG 单测。
4. 修改只覆盖产品画布内视觉规范；演示壳、stagebar、notes、spec 页与 splash 插画不改。

## 2. 五透镜结论

审阅对象是“终端工作台用户切换工作区、读取终端与 Agent 状态，并明确执行下一步”的日常界面。首先应看清当前工作区与任务状态，其次才是面板操作，装饰不参与第一层注意。

- **Intent**：主壳、终端、Commune / Communion 与 Remote 的目标一致，都是工作而不是营销展示。原型没有把说明页和操作页混成同一职责。
- **Hierarchy**：header 的工作区、活动 tab、终端内容和主操作形成稳定顺序；主操作改由 `color.accent.fill*` 承担，不再与链接、焦点色混用。
- **Restraint**：删除侧栏、Commune 面板与组列表的玻璃，去掉内部行、卡片、气泡的装饰性描边和阴影，让底色与留白承担分组。
- **Specificity**：工作区、真实终端输出、Commune 成员 / 历史、Communion 审定与 Remote 内核对象构成 Ridge 的产品语义，不是可任意换名的通用 SaaS 卡片页。
- **Craft**：旧 faint token 在四个背景上均低于 4.5:1，白字也不能直接套亮 accent；现已用实测对比度和自动化 DOM 探针约束字阶、间距、热区、焦点与溢出。

保留且不作重设计的内容：IA v3 导航、单行成员、组色平染、终端真实状态横幅、Remote 双 tab、原生无装饰的底部与滚动行为、启动过场的既有艺术方向。

## 3. 本次作废或替代的旧结论

以下说法不再成立，不能继续作为实现依据：

- “faint 文字略暗也能作为普通次级文本。”——旧值在四个产品背景上均未达到 4.5:1。
- “亮 `accent.default` 可以直接作为白字主按钮底色。”——主操作改用单独的 `accent.fill` 系列。
- “sidebar、pane 底、Commune 与组列表也应使用 backdrop blur。”——这些区域改为平底分层。
- “玻璃容器的 edge / inset 与阴影可以下沉到每个内部行和卡片。”——容器内部只保留底色分层。
- “原型已有 `assert-proto.js` 和 `.pre-chg029` 备份。”——核查时两者都不存在，本次已真实补齐。
- “画布看起来没有横向滚动，所以 tab 与标题没有溢出。”——旧主壳实际存在 12px 画布横向溢出，现已通过 DOM 尺寸断言修正。

## 4. 材质分层与使用规则

| 层级 | 表面与 token | 允许的处理 | 禁止的处理 |
|---|---|---|---|
| L0 应用底 | `color.bg.canvas` | 单一深色底 | 装饰渐变、mesh、光晕 |
| L1 普通层 | `bg.panel` / `bg.surface` / `bg.sunken` | 平底色、间距分组 | 用玻璃或阴影模拟层级 |
| L2 玻璃容器 | header、浮层、菜单、命令面板、composer；`material.surface.opacity` | blur、容器 edge / inset | 内部每个子项重复 edge / inset |
| L3 浮层 | 对话框、菜单、slide-over；`material.shadow` | 一个统一浮层阴影 | 多层阴影、内部卡片再次投影 |
| 内部平层 | 行、卡片、气泡 | 纯色 / 低比例平染、radius、留白 | 装饰性描边、渐变、阴影 |
| 终端特殊层 | `terminal.*`、`material.terminal.opacity` | 深半透 `.92`、用户字体 | 全玻璃、额外 edge / 阴影、光标 glow |

玻璃出现和消失仍使用 `motion.duration.fast/base`；reduced-motion 下瞬时完成但状态变化不消失。焦点环不被 blur 或容器裁切吞掉。

## 5. 对比度修正

对比值按 sRGB 相对亮度与 `(L1 + 0.05) / (L2 + 0.05)` 实际计算；Rust 单测使用同一公式并断言阈值。

| 配对 | 旧值 / 旧对比度 | 新值 / 新对比度 | 要求 |
|---|---|---|---|
| faint / canvas | `#6b7382` / 3.96:1 | `#838c9c` / **5.58:1** | 普通文字 ≥4.5:1 |
| faint / panel | `#6b7382` / 3.76:1 | `#838c9c` / **5.30:1** | ≥4.5:1 |
| faint / surface | `#6b7382` / 3.50:1 | `#838c9c` / **4.93:1** | ≥4.5:1 |
| faint / sunken | `#6b7382` / 4.07:1 | `#838c9c` / **5.74:1** | ≥4.5:1 |
| 白字 / accent fill | 不采用亮 `accent.default` | `#ffffff` on `#2f6ae0` / **4.93:1** | ≥4.5:1 |
| 白字 / fill hover | — | `#ffffff` on `#3a6fd8` / **4.72:1** | ≥4.5:1 |
| 白字 / fill active | — | `#ffffff` on `#2b63d9` / **5.40:1** | ≥4.5:1 |
| accent default / canvas | `#4f8cff` | **5.87:1** | focus / 链接 ≥3:1 |

`color.accent.default` 保留为 focus 环和链接色；主按钮、确认投递、发送等主操作使用 `accent.fill` 系列。状态色仍与文字或状态词成对出现，不单独用颜色表达结果。

## 6. 字阶、间距与命中区

- UI 字阶以 11/12/13/16px 为主，标题用字重与留白区分；pane 的 OSC·cwd 等宽标题允许 10–11px。终端 `12.5px` 等用户设置值不属于 UI 字阶越界。
- padding、margin、gap 只允许 0 和 2/4/6/8/12/16/24/32px；布局使用 `auto` 的推挤空间不属于散值。命令面板的 110px padding 已收敛为 `space.8`。
- 交互热区至少 24px，常规按钮与输入控件高度 28px。switch、菜单勾选、审定复选框保留较小的可见图形，但外层命中区已扩到 24px。
- 所有文本输入保留可见 label 或明确 title；`:focus-visible` 使用 2px 实线焦点环、2px offset。composer 使用容器 outline，不用 glow 代替焦点。
- tab 保持单行，标签使用独立 `.tlabel` 收缩并省略；关闭钮、状态点和标签不互相挤压。13 个产品画布均不得产生水平或垂直溢出。

## 7. 逐 frame 修改清单

| Frame | 本次修改规范 | 验收点 |
|---|---|---|
| ① 启动过场 | 不改插画与演示控制；白点修复规则继续有效 | 起笔前 stroke opacity 为 0，reduced-motion 语义保留 |
| ② 主壳 | header 保留玻璃；tab 标签可收缩；OSC·cwd 与 agent 徽标不挤出画布；窗口灯去 inset 阴影 | 画布溢出 0；tab 高 24、无横向溢出 |
| ③ 终端 pane | 终端无额外 edge / 阴影；光标去 glow；搜索与退出横幅保持真实状态 | 终端用户字号不受 UI 字阶审计干扰 |
| ④ 命令面板 | 浮层玻璃保留；110px padding 归到间距刻度；输入框 28px 高且有可见焦点 | 程序聚焦 input 时 outline 2px solid、offset 2px |
| ⑤ Commune 公社 | cpanel 平底；成员 / 组行无装饰阴影；cfoot 去 inset；发送与跳转热区达标 | 组色平染、单行成员、lead 钉底语义保留 |
| ⑤b Commune 双形态 | 独立 pane 沿用平底分层；消息、送达状态与 composer 无新增装饰 | 成员、历史、终端三 pane 不溢出 |
| ⑥ Communion 协作 | glist 平底；审定复选框热区 24px；主按钮使用 fill；目标消息宽 212px | 消息右对齐，rightDelta = 0；事件与表格无装饰阴影 |
| ⑦ 拖拽停靠 | 普通内容维持平层；停靠预览辉光按例外保留 | 玻璃 / 阴影白名单只命中浮层与停靠预览 |
| ⑧ 出站接入 | slide-over 是唯一右侧浮层；快速连接内部平底；分段控件字阶与高度归一 | 无内部嵌套玻璃；输入、连接与关闭热区达标 |
| ⑨ 入站被接管 | 内层大卡去玻璃改平底；双闸状态、QR、设备与连接信息不重排 | 两闸视觉独立；无状态点 glow；焦点可见 |
| ⑩ 设置 | 主题缩略图渐变按例外保留；range 控件 28px、字阶归 token | 终端设置与主题预览可用，无产品画布其它渐变 |
| ⑪ 工作区 | 下拉菜单保留浮层；重命名输入 28px；tab 标签省略 | 菜单行、关闭 / 切换操作热区达标 |
| ⑫ 玻璃材质 | spec 页本身不改；仅作为材质对照，不参与产品画布审计 | 对照文字仍以 design-system 为唯一权威 |

## 8. 状态与动效规范

- 空态、稀疏、错误、退出、运行中、不确定送达和 disabled 均必须保留文字状态；本原型不伪造真实服务数据。
- hover / selected 不互相替代，selected 有持久底色；焦点不能被 hover 或 blur 隐藏。
- 菜单与命令面板的进入只说明空间层级，时长取既有 token；不为本次整改增加装饰动画。
- `prefers-reduced-motion: reduce` 下取消动画延迟与持续时间，状态仍切换。splash 是 Non-goals 中的既有动效例外。
- 本报告的 DOM 探针与截图只证明原型运行；真实 Ridge 窗口、IME、PTY、Remote 与可访问性仍需各自的 RUNTIME / E2E 证据。

## 9. 验收清单

- [x] `color.fg.faint = #838c9c`；新增 fill / fill-hover / fill-active token。
- [x] faint 对四个背景均 ≥4.5:1；白字对三个 fill 均 ≥4.5:1；accent default 对 canvas ≥3:1。
- [x] `ridge-ui::tokens` 同步常量与 WCAG 单测；workspace 测试通过。
- [x] 权威正文删除当前 material 规则中的 Dock，并写清玻璃 / 内部平层 / 浮层 / 终端边界。
- [x] 原型备份 `index.html.pre-chg029` 真实存在。
- [x] 产品画布无非白名单线性 / 径向渐变、无未授权阴影与 backdrop filter。
- [x] 产品画布字阶与显式间距命中审计通过，热区 ≥24px，常规控件 28px。
- [x] `.meavatar` 与消息 `.msg.me` / `.mm.me` 不再发生头像样式冲突。
- [x] 13 个画布横纵溢出均为 0；所有可见 tab 高 24、overflowX = false。
- [x] Communion 目标消息宽 212px、rightDelta = 0；命令面板输入焦点可见。
- [x] 13 帧 Chrome 截图真实生成，断言脚本退出码 0。

## 10. CHG 待办、范围排除与四类例外

后续另案，不在 CHG-029 内顺手修改：

- `apps/ridge-desktop/src/chrome.rs`、`remote.rs` 等实现层仍有 raw 颜色和间距散值，应另立 CHG 消费统一 token。
- design-system 的历史说明中仍有 CHG-019 的 Dock 提及；本次只清理 §1.11 的现行材质规则，历史表述需单独收敛。
- `specs/l2-review-001.md` 的 Acceptance 标题存在缺换行的格式问题，应通过 SpecTree 流程修复，不手改权威 spec。
- 固定 1220×724 原型未据此宣称 375px 响应式或跨平台验收；真实应用需另测。

明确例外：

1. **主题预览缩略图**：其渐变用于展示主题，不作为产品背景装饰。
2. **组色数据色**：成员、组簇与共享设备可使用低比例组色 / 数据色，但必须平染、无渐变无描边。
3. **终端 ANSI**：完整 16 色、用户终端字体与字号不按普通 UI 字阶机械替换。
4. **停靠预览辉光**：仅 §3.7 拖拽停靠预览允许，不能扩散到普通面板与状态点。

此外，演示壳、stagebar、notes、spec 页与 splash 插画按已批准 Non-goals 不改。

## 11. 证据附录

### STATIC

- 权威输入：`changes/CHG-029.md`、`.spectree/proposals/CHG-029.json`、`specs/l2-product-design-001.md`、`docs/design/design-system.md`。
- 原型与备份：`D:\Coding\ridge-next-prototype\index.html`、`D:\Coding\ridge-next-prototype\index.html.pre-chg029`。
- 断言脚本：`D:\Coding\ridge-next-prototype\assert-proto.js`。

### UNIT

- `cargo test -p ridge-ui`：3 passed，包含 `semantic_colors_meet_wcag_contrast`。
- `cargo fmt --all -- --check`：通过；stable rustfmt 对仓库既有 nightly-only 配置输出忽略警告。
- `cargo clippy --workspace --all-targets -- -D warnings`：通过。
- `cargo check --workspace --all-targets`：通过。
- `cargo test --workspace`：47 passed，0 failed；另有仓库既有 unused workspace dependency 与 zgx-resvg deprecated 警告。
- `.\stc.cmd validate`：`VALID`；`.\stc.cmd audit`：`VALID`，仅保留既有 WARNING，无 ERROR。
- `.\stc.cmd verify CHG-029 --run-tests`：`VALID`，trace coverage 100%，tests PASS。

### RUNTIME（仅原型）

执行：

```powershell
& 'D:\nvm\v22.24.0\node.exe' 'D:\Coding\ridge-next-prototype\assert-proto.js'
```

结果：Chrome headless，1440×900，13 帧；静态 token 检查全部通过，DOM 审计 `failures: []`，进程退出码 0。

- 详细结果：`D:\Coding\ridge-next-prototype\audit-results.json`
- 截图集：`D:\Coding\ridge-next-prototype\screenshots\01.png` 至 `13.png`
- 代表帧人工目视复核：`02.png` 主壳、`05.png` Commune、`07.png` Communion、`09.png` Remote 出站。

该证据不覆盖真实 Ridge 桌面应用的 E2E，也不替代 CHG-030 的终端运行时验证。
