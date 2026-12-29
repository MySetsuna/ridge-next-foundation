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
pub mod wss;

/// Install the process-level rustls CryptoProvider (ring) exactly once.
/// ureq/tungstenite/rustls feature unification can enable both ring and
/// aws-lc-rs, in which case rustls panics at first TLS use instead of
/// guessing (found by real signaling联调 CHG-073). Every kernel entry
/// that opens TLS calls this first; repeat calls are no-ops.
// ring has no post-quantum support (rustls deprecation note); it is
// the provider already linked via lan.rs, chosen deliberately.
#[allow(deprecated)]
pub fn ensure_crypto_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}
