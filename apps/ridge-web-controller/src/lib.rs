pub mod net;
pub mod terminal;
#[cfg(target_arch = "wasm32")]
pub mod ui;
// CHG-078 M1 skeleton: sans-IO controller core.
// UI owns no PTY/byte-order/connection state; browser adapters only
// transport bytes and inject time/events. Protocol/E2EE stays in
// ridge-kernel (M3 wasm subset), never duplicated here.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout { Narrow, Wide }
pub fn layout_for_width(px: u32) -> Layout {
    if px < 640 { Layout::Narrow } else { Layout::Wide }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport { WebRtc, WssRelay }
/// CHG-077 fallback semantics: 0 ICE candidates -> immediate WSS;
/// not connected within 12s -> WSS.
pub fn choose_transport(ice_candidates: u32, elapsed_ms: u64, connected: bool) -> Transport {
    if connected { return Transport::WebRtc; }
    if ice_candidates == 0 || elapsed_ms >= 12_000 { Transport::WssRelay } else { Transport::WebRtc }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode { DomCanvas, GpuEnhanced }
/// GPU missing must degrade explicitly, never black-screen (R-004).
pub fn render_mode(webgpu: bool, webgl2: bool) -> RenderMode {
    if webgpu || webgl2 { RenderMode::GpuEnhanced } else { RenderMode::DomCanvas }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn narrow_breakpoint() {
        assert_eq!(layout_for_width(375), Layout::Narrow);
        assert_eq!(layout_for_width(1280), Layout::Wide);
    }
    #[test] fn fallback_semantics() {
        assert_eq!(choose_transport(0, 0, false), Transport::WssRelay);
        assert_eq!(choose_transport(3, 12_000, false), Transport::WssRelay);
        assert_eq!(choose_transport(3, 100, false), Transport::WebRtc);
        assert_eq!(choose_transport(0, 99_000, true), Transport::WebRtc);
    }
    #[test] fn no_gpu_degrades() {
        assert_eq!(render_mode(false, false), RenderMode::DomCanvas);
    }
}
