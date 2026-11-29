//! The simulation's state on the GPU: 3D textures over a unit cube centred
//! on the origin, `N` cells a side, each a ping-pong pair. A pass reads the
//! front volume, sampled or loaded, writes the back one as storage, and the
//! pair swaps. The sphere at the origin is a solid boundary to the fluid.
//!
//! Beside the grid is a buffer of particles the fluid carries, which the
//! draw shows by how densely they lie.
//!
//! The simulation owns how these change and the draw only reads them.
//! wgpu zero-initialises every texture and buffer before its first use, so
//! the fields start cleared and every particle starts dark.

use crate::gpu::Gpu;

/// Cells along each side of the grid.
pub const N: u32 = 160;

/// The sphere's radius, as a fraction of the cube's side. Jets leave it
/// outward in every direction, so it's small enough to leave them most of
/// the cube to run in.
pub const SPHERE_RADIUS: f32 = 0.08;

/// Particles the fluid carries. Up, the sheets they draw fill in and the
/// glow goes smooth; down, it breaks into grain. 4M at 32 bytes is exactly
/// the 128 MiB storage binding every device allows.
pub const PARTICLES: u32 = 1 << 22;

/// One particle's bytes: `Particle` in `sim_particles.wgsl`.
pub const PARTICLE_BYTES: u64 = 32;

/// Sparks, the few bright fast particles a hit throws, laid out as the gas's
/// particles are but in a buffer of their own, so the gas's four million stay
/// as they are whether sparks fly or not. Each full kick throws a few
/// thousand and each lives under a second, so this many is never full. Up
/// costs memory and nothing an eye finds; down and a run of kicks reuses
/// sparks still in flight, which vanish mid-streak.
pub const SPARKS: u32 = 1 << 16;

/// Motes, the slow faint dust a scene with a hole has drifting into it, laid
/// out as the particles are in a buffer of their own. Each lives until the
/// hole takes it and is born again at the edge, so this many is how many
/// there are. Up, the dust thickens to a haze; down, a few specks.
pub const MOTES: u32 = 1 << 14;

/// The longest a particle lives in any scene, in steps of the ring, and so
/// how many steps of birth temperatures [`Fields::births`] keeps: the sim's
/// `LIFETIMES`.
pub const BIRTH_STEPS: u64 = 2880;

/// xyz in cells per second.
pub const VELOCITY: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// r density, g heat, and in b and a the colour as Oklab's a and b, each
/// times the density, so mixing smoke mixes its colour too.
pub const SMOKE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The pressure solve's scratch.
pub const SCALAR: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

/// One 3D texture and the view every pass binds it through.
pub struct Volume {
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
    /// The velocity after the plain advection, before its correction.
    pub advected_velocity: Volume,
    /// The particles, [`PARTICLES`] of [`PARTICLE_BYTES`] each.
    pub particles: wgpu::Buffer,
    /// The sparks, [`SPARKS`] of the same.
    pub sparks: wgpu::Buffer,
    /// The motes, [`MOTES`] of the same.
    pub motes: wgpu::Buffer,
    /// How hot each jet's particles were born and the colour of its band
    /// then, as Oklab's a and b, four f32s for each of the emitters, a row
    /// for each step of the ring, which a particle finds by its place in the
    /// ring: see `glow.rs`.
    pub births: wgpu::Buffer,
}

impl Fields {
    pub fn new(gpu: &Gpu) -> Fields {
        Fields {
            velocity: Pair::new(gpu, "velocity", VELOCITY),
            smoke: Pair::new(gpu, "smoke", SMOKE),
            pressure: Pair::new(gpu, "pressure", SCALAR),
            divergence: Pair::new(gpu, "divergence", SCALAR),
            advected: Volume::new(gpu, "advected", SMOKE),
            advected_velocity: Volume::new(gpu, "advected velocity", VELOCITY),
            particles: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particles"),
                size: u64::from(PARTICLES) * PARTICLE_BYTES,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            sparks: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sparks"),
                size: u64::from(SPARKS) * PARTICLE_BYTES,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            motes: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("motes"),
                size: u64::from(MOTES) * PARTICLE_BYTES,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            births: gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("births"),
                size: BIRTH_STEPS * crate::mode::MAX_EMITTERS as u64 * 16,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        }
    }
}
