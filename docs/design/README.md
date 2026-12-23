# Ridge Next design

批准状态与依据：`specs/l2-product-design-001`（CHG-010，SpecTree 权威节点）。批准不等于已实现；本目录证据等级为 **STATIC（文档审阅）**。

本目录是 Ridge Next 产品与设计系统的**唯一正文**。分工：规范性不变量、权威摘要与验收的正式定义在 `specs/l2-product-design-001.md`；表格、行为细节与示例以本目录为准。两者不得各自定义同一条规则——发现冲突以 spec 节点为准并回改本目录。

| 文档 | 内容 |
|---|---|
| [`product-ux.md`](product-ux.md) | 产品语义与交互：定位与核心循环、对象模型与信息架构、壳与布局交互、终端 UX 与完整键表、单 ACP 聊天、Communion、Commune 会话生命周期（registry / 能力档位 / 通信四层 / Claude Agent Teams）、每域可观察验收、迁移与继承边界、待核验假设 |
| [`design-system.md`](design-system.md) | 设计系统：token 命名规则与全表、主题系统格式与能力、排版、密度、动效、焦点可见性、组件族视觉规格、zgx 绑定假设 |

历史说明：`docs/development/design-system.md` 原为 M00 早期底稿，自 CHG-010 起改为指向本目录的指针，不再承载正文。
