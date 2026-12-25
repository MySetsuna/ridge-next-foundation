//! GUI-independent domain primitives. Never depend on zgx, winit or wgpu here.
pub mod commune;
pub mod events;
pub mod identity;
pub mod layout;
pub mod settings;
pub mod workspace;
pub use identity::{PaneId, SessionId, WorkspaceId};
