//! Ridge kernel: transport/session logic shared by the desktop shell and
//! the CLI entry (kernelization direction, 2026-12-29, pattern A).
//! Frontends are projections; they never own Remote connections
//! (product-ux §3.8 boundary). Never depend on zgx, winit or wgpu here.
//!
//! M3 (CHG-078): on wasm32 only the E2EE wire module is compiled, so the
//! browser controller reuses the exact handshake/seal/fragment code.

#[cfg(not(target_arch = "wasm32"))]
pub mod bridge;
#[cfg(not(target_arch = "wasm32"))]
pub mod cloud;
#[cfg(not(target_arch = "wasm32"))]
pub mod controller;
#[cfg(not(target_arch = "wasm32"))]
pub mod discovery;
pub mod e2ee;
#[cfg(not(target_arch = "wasm32"))]
pub mod lan;
#[cfg(not(target_arch = "wasm32"))]
pub mod pty;
#[cfg(not(target_arch = "wasm32"))]
pub mod remote_view;
#[cfg(not(target_arch = "wasm32"))]
pub mod rtc;
#[cfg(not(target_arch = "wasm32"))]
pub mod session;
#[cfg(not(target_arch = "wasm32"))]
pub mod share;
#[cfg(not(target_arch = "wasm32"))]
pub mod signaling;
#[cfg(not(target_arch = "wasm32"))]
pub mod wss;

#[cfg(not(target_arch = "wasm32"))]
pub fn ensure_crypto_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}
