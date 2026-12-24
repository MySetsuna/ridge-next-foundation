# Ridge Next 产品与交互设计

批准状态与依据：`specs/l2-product-design-001`（CHG-010，增补 CHG-015/016）。批准不等于已实现；证据等级 **STATIC（文档审阅）**。规范性不变量清单的唯一定义在 `specs/l2-product-design-001.md`（本文引用，不重复罗列）；token 与组件视觉规格的唯一定义在 [`design-system.md`](design-system.md)。

## 1. 目标、范围与不做什么

**定位**：原生、内核权威的终端工作区；agent 是一等公民但永不越权。

**核心循环**：恢复工作区 → 终端/编辑 → 运行 shell/TUI/agent → 经 chat/Communion 与 agent 协作 → 状态持久、可恢复、可回放。

**范围**：M01 起的产品壳与后续各域（终端 M02、通信 M03）的设计基线；涵盖 D0–D8、Commune 会话生命周期（E/R 轮）、Claude Agent Teams 三档，以及单例面板/编组/lead/玻璃材质定版（CHG-016）。

**不做什么**（权威清单见 spec 不变量）：不做工作流设计器、Staff Tabs、看板、独立任务页、通用 Agent Runtime；Ridge 不是 Agent Runtime；单 ACP chat 与显式 Communion 是不同对象；UI 不拥有 PTY/Remote/运行时身份；不做任何旧数据迁移。

## 2. 对象模型与信息架构

### 2.1 对象清单

| 对象 | 持久性 | 说明 |
|---|---|---|
| 自动布局 Layout | 持久（版本化 JSON） | 启动恢复的默认布局；格式与语义见 §3.6 |
| 命名工作区 | 持久（新文件格式） | 显式保存/打开/最近列表；命令式入口，无常驻标签条；**不迁移 `.ridge`** |
| Pane（leaf） | 布局的一部分 | split 树叶子；持有**统一视图栈**（§3.3） |
| Tab | 布局的一部分 | 视图栈条目：终端会话 / 文件 / 聊天 / Communion 四类内容 |
| AgentSessionRecord | 持久（kernel 单一权威 registry，§7） | agent 会话生命周期的唯一事实源 |
| 单例面板视图状态 | 持久（各工作区 LayoutState） | Commune/Communion 面板的停靠位置、显示与否、Communion 选中组、历史三态——**只是版面属性** |
| Communion 会话 | 持久，**per-group**（全局） | 会话属于组、不属于工作区；数据一份、跨工作区共享 |
| 编组 Group | 持久（registry，全局） | 成员一对多入组；组是 lead 与下发的单位 |
| Lead | 组内角色 | 编组瞬间隐形产生、不可为空、可显式改选（§7.7） |
| 设置 Settings | 持久（单一配置源） | 收敛旧版散落 localStorage 的格局 |
| Tab 草稿 | 会话级，不持久 | 输入中的未发送内容 |
| 终端会话恢复 / ACP transcript | 归内核 / M03 | UI 纯投影，不自持 |

**三层分离（定版）**：

```text
① 面板视图状态 = per-workspace：面板放哪/显示与否/选中哪个组/历史三态 —— 记入该工作区 LayoutState
② Communion 会话 = per-group：会话归组不归工作区；一个工作区可同时观察多个组，切组只是切视图
③ 全局数据 = 一份跨工作区：registry（成员/历史/编组/lead）、per-member 会话、每组 Communion 会话
```

### 2.2 顶层工作区模型

单自动布局 + 显式命名工作区。启动恢复上次布局；保存/打开/最近是菜单与命令面板里的命令，**不设常驻 workspace 标签条**（旧 clutter 教训）。新文件格式，不与 `.ridge` 兼容。

**每个工作区 = 独立版面 + 独立的终端 pane 集合**。终端 pane 可跨工作区移动：右键"移动到工作区 ▸"或把 tab 拖到 header 的工作区入口——移动 = **kernel 改绑进程归属**，UI 只发起（不变量 1）；原工作区布局不残留该 pane，移动不杀进程。

### 2.3 导航结构

```text
窄 header：窗口控制 + 工作区名/状态 + [Commune ▾] [Communion ▾]（agent 视图唯一入口，§3.9）
           + 状态区 + 命令面板提示
左侧 Dock（最小集）：Files / Search / Settings —— 永不放 agent 入口（§3.2）
主区：split 树，leaf 内统一视图栈；默认左列可承载单例面板（§3.7）
```

## 3. 壳与布局交互

### 3.1 顶部 chrome

窄 header（`chrome.header.height`）只放：窗口控制、工作区名/状态、**agent pill 组（§3.9）**、状态区、系统拖拽区。所有命令动作走命令面板与右键菜单，不在 header 堆按钮。原生应用菜单是渐进增强，**依赖 zgx 能力核验**（假设 §10）。

### 3.2 Dock

三个项目：Files、Search、Settings。保留 M00.3 已验证的拖拽重排、选中态与折叠（含键盘调整）。不设常驻空面板（旧 clutter 教训）；条件式入口用命令面板承载。**Remote 是设计就绪的下一项**（§3.8），随 remote 里程碑作为第四项进入。**agent 视图永远不进 rail**——入口是 header 下拉 pill（§3.9）。视图的自由拖拽停靠见 §3.7。

### 3.3 统一视图栈（tab 语义）

- 每个 leaf 持有一个 tab 栈，**终端会话、文件、chat、Communion 都是 tab**（对称，D1-2/D2-3）。split 移动 tab；tab 可拖拽重排、可关闭（spike 已验证的机制直接复用）。
- **关闭语义分两类对象**（D8-1）：
  - 普通 shell tab 关闭 = 结束会话（杀进程，防孤儿，VS Code/惯例预期）；
  - 承载 agent 的 tab 关闭 = **只销毁视图**，PTY 由 kernel 继续托管，记录保持 running（§7.3）；显式"结束会话"才杀进程树。
- 新终端/新文件/新会话都是"在当前 leaf 开新 tab"；分屏命令把 tab 移入新 leaf。

### 3.4 焦点契约

- modal 打开陷阱焦点，任何关闭路径（按钮/Escape/遮罩）都把焦点还给触发者（spike 已验证）。
- pane/tab 切换、工作区切换后焦点归属明确；**后台更新不得抢焦点**（旧 l4 教训）。
- 不搬 DOM/WebView 时代的 hack（如强行把 Tab 收敛回终端）；zgx 是 retained-mode，焦点域显式建模。
- 全局快捷键保持个位数且**让路 TUI**；唯一例外 `Ctrl+Shift+P`（§4.2）。

### 3.5 命令面板

单面板混合（D2-5）：命令与文件分组模糊搜索。入口三键：

| 键 | 行为 |
|---|---|
| `Ctrl+Shift+P` | 任意焦点下截获打开面板（含终端焦点，VS Code 惯例）——面板的永远可达入口 |
| `Ctrl+K` | 面板别名，**仅 UI 焦点**；终端焦点时让路给 TUI |
| `Ctrl+P` | 聚焦面板的文件组；终端焦点时让路（承接旧规则） |

### 3.6 布局持久化语义

- 保存时机：布局变更防抖写 + 正常关闭写，双保险。
- 损坏：解析失败 → 保留旧文件、回退默认布局、**可见报告**（不静默）。
- 版本：未知 version → 回退默认并备份原文件；只向前迁移，不猜测。
- 恢复范围：**只恢复结构**（dock/tabs/split/宽度/顺序/**单例面板位置与选中组**）；进程状态由内核真实上报（§4.4），恢复布局绝不伪造会话。

### 3.7 自由拖拽与停靠

- **默认停靠与可拖范围（定版）**：可拖拽停靠的单例面板只有 **Commune、Communion** 两个；默认位置 = split 树**最左的侧栏宽度 leaf**（与 Files 侧栏并存，一切皆 pane）。**成员卡片不可单独拖**（卡片不拖、面板才拖）——要看大图就展开卡片或把 Commune 面板拖成半宽。
- **象限 dock 预览**：拖到某个 pane 的上/下/左/右四区时出现高亮预览（虚线描边 + accent 辉光），松手落位成新的分割——**所有停靠统一走这一套**（含从左列拖出、pane 间互换）；承接旧 Ridge 的 DockRegionPicker 与 M00.3 spike 已验证的 `on_drag`/`on_drop`。
- **跨工作区移动**：终端 pane 的 tab 拖到 header 工作区入口（或右键"移动到工作区 ▸"）= kernel 改绑（§2.2）；不走象限预览，属移动而非停靠。
- **键盘等价**（a11y 路径）：命令面板提供"将焦点视图移到左侧/右侧/上方/下方分屏"，不新增键位，复用 §4.2 的面板入口。
- **落盘**：停靠位置 + Communion 选中组 + 历史三态写入当前工作区 `LayoutState`（§3.6 结构恢复）；拖拽只改变结构，不产生新对象类型。
- 拖拽期间被拖视图半透明、目标区即时反馈，热区 ≥ `space.3`。

### 3.8 Remote 面板（remote 里程碑设计）

- **入口**：Dock 第四项 `Remote`。D2-2 最小集不变——本面板随 remote 里程碑进入，此前不出现在 Dock（设计先行定版，实现不提前）。
- **结构**：主机列表（LAN/Cloud 徽标 + 在线状态点）→ 展开为会话行（运行中/空闲/断开）+ 连接/断开动作 + 空态说明。
- **状态全是投影**（不变量 1/7）：主机与会话状态由 kernel/RTP1 上报（system-overview：Remote/RTP1 管传输与恢复）；断线显示真实阶段（连接中/重连中/已断开），**不伪造在线**、不把缓存当现状。
- **挂载**：点击会话行 → 在当前工作区开 leaf 挂载该远程会话（复用统一视图栈）；远程会话 tab 与本地同构，以徽标（`SSH`/`Cloud`）区分来源。
- **四态齐全**：空态/加载/错误/断开都可见（旧教训：错误、空、加载不得只换标题或静态占位）。
- **边界**：UI 不持有连接、不自定重连策略——连接与恢复是 kernel/RTP1 的职责，面板只是其投影。

### 3.9 header 下拉 pill（agent 视图唯一入口）

- **位置**：全局 header 上的 pill 组 `Commune ▾` / `Communion ▾`；左侧 rail 不含任何 agent 入口（§3.2）。
- **点击语义 = 在当前工作区显示/隐藏切换**：首次打开 → 默认左列（§3.7）；已放置过 → 记忆位置；已显示 → 聚焦跳转；再点 → 隐藏（**数据不灭**，会话与面板状态保留）。
- **注意力指示**：pill 承载该面板的轻量状态点（如 Communion 有 running/待审批、Commune 有 running 成员），仅指示、**不抢焦点**（不变量 8）。
- 下拉是**面板级**的：单例面板只有两项；成员聊天不走 pill（它在 Commune 卡片里，§5）。

## 4. 终端 UX

### 4.1 表面能力（全量承接为能力清单）

滚动（overlay 滚动条 + jump-to-bottom）、选择/复制、pane 内搜索（`Ctrl+F`）、右键菜单（复制/粘贴/全清/分屏/接终端/切换 shell/关闭）、退出与错误横幅、铃铛可见提示、shell history overlay、链接识别与信任、OS 文件拖入→括号粘贴路径、每 pane shell 切换。

依赖注记（在清单内、不进 M02 验收）：history overlay 依赖 OSC 133 提示符标记与前台进程门控；"右键接终端"依赖 E 系列 registry 的会话附着能力。

### 4.2 键位与鼠标语义表（按主流惯例定版）

| 域 | 键 | 行为 |
|---|---|---|
| 全局 | `Ctrl+Shift+P` | 命令面板（任意焦点截获，含终端） |
| | `Ctrl+K` | 面板别名（仅 UI 焦点；终端让路） |
| | `Ctrl+P` | 面板文件组（终端让路） |
| | `Ctrl+B` | 侧栏显隐 |
| | `Ctrl+,` / `F11` | 设置 / 全屏 |
| 终端 | `Ctrl+Shift+C` / `Ctrl+Shift+V` | 恒主机复制 / 粘贴 |
| | `Ctrl+C` | 有选择→复制；无选择→SIGINT（Windows Terminal 惯例；TUI 占键时交 TUI） |
| | `Ctrl+V` | 粘贴（平台差异表进实现：macOS 用 `Cmd` 系对应键） |
| | `Shift+PageUp` / `Shift+PageDown` | 滚动回看 |
| | `Ctrl+F` | pane 内搜索（非 TUI 模式；Esc 返回终端焦点） |
| | `Ctrl+Shift+R` | 输入模式救援（复位鼠标/备屏垃圾态） |
| | `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | 字号 增/减/重置 |
| | `Shift+拖拽` | 鼠标上报激活时强制文本选择 |
| tabs/pane | `Ctrl+\` | 分屏（旧 `Ctrl+Shift+H/V` 收进命令面板） |
| | 方向键 / `Delete`、中键 | tab strip 导航 / 关闭 |
| | `Ctrl+Shift+←` / `→` | tab 重排 |
| 聊天 | `Enter` / `Shift+Enter` | 发送 / 换行 |

**让路总规则**：全局键个位数；终端 leaf 持有焦点时，凡可能被 TUI/Shell 使用的键一律让路，唯一例外 `Ctrl+Shift+P`。

### 4.3 终端设置集

字号（8–32，`Ctrl+=/-/0`）、scrollback 行数（100–10000，默认 2000）、终端字体族、默认 shell、默认 cwd、每 pane shell 切换。**不做**：终端 padding、IME 模式设置（旧症状是 WebView 产物；原生实现先行，再现 CJK 闪烁再议）。

### 4.4 状态诚实契约

pane 必须显示真实进程状态：运行中 / 退出码 / 重连中 / 回放中。恢复布局不伪造会话；错误与退出横幅不得静默消失；进程状态只能由内核上报，UI 不推断。

### 4.5 滚动与历史

滚动、有界历史与回放全部是 kernel 投影；UI 不做分页协议（旧"load older"是 WASM 内存所迫，不再需要）。字节永不静默丢弃是内核不变量。

### 4.6 无障碍与本地化基线

- a11y：键盘全可达 + 焦点可见（`design-system.md` §6）+ zgx 语义树标注 + token 级对比度（WCAG AA 目标）。**不承诺**屏幕阅读器全量 E2E——M01 按实测证据定级（假设 §10）。
- i18n：首批 **zh-CN + en**，设置内切换，所有 UI 字符串走 key，无硬编码。

## 5. 成员聊天（ACP 直连，M03）

- **语义澄清（定版）**：`single ACP chat` 指 **1:1 直连类型**（区别于 Communion 多 agent），**不是数量单例**——每个成员一个直连会话，成员数即会话数。
- **容器**：**嵌入 Commune 面板的成员卡片**（手风琴，§7.4）——折叠态 = 名字 / 位置（pane 定位）/ 最新消息 / 快发框；展开态 = 完整 transcript + composer + "定位终端"按钮。卡片**不单独拖拽**（可拖的是两个面板，§3.7）。
- **通道按档位降级**（E 系列档位）：有 ACP 端点（T4）走协议投递；只有 CLI 的（T0–T3）走注入通道，送达状态如实（不变量 6，§7.5）。
- **transcript / Composer / 审批 / 状态**：沿用 D4 规定——事件集（prompt、assistant、tool call 折叠、内联审批、plan、turn 结果、状态；thinking 默认折叠）、回车发送/Shift+Enter 换行、中断后输出保留标"已中断"、审批 Approve/Deny/Modify、五态可见（连接中/思考中/空闲/出错/超时）、注意力不抢焦点——在卡片展开态内呈现。
- **边界**：成员聊天是 Simple Chat——**不渲染 Communion 事件**（不变量 5）；UI 零所有权、无 Plan 副本、发送即显式动作。

## 6. Communion（组的运行时活动，M03）

- **结构 vs 活动两层（定版）**：Commune（§7）是结构层（成员/编组/lead/聊天）；Communion 是**活动层**——用户向某组 lead 下发任务后产生的协作会话。
- **面板单例、会话 per-group**：Communion 面板只有一个（pill 入口，§3.9），内部承载 N 个组会话（有多少编组就可能有多少）。
- **面板两层（定版）**：层1 = **组列表**（每组一行：组名 + 状态摘要「无会话 / 进行中 · Task 2/3 / 等待审批 / 已完成」+ 最后活动；**无会话的组也在列表**，空态即"下发任务"入口）；层2 = **选中组的事件流**。切组 = 面板内换会话视图，**停靠位置不动**；选中组 per-workspace 记忆（§3.7 落盘）。
- **组级快发（定版）**：Commune 组卡片上的简易发送框 = 轻量下发（一句话任务 → 该组 lead 的 prompt，组状态随之变化）；"查看 Communion →"跳转入该组事件流详看。**下发 ≠ 编排**：Ridge 只投递 prompt 与回执，编排智能在 lead agent 侧（不变量 9）。
- **lead 与事件流**：事件流中 `Lead` 角色 = 该组 lead 成员 agent（§7.7）；用户是下发人。
- **内联事件全集**：Lead、Plan、Task、Staff、Tool、Approval、Artifact、Handoff、LeadFinal。
- **Auto-Run（D5-3）**：默认**关**——Plan 生成后停在审批，等你点执行；显式打开才自动连续执行；敏感操作审批独立、始终生效。
- **纪律**：显式发起才存在；UI 不维护 Plan 副本（Plan 权威在 runtime）；Staff 只以内联事件呈现，无 Staff Tabs。
- **生命周期**：组会话是持久对象（挂 group id，kernel/runtime 权威），跨工作区共享；面板位置 per-workspace；中断恢复/超时/审批延续按 M03 验收。
- **不做**：工作流设计器、Staff Tabs、看板、独立任务页、通用 Agent Runtime。

## 7. Commune 会话生命周期

> 本域是产品重点能力（D0-2 修订）。**编组与 lead 已从延后清单拉回定版**（CHG-016）；本节覆盖 Commune 面板、会话生命周期、编组/lead 与通信。

### 7.1 Agent Session Registry（kernel 单一权威）

`AgentSessionRecord` 字段：agent 类型（kind）、启动命令 argv、cwd、agent 自身 session id（若可得）、创建/最后活跃时间、状态（running / exited / unknown）、workspace/pane 绑定、能力档位、**group 归属、lead 标记（CHG-016 增补）**。

- 旧版五处散落存储（roster json / jsonl / sqlite / workspace-graph / localStorage）**不再重演**——registry 是唯一事实源，UI 纯投影。
- kernel 重启后记录离线恢复；重连必须全量校验（runtime epoch、进程实例、session id），不把新进程当旧会话。

### 7.2 能力档位（E1 声明式能力表）

每个 agent 一条 manifest：启动模板、resume 参数、枚举方式、运行中通信方式、ACP 命令。

| 档位 | 能力 | 例 |
|---|---|---|
| T0 | 记录 + 重启（所有 agent 兜底，未知 agent 可用自定义命令模板） | 任意 CLI |
| T1 | resume 参数拼恢复命令 | `claude --resume <id>`、`codex resume <id>`、`mimo --session <id>`、`grok -r <id>`、`gemini --resume <uuid>` |
| T2 | 官方面历史枚举导入 | `grok sessions list`、`mimo session list --format json`、Codex app-server `thread/list`、ACP `session/list` |
| T3 | 运行中通信 side-channel | `claude attach` / `claude -p --resume`、`mimo attach` / `mimo run --attach`、OpenCode HTTP `prompt`、Codex app-server |
| T4 | ACP | `mimo acp`、`opencode acp`、`grok agent stdio`、`gemini --acp` |

- **无自有 CLI 的厂商不建适配**（GLM 类是 provider 层，模型跑在谁的 CLI 里就由谁的档位覆盖）；ZCode 类自有 ADE 后续按需评估。
- **首批实测 E2E**：MiMo Code、OpenCode、Grok Build、Claude Code、Codex、Gemini CLI（能力表条目须标注证据级别：官方文档核验 / 实测 / 未核验）。
- UI 按档位**降级显示**：有 T2 才显示"导入历史"，有 T3 才显示可发送输入框，无则只显示记录与重启。

### 7.3 两类状态与关闭语义

- **running**：history/名单显示 loading 标识；**不可重复打开**（不产生第二个会话）；点击 → 定位/重建视图（视图关了就重建视图挂回原 PTY）。关视图**不杀进程**（R1）；显式"结束会话"才杀进程树。
- **exited**：显示"快速启动"——**显式点击**才执行：当前工作区开新 PTY，按能力表拼 resume 命令（恢复 cwd + agent CLI + session id）。**非自动**；已退出会话永不自动重启（spec 不变量 2）。
- **普通 shell tab**：关闭即杀进程（§3.3），两类对象两套语义，各自显式。

### 7.4 Commune 面板（R2 范围修订）

单例面板（pill 入口，§3.9；默认左列，§3.7），三区：

- **名单**：运行中（loading 标识、不可重复打开、点击定位/重建视图、显式结束入口）+ **成员卡片**（手风琴，聊天形态见 §5）。
- **历史**：exited 记录（快速启动、档位徽标）。**三态切换（定版）**：`平铺`（时间序单列）/ `cwd 分组`（按工作目录归组——"这个项目跑过哪些 agent"）/ `agent 分组`（按 agent 类型归组——"这个工具的历史"）；分段按钮切换，**三态选择属面板视图状态，per-workspace 记忆**（§3.7 落盘）。
- **编组区**：组卡片 = 组名 + lead 徽标 + 成员 chips + 组级快发框 + "查看 Communion →"跳转（§6）。

### 7.5 通信四层与统一 composer

```text
L0  聚焦该 pane 手动输入            —— 永远可用
L1  agent 原生 side-channel（T3）   —— 有则用
L2  PTY 注入（bracketed paste）     —— 通用兜底
L3  ACP 多连接（T4，协议成型后）    —— 协议标准化接入
```

- **统一入口**：一个 composer、一个发送按钮；底层按能力档位选通道。成功路径对用户无差别。
- **送达状态如实**（spec 不变量 6）：

| 通道 | 结果行 |
|---|---|
| 协议投递 | 已投递 / 被拒绝（原因）/ 传输失败（**可能已执行，不自动重试**） |
| PTY 注入 | **已写入终端**（agent 是否收到：未知） |

- **注入前置校验**：目标 agent 进程存活且仍占据该 PTY（进程树归属检查）才允许写入——agent 已退出时**拒绝**，绝不让文本落进 shell 提示符当命令执行。
- **不确定态**：确认原请求 / 检查并重试 / 重试只重发字节相同的请求；**永不自动重试**。
- 内容保真限制如实呈现：注入通道换行归一、剔除控制字符、单次上限（沿用旧 16KB 量级）。

### 7.6 Claude Agent Teams（tmux 分屏 team 模式）

**生态判断**：tmux 是会话层、终端是 client，两者不互斥；业界对"非 tmux 终端 + Claude tmux 模式"的答案是嵌套（VS Code/Windows Terminal 等，零开发）、控制模式原生适配（仅 iTerm2，`tmux -CC`，协议由 iTerm2 作者为终端集成设计）或绕开（IDE 走 ACP）。Ridge 选**分层兼容**：

- **L0（已具备，零开发）**：真 tmux 嵌套运行于一个 Ridge pane。Windows 路径：**MSYS2**（`pacman -S tmux`，tmux 为 Windows 进程）或 **WSL** 内（tmux 为 Linux 进程，Ridge 见到的是 `wsl.exe`）。注意：`teammateMode: "auto"` 只在检测到 tmux 环境时分屏，否则回退进程内——用户需显式 `teammateMode: "tmux"`（写入用户文档，属"人要做的配置"，非 agent 文档）。
- **L1（设计内）**：registry 沿**进程树**识别 leader/teammate → 名单展示 team 分组（唯一的"组"展示，不编排）；`View teammates` 给出的 attach 命令一键开成 Ridge pane（复用统一视图栈）；team 会话走 §7.3/§7.5。
- **L2（唯一路线：C 控制模式，D 垫片已否决）**：
  - **做**：Ridge 实现 **tmux 控制模式（`-CC`）客户端**——真 tmux server 管会话与 PTY，Ridge 把 tmux pane 原生渲染为 Ridge split 并回传输入（iTerm2 先例；文档化稳定文本协议；已有 Rust 客户端库先例）。Claude 的 tmux CLI 调用直接打真 tmux，**不拦截、不跟版**；会话发现走只读 `list-sessions` / 控制模式事件。
  - **不做**：CLI 垫片（模拟 tmux 命令翻译）**明确否决**——冗余、脆弱、跟版碎（旧版已验证过此失败模式）。
  - **门（有界 spike）**：MSYS2 tmux 起 server → Ridge `-CC` attach → Windows 上验证渲染映射、输入回传、SIGWINCH、scrollback；通过才进入实现。
  - **bug 处理**：Ridge 侧集成 bug 在 Ridge 修；上游 tmux/控制模式 bug 走上游 issue 跟踪（`docs/upstream/` 台账先例）。
- **WSL 场景**：跨边界 attach 是 L2 在 WSL 的核心难点，**待单独深挖**（假设 §10）。

### 7.7 编组与 lead（定版，CHG-016）

- **编组 = 全局对象**（不挂工作区）：任何工作区可见全量组列表并操作；成员默认**未编组**，编组是显式动作（编组是 lead 的前置，不是成员的前置）。
- **一对多**：成员同一时间至多属于一个组；**不存在跨组成员、不存在跨组 lead**；换组 = 显式移出/移入，**已产生的任务记录仍归属原组**，不随成员迁移。
- **lead 即时隐形产生**：编组完成的瞬间 lead 即存在——依据 = 编组操作时焦点/首个成员（零计算、零延迟、**用户不可感知**）；**lead 不可为空**，模型中不存在"无 lead 状态"，任何组恒可下发。
- **用户自行选择的落点 = 显式改选**：组内随时可换 lead（一步完成）；系统绝不自动二次调整。
- **下发 ≠ 编排**（不变量 9）：任务以组为单位投递给 lead（prompt），回执/事件回流进该组 Communion 会话；Ridge 只投递与投影，不调度。
- **实现分里程碑**：设计已定版；实现按 E 系列 → M03 排期（原"组延后"撤销）。lead/team 动态工作方式（下发链路、回执投影细节）待旧版调研后补入本节。

## 8. 每域可观察验收

设计验收为 STATIC（文档审阅）；标注 RUNTIME/E2E 的条目是实现阶段的验收场景（触发 / 预期 / 不应发生）。

| 域 | 场景 | 预期 | 不应发生 |
|---|---|---|---|
| D1/D2 | 布局 JSON 损毁后启动 | 默认布局 + 可见报告，旧文件保留 | 静默丢弃、白屏 |
| D2 | 未知布局 version 启动 | 回退默认并备份原文件 | 猜测迁移、崩溃 |
| D2 | modal 关闭（任意路径） | 焦点回到触发者 | 焦点丢失/落到底层 |
| D2/D4 | 终端焦点下 `Ctrl+Shift+P` | 面板打开 | 按键漏进 TUI |
| D3 | 进程退出 | 横幅显示真实退出码 | 状态栏伪造"运行中" |
| D4 | 中断一次 turn | 输出保留并标"已中断" | 输出被清、假装完成 |
| D4 | 后台会话需审批 | pill/tab 注意力指示 + 铃铛 | 抢焦点弹窗 |
| D5 | 生成 Plan（Auto-Run 关） | 停在审批等手动执行 | 自动开始执行 |
| E | 关闭 agent tab | 视图销毁、进程存活、记录 running | 进程被杀 |
| E | agent 已退出时发送 | 注入被前置校验拒绝并明示 | 文本落进 shell 执行 |
| E | 协议传输失败 | 显示"可能已执行，不自动重试" | 自动重发 |
| E | 快速启动 | 新 PTY 恢复 cwd + resume | 自动/静默拉起 |
| L2-C | spike 门 | 渲染映射/输入回传/SIGWINCH/scrollback 四项通过 | 未过门即铺开实现 |
| §3.7 | 拖 tab 到 pane 四象限 | 对应象限高亮、松手落位、布局持久化后可恢复 | 拖拽产生新对象类型、落位丢失 |
| §3.8 | 远程主机断开 | 面板显示"已断开"真实阶段、会话行保留可重连 | 伪造在线、静默清行 |
| §3.9 | pill 切换 Communion 显示 | 首次→默认左列；再点→隐藏且数据不灭；已放置→记忆位置 | 出现第二个面板实例 |
| §5 | 折叠成员卡片 | 名字/位置/最新消息/快发框四要素齐全 | 卡片可被单独拖出 |
| §6 | 组列表切换组 | 同一面板换事件流、停靠位置不动 | 会话数据随工作区复制 |
| §2.2 | 终端 pane 跨工作区移动 | kernel 改绑、原布局不残留 | 移动杀死进程 |
| §7.4 | 历史三态切换 | 平铺/cwd/agent 三种分组即切即用，选择随工作区恢复 | 切态丢失筛选外的数据 |
| §7.7 | 编组完成瞬间 | lead 已存在且不可为空、用户无感知 | 出现"未设 lead"状态 |

## 9. 迁移与继承边界

- **数据零迁移**（spec 不变量 10）：不导入 `.ridge`、`ridge.theme`、旧 localStorage；全部新格式。
- **交互习惯承接清单**：键位惯例方向（§4.2）、焦点恢复硬契约（§3.4）、诚实 ACK 纪律（§7.5）、状态诚实（§4.4）、主题能力范围（`design-system.md` §2）、象限停靠（§3.7）。
- **规则继承清单**：以 `specs/l2-product-design-001.md` 的 10 条不变量为权威（含不自动重启、不冒充接管、无 Plan 副本、无 Auto-Run 不执行、不抢焦点、下发不调度等，多数继承自旧版 spec 的硬规则）。
- **明确不迁移**：旧组/任务/审批审计面板的实现、右侧 Communion chat sidebar、`.ridge` 文件、`ridge.theme` 格式。

## 10. 待核验假设与依赖

| # | 假设/依赖 | 影响 | 处置 |
|---|---|---|---|
| 1 | zgx 主题/样式绑定机制 | 设计系统实现方式 | M01 核验 zgx 后落地，不改 token 定义 |
| 2 | zgx 原生菜单能力 | "原生菜单渐进增强"可否做 | 核验后决定，命令面板不依赖它 |
| 3 | 屏幕阅读器端到端 | a11y 承诺级别 | M01 按实测证据定级 |
| 4 | ACP Provider/Model 选择器能力 | chat header 是否有选择器 | M03 按真实协议能力定 |
| 5 | Grok Build / Codex 的 ACP 支持 | T4 档位标注 | 首批实测时核验，未核验前标"未核验" |
| 6 | Command Code 能力面 | 是否入能力表 | 首批实测后评估 |
| 7 | MSYS2 tmux 成熟度与控制模式限制 | L2-C 可行性 | 有界 spike（§7.6 门）给出证据 |
| 8 | WSL 场景跨边界 attach 方案 | L2-C 在 WSL 的形态 | **待单独深挖**（用户后置） |
| 9 | Claude team 进程树识别的稳定性 | L1 分组可靠性 | 实现时以只读进程树匹配，Claude 版本变化时随首批实测回归 |
| 10 | lead/team 动态工作方式（下发链路、回执投影、事件流构成） | §6/§7 完整性 | 旧版调研后补入（CHG-016 风险栏已注记） |
