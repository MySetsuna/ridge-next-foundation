# ridge-web-controller

Ridge Next 浏览器控制端（web controller）子项目，CHG-078 zgx-dom
迁移落点。2026-12-30 Jack 定：controller 不再放在旧项目（wind）里，
本目录是其唯一源码家。

## 定位

- 与桌面（`apps/ridge-desktop`）、CLI（`apps/ridge-cli`）同仓，
  与 `ridge-kernel` 协议/E2EE/可靠层同版本演进，不再在 TS 里维护
  第二份协议实现。
- 目标形态：`zgx-dom`（Rust compose view 编译 WASM、渲染真实 DOM）
  做 UI，ridge-kernel 协议子集编译 wasm 复用，网络层走浏览器
  WebSocket（信令 + WSS relay 兜底）/ WebRTC 适配，终端用
  DOM/canvas 渲染（不依赖 WebGPU/WebGL，缺失不黑屏）。
- zgx 类型只进 UI adapter，不进 kernel；UI 不拥有 PTY 生命周期/
  字节序/Remote 连接，终端字节不静默丢弃（仓 AGENTS 不变量）。

## 与 kernel / cloud 的关系

- `ridge-kernel`：协议、E2EE、relay seq/ack/重传、caps 判定的
  同源实现，抽 wasm 可编译子集供本子项目复用；桌面
  tokio/tungstenite/str0m 依赖与 wasm 子集分 feature 隔离。
- `ridge-cloud`：只做生产 artifact 托管/部署目标（静态托管 +
  信令/relay），不做源码家；本子项目构建产物发布到 ridge-cloud
  托管，发布/回滚语义与旧版一致。
- wind 仓 `feat/wss-relay-controller`：旧版参考与回滚，不再开发
  新功能；新版验收（CHG-078 R-005）通过后另行归档。

## 当前状态

- 占位阶段：仅本说明，迁移未实施，不搬 Svelte 旧代码。
- 生产仍跑 wind 旧版 artifact 0.1.101+g39df1e9（WSS relay 兜底 +
  DOM 文本终端降级，已验收远端可控制 host）。
- 迁移分阶段：先骨架 + 协议兼容，再 zgx-dom UI 替换；治理与
  验收标准见 `changes/CHG-078.md`。
