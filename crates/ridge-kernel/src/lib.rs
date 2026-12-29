//! Ridge kernel: transport/session logic shared by the desktop shell and
//! the CLI entry (kernelization direction, 2026-12-29, pattern A).
//! Frontends are projections; they never own Remote connections
//! (product-ux §3.8 boundary). Never depend on zgx, winit or wgpu here.

pub mod bridge;
pub mod cloud;
pub mod controller;
pub mod discovery;
pub mod e2ee;
pub mod lan;
pub mod pty;
pub mod remote_view;
pub mod rtc;
pub mod session;
pub mod share;
pub mod signaling;
