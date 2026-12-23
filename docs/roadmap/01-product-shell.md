# M01 — Native product shell

Only after M00 exit gate: app chrome/menu; workspace model and persistence; Dock/panels/tabs/split; theme/design tokens; command palette/shortcuts; file/search/settings panels; accessibility/localization. Acceptance: Windows runtime tests and macOS/Linux smoke before claiming cross-platform support.

Design authority: [`docs/design/`](../design/README.md)（`specs/l2-product-design-001`，CHG-010）——本里程碑的壳交互、键表、token/主题与验收场景以其为准。

Status (2026-12-23): M00 exit gate met (7/7). **M01.1 foundation landed (CHG-014)**: `ridge-ui::tokens`（零依赖 token 单一源，镜像 design-system §1）+ `ridge-core::layout`（版本化、纯结构布局持久化，product-ux §3.6 装载语义），均带单元测试——业务/数据层先行，zgx 壳在后续 CHG 消费它们（UI 表现层与业务逻辑分离）。Next task: workspace-spike 拆除时点决策（评审 D3 决议），随后接壳。
