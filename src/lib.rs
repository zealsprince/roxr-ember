//! Ember's scene: the GPU, the smoke simulation, the draw and its readback,
//! the camera, and the mapping from rox's lines to what drives them. The
//! renderer rox runs (`src/main.rs`), the standalone preview and the
//! examples all build on it.

pub mod camera;
pub mod drive;
pub mod fields;
pub mod frames;
pub mod gpu;
pub mod readback;
pub mod render;
pub mod sim;
pub mod wire;
