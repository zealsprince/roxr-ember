//! Ember's scene: the GPU, the simulation and its modes, the draw and its
//! readback, the camera, the mapping from rox's lines and spectrum to what
//! drives them, and the colours the cover and the theme give it. The renderer rox runs
//! (`src/main.rs`), the standalone preview and the examples all build on it.

pub mod auto;
pub mod beat;
pub mod blasts;
pub mod camera;
pub mod circuit;
pub mod clock;
pub mod cover;
pub mod drive;
pub mod fibres;
pub mod fields;
pub mod frames;
pub mod glow;
pub mod gpu;
pub mod hand;
pub mod head;
pub mod loom;
pub mod mode;
pub mod readback;
pub mod render;
pub mod settings;
pub mod sim;
pub mod slices;
pub mod spectrum;
pub mod theme;
pub mod wire;

/// Drawing into the GPU texture rox lends, on Vulkan. Metal and Direct3D 12
/// builds draw into the slots alone.
#[cfg(all(unix, not(target_vendor = "apple")))]
pub mod shared_texture;
