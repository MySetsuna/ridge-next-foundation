# M01 — Native product shell

Only after M00 exit gate: app chrome/menu; workspace model and persistence; Dock/panels/tabs/split; theme/design tokens; command palette/shortcuts; file/search/settings panels; accessibility/localization. Acceptance: Windows runtime tests and macOS/Linux smoke before claiming cross-platform support.

Design authority: [`docs/design/`](../design/README.md)（`specs/l2-product-design-001`，CHG-010）——本里程碑的壳交互、键表、token/主题与验收场景以其为准。

Status (2026-12-24): M00 exit gate met (7/7). **M01.1 foundation landed (CHG-014)**: `ridge-ui::tokens`（零依赖 token 单一源，镜像 design-system §1）+ `ridge-core::layout`（版本化、纯结构布局持久化，product-ux §3.6 装载语义），均带单元测试——业务/数据层先行，zgx 壳在后续 CHG 消费它们（UI 表现层与业务逻辑分离）。**D3 拆除已执行（CHG-020，M01 首任务）**：`apps/ridge-workspace-spike` 与冒烟脚本移除、证据文档归档至 `docs/archive/workspace-spike.md`、`L2-WORKSPACE-SPIKE-001` 节点退役（probe / terminal-spike 按 D3 保留）。Next task: zgx 能力核验（design-system §8 假设：样式绑定 / 原生菜单 / backdrop blur）→ 壳 chrome（header：灯/头像/工作区 tabs/pills + 悬浮圆角 tab pane 框架，消费 tokens 与 chrome 常量；设计权威 = product-ux §2–3 + design-system，CHG-019 定版）。
