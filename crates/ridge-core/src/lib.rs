//! GUI-independent domain primitives. Never depend on zgx, winit or wgpu here.
pub mod events;
pub mod identity;
pub use identity::{PaneId, SessionId, WorkspaceId};
