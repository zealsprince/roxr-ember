//! wgpu zero-initialises every texture and buffer, so the fields start cleared and every particle dark.

use crate::gpu::Gpu;

/// The grid at full detail, in cells a side.
pub const N: u32 = 160;

pub const SPHERE_RADIUS: f32 = 0.08;

/// 4M at 32 bytes is exactly the 128 MiB storage binding every device allows.
pub const PARTICLES: u32 = 1 << 22;

/// Must match `Particle` in `sim_particles.wgsl`.
pub const PARTICLE_BYTES: u64 = 32;

pub const SPARKS: u32 = 1 << 16;

pub const MOTES: u32 = 1 << 14;

/// Must equal the sim's `LIFETIMES`.
pub const BIRTH_STEPS: u64 = 2880;

pub const VELOCITY: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

pub const SMOKE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

pub const SCALAR: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

pub struct Volume {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

impl Volume {
    fn new(gpu: &Gpu, label: &str, format: wgpu::TextureFormat, n: u32) -> Volume {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: n,
                height: n,
                depth_or_array_layers: n,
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

pub struct Pair {
    volumes: [Volume; 2],
    front: usize,
}

impl Pair {
    fn new(gpu: &Gpu, label: &str, format: wgpu::TextureFormat, n: u32) -> Pair {
        Pair {
            volumes: [
                Volume::new(gpu, &format!("{label} a"), format, n),
                Volume::new(gpu, &format!("{label} b"), format, n),
            ],
            front: 0,
        }
    }

    pub fn read(&self) -> &Volume {
        &self.volumes[self.front]
    }

    pub fn write(&self) -> &Volume {
        &self.volumes[1 - self.front]
    }

    pub fn swap(&mut self) {
        self.front = 1 - self.front;
    }
}

pub struct Fields {
    /// Cells a side.
    pub n: u32,
    pub velocity: Pair,
    pub smoke: Pair,
    pub pressure: Pair,
    pub divergence: Pair,
    pub advected: Volume,
    pub advected_velocity: Volume,
    pub particles: wgpu::Buffer,
    pub sparks: wgpu::Buffer,
    pub motes: wgpu::Buffer,
    pub births: wgpu::Buffer,
}

impl Fields {
    pub fn new(gpu: &Gpu) -> Fields {
        Fields::sized(gpu, N)
    }

    pub fn sized(gpu: &Gpu, n: u32) -> Fields {
        Fields {
            n,
            velocity: Pair::new(gpu, "velocity", VELOCITY, n),
            smoke: Pair::new(gpu, "smoke", SMOKE, n),
            pressure: Pair::new(gpu, "pressure", SCALAR, n),
            divergence: Pair::new(gpu, "divergence", SCALAR, n),
            advected: Volume::new(gpu, "advected", SMOKE, n),
            advected_velocity: Volume::new(gpu, "advected velocity", VELOCITY, n),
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
