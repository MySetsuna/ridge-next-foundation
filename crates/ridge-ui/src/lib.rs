//! Ridge design system: token definitions as plain data.
//!
//! Single Rust source mirroring `docs/design/design-system.md` §1 (the design doc
//! remains the human-facing authority; values here must match it). Presentation
//! widgets are added later behind the UI adapter boundary — this crate must stay
//! free of zgx (or any) dependencies so the UI version can iterate independently.

pub mod tokens;
