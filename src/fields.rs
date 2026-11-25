//! The simulation's state on the GPU: 3D textures over a unit cube centred
//! on the origin, `N` cells a side, each a ping-pong pair. A pass reads the
//! front volume, sampled or loaded, writes the back one as storage, and the
//! pair swaps. The sphere at the origin is a solid boundary to the fluid.
//!
//! The simulation owns how these change and the draw only reads them.
//! wgpu zero-initialises every texture before its first use, so the fields
//! start cleared.

use crate::gpu::Gpu;

/// Cells along each side of the grid.
pub const N: u32 = 160;

/// The sphere's radius, as a fraction of the cube's side.
pub const SPHERE_RADIUS: f32 = 0.18;

/// xyz in cells per second.
pub const VELOCITY: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// r density, g temperature, b fuel, a unused.
pub const SMOKE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The pressure solve's scratch.
pub const SCALAR: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

/// One 3D texture and the view every pass binds it through.
pub struct Volume {
    #[allow(dead_code, reason = "only the sim's readback copies from it")]
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

impl Volume {
    fn new(gpu: &Gpu, label: &str, format: wgpu::TextureFormat) -> Volume {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: N,
                height: N,
                depth_or_array_layers: N,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());

        Volume { texture, view }
    }
}

/// Two volumes of one field: the front holds the current state, the back
/// takes the next.
pub struct Pair {
    volumes: [Volume; 2],
    front: usize,
}

impl Pair {
    fn new(gpu: &Gpu, label: &str, format: wgpu::TextureFormat) -> Pair {
        Pair {
            volumes: [
                Volume::new(gpu, &format!("{label} a"), format),
                Volume::new(gpu, &format!("{label} b"), format),
            ],
            front: 0,
        }
    }

    /// The current state.
    pub fn read(&self) -> &Volume {
        &self.volumes[self.front]
    }

    /// Where the next state goes.
    pub fn write(&self) -> &Volume {
        &self.volumes[1 - self.front]
    }

    /// Makes what was written the current state.
    pub fn swap(&mut self) {
        self.front = 1 - self.front;
    }
}

pub struct Fields {
    pub velocity: Pair,
    pub smoke: Pair,
    pub pressure: Pair,
    pub divergence: Pair,
    /// The smoke after the plain advection, before its correction.
    pub advected: Volume,
}

impl Fields {
    pub fn new(gpu: &Gpu) -> Fields {
        Fields {
            velocity: Pair::new(gpu, "velocity", VELOCITY),
            smoke: Pair::new(gpu, "smoke", SMOKE),
            pressure: Pair::new(gpu, "pressure", SCALAR),
            divergence: Pair::new(gpu, "divergence", SCALAR),
            advected: Volume::new(gpu, "advected", SMOKE),
        }
    }
}
