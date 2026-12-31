# 组件展厅与截图对照

展厅入口（桌面同一份组件，不是演示件）：

```powershell
cargo build -p ridge-desktop
target\debug\ridge-desktop.exe --showcase
target\debug\ridge-desktop.exe --showcase=avatar-open   # 初始展开头像菜单
```

组件层在 `apps/ridge-desktop/src/components.rs`，展厅在
`apps/ridge-desktop/src/showcase.rs`。`crates/ridge-ui` 保持零依赖只放
设计 token；现在只有桌面一个消费者，先在桌面内建组件层，等 Web 端也要
用同一批件时再整体搬成 adapter crate。

## 5 个件与原型对照

| 件 | 展厅状态 | 原型截图 | 不变式 |
|---|---|---|---|
| 头像登录菜单 | 未登录小螃蟹，菜单可展开（登录/远程禁用/设置/未登录） | 02 主壳、12 工作区 | 锚点是裸 `button()`；未登录不显示假账号 |
| TabBar | 8 个长标题挤 560 宽，当前是最后一个 | 02 主壳、03 终端 pane | 不换行、标题省略、当前 tab 不被挤掉 |
| 浮窗 layer | Commune 面板浮在内容上 | 05 Commune 公社、06 双形态 | absolute + layer，不占布局、不挤后面的内容 |
| 双向滚动区 | 内容 720 宽塞进约 400 宽视口 | 11 设置（横滚） | `scroll` + `scroll_x` + `wheel_across`，普通滚轮可横滚 |
| 设置 pane | 620 宽框内（内容最小宽 660） | 11 设置 | 窄了横滚看全，不裁切 |

原型在 `D:\Coding\ridge-next-prototype\screenshots\`（01 启动过场、
02 主壳、03 终端 pane、04 命令面板、05 Commune、06 Commune 双形态、
07 Communion、08 拖拽停靠、09 出站接入、10 入站被接管、11 设置、
12 工作区、13 玻璃材质），断言在同目录 `assert-proto.js`
（如 tab 高 24、不横向溢出）。

## 检查（能红能绿）

```powershell
powershell -File scripts\windows-ridge-showcase-check.ps1            # 不变式 + 截图
powershell -File scripts\windows-ridge-showcase-check.ps1 -SourceOnly # 只查不变式
```

脚本查源码不变式（锚点裸 button、小螃蟹、tab 不换行/省略/当前不收缩、
浮窗 absolute+layer、横滚 wheel_across、设置用双向滚动区），并真实启动
展厅截两张图存到本目录（`showcase.png`、`showcase-avatar-open.png`），
断言窗口画出来了、头像菜单展开后右上区域明显变化。改坏任何一条不变式
脚本都会红（例如删掉 `wheel_across`）。

截图是检查脚本在真实窗口上截的，不是效果图；像素断言只证明画出来了
和菜单展开了，细看对照仍以人眼看图为准。

## 本次对照结论（2027-01-01 实机截图）

- TabBar：展厅 8 个长标题挤 560 宽时曾发现 tab 在 keyed 盒内换行堆叠
  （桌面 tab 多了同样会犯），已修：keyed 加 `display_contents` 让 tab
  直接进 row 布局、当前 tab 不收缩保底 140、其余缩到图标加几个字。
  修后截图里一排不换行、当前 tab 完整可见，对齐原型 tab 高 24、
  不横向溢出的断言。
- 头像菜单：靠右展开曾被窗口右边缘裁掉，已改右对齐展开；未登录菜单
  显示未登录/登录/远程（禁用）/设置，和原型主壳的账号入口位置一致。
- 浮窗：Commune 面板浮在内容上、后面内容不重排，对齐原型 05 的浮窗
  形态；面板内部是诚实空状态（尚无 agent 会话），不是原型里的演示数据。
- 设置 pane：窄框内可横滚看全（原型 11 是宽窗全展开）；但桌面设置
  目前只有终端/主题两个导航、控件比原型简陋（原型有通用/快捷键/语言/
  隐私和主题卡片），这是既有实现差距，不在阶段 0 展厅范围，留待后续
  阶段按原型补齐时对照本页。
