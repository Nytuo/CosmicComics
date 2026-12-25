//! The panel model lives in `cosmic-core`, where the server uses it too.

pub use cosmic_core::services::panel_model::{detect_panels, init_model, ready};
// The upscaler runs its own model the same way.
#[cfg(all(feature = "ai", desktop))]
pub use cosmic_core::services::panel_model::eval_onnx_graph;
