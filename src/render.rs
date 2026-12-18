//! wgpu puts no barrier between dispatches in one pass, so each compute step is a pass of its own.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::camera::Camera;
use crate::drive::Drive;
use crate::fields::{Fields, MOTES, N, PARTICLES, SPARKS, SPHERE_RADIUS};
use crate::gpu::Gpu;
use crate::mode::{MAX_EMITTERS, Mode, Moment, View};
use crate::readback::Output;
use crate::sim::{Emitter, Focus};
use crate::theme::{EXPOSURE, Look};

const BLOOM_LEVELS: usize = 5;

const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

const FRAME: f32 = 1.0 / 60.0;

const FLASH_DECAY: f32 = 0.8;

/// The march's step, in cells.
const STEP: f32 = 1.5;

const EMISSION: f32 = 3.0;

const FLASH_EMISSION: f32 = 3.0;

const EMISSION_EXPONENT: f32 = 2.0;

const RAMP_SCALE: f32 = 0.9;

const FIRE_LIGHT: f32 = 0.6;

const VENT_LIGHT: f32 = 0.5;

const VENT_GLOW: f32 = 2.2;

const ALBEDO: f32 = 0.6;

const EXTINCTION: f32 = 9.0;

const PARTICLE_WEIGHT: f32 = 0.05;

const DENSITY_GLOW: f32 = 2.6;

const WHITE_FROM: f32 = 1.2;
const WHITE_GAIN: f32 = 1.2;

const VEIL: f32 = 0.3;

const STREAK: f32 = 0.012;

const PARTICLE_RAMP: f32 = 0.9;

const FADE: (f32, f32) = (0.37, 0.485);

const BLOOM_THRESHOLD: f32 = 0.9;
const BLOOM_KNEE: f32 = 0.5;

const BLOOM: f32 = 0.06;
const FLASH_BLOOM: f32 = 0.06;

const BLAST_FLASH: f32 = 3.0;

const RECOLOUR_EASE: f32 = 2.5;

const INK_EXTINCTION: f32 = 110.0;

const INK_KEY: f32 = 2.2;
const INK_AMBIENT: f32 = 0.07;

const INK_LIGHTNESS: f32 = 0.5;

const INK_COVER: f32 = 0.6;

const INK_FORWARD: f32 = 0.35;

const INK_LIGHT: [f32; 3] = [-0.8, 0.55, 0.3];

/// How far up from the reef's floor a growth comes out of the dark.
const REEF_FOOT: f32 = 0.12;

const REEF_RAYS: f32 = 1.0;

const SPARK_WEIGHT: f32 = 0.7;

const SPARK_STREAK: f32 = 2.5;

const SPARK_RAMP: f32 = 1.0;

const WAVE_GLOW: f32 = 0.9;

const LENS: f32 = 0.05;

const THROAT: f32 = 0.1;

const PHOTON_RING: f32 = 0.5;
const PHOTON_KICK: f32 = 1.5;

const MOTE_WEIGHT: f32 = 0.12;
const MOTE_TWINKLE: f32 = 2.0;

const HOVER_REACH: f32 = 0.07;

const MOTE_STREAK: f32 = 0.004;

const NEAR: (f32, f32) = (0.4, 0.62);

const INSIDE_PIXEL_AT: f32 = 0.5;

const CIRCUIT_REPEAT: f32 = crate::circuit::FOLD;

const DOF_LAYERS: [f32; 3] = [0.004, 0.011, 0.026];

const DOF_SHARP: f32 = 0.7;

const DOF_TEXELS: f32 = 2.5;

const DOF_LEAN: u32 = 1600;

const FOCUS_EASE: f32 = 0.6;

const APERTURE_EASE: f32 = 0.5;

const DOF_BREATHE: f32 = 0.2;

const FOCUS_NEAREST: f32 = 0.05;

const CUE_FARTHEST: f32 = 0.5;

/// How fast a bolt's light on the smoke dies away, in seconds.
const BOLT_FADE: f32 = 0.15;

const CHANGE_DIP: f32 = 1.0;

const CHANGE_HAZE: f32 = 4.0;
const CHANGE_OLD: f32 = 0.8;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Calm {
    particles: f32,
    veil: f32,
    white: f32,
    emission: f32,
    bloom: f32,
    flash: f32,
    ring: f32,
    motes: f32,
    twinkle: f32,
    shimmer: f32,
    tip: f32,
}

impl Calm {
    const PANEL: Calm = Calm {
        particles: 1.0,
        veil: 1.0,
        white: 1.0,
        emission: 1.0,
        bloom: 1.0,
        flash: 1.0,
        ring: 1.0,
        motes: 1.0,
        twinkle: 1.0,
        shimmer: 1.0,
        tip: 1.0,
    };

    const BACKDROP: Calm = Calm {
        particles: 0.55,
        veil: 1.6,
        white: 0.35,
        emission: 0.7,
        bloom: 0.5,
        flash: 0.3,
        ring: 0.6,
        motes: 0.5,
        twinkle: 0.3,
        shimmer: 0.0,
        tip: 0.5,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Roots {
    Sphere = 0,
    Jets = 1,
    Open = 2,
    None = 3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Style {
    orb: f32,
    lit: bool,
    roots: Roots,
    core: f32,
    albedo: f32,
    particles: f32,
    emission: f32,
    veil: f32,
    bloom: f32,
    vignette: f32,
    white: f32,
    shoulder: f32,
    knee: f32,
    ramp: f32,
    heart: f32,
    /// How bright sparks draw, when it isn't the particles' weight.
    sparks: Option<f32>,
    motes: (f32, f32),
    /// The motes fall as rain: long cool streaks that light up with a bolt.
    rain: bool,
    lens: f32,
    print: Print,
    repeat: f32,
    sight: f32,
    near: (f32, f32),
    fade: (f32, f32),
    shimmer: f32,
    tip: (f32, f32),
    depth: Option<Depth>,
    smoke: Option<Smoke>,
    /// Water with a floor this far below the camera: what's drawn fades to nothing over the
    /// second number's height above it, so a growth's foot is lost in the dark.
    floor: Option<(f32, f32)>,
    /// How bright the shafts of light falling through the water are.
    rays: f32,
}

/// Smoke shaded like ink's: lit through itself from `from`, so a billow has a lit side and a dark one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Smoke {
    light: f32,
    body: f32,
    shadow: f32,
    thick: f32,
    from: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Depth {
    subject: Subject,
    aperture: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Subject {
    Body,
    Jets,
    Ahead(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Print {
    ink: f32,
    grey: f32,
    core: f32,
    body: f32,
    bleed: f32,
}

impl Print {
    const SHARED: Print = Print {
        ink: 2.6,
        grey: 0.12,
        core: 1.6,
        body: 0.92,
        bleed: 0.6,
    };
}

impl Style {
    fn of(mode: Mode) -> Style {
        let shared = Style {
            orb: 0.0,
            lit: false,
            roots: Roots::Sphere,
            core: 0.0,
            albedo: 1.0,
            particles: 1.0,
            emission: 1.0,
            veil: 1.0,
            bloom: 1.0,
            vignette: 0.35,
            white: 1.0,
            shoulder: 0.0,
            knee: 0.0,
            ramp: 1.0,
            heart: 1.0,
            sparks: None,
            motes: (MOTE_WEIGHT, MOTE_STREAK),
            rain: false,
            lens: 0.0,
            print: Print::SHARED,
            repeat: 0.0,
            sight: 0.0,
            near: NEAR,
            fade: FADE,
            shimmer: 0.0,
            tip: (0.0, 0.1),
            depth: None,
            smoke: None,
            floor: None,
            rays: 0.0,
        };

        match mode {
            Mode::Jets => Style {
                lens: LENS,
                print: Print {
                    body: 0.85,
                    ..Print::SHARED
                },
                ..shared
            },
            Mode::Row => Style {
                roots: Roots::None,
                emission: 0.8,
                veil: 0.8,
                particles: 1.0,
                knee: 0.3,
                near: (0.0, 0.02),
                smoke: Some(Smoke {
                    light: 1.2,
                    body: 0.06,
                    shadow: 60.0,
                    thick: 6.0,
                    from: Vec3::new(0.0, -1.0, 0.35),
                }),
                ..shared
            },
            Mode::Vortex => Style {
                roots: Roots::Open,
                motes: (2.5 * MOTE_WEIGHT, 6.0 * MOTE_STREAK),
                ..shared
            },
            Mode::Ribbons => Style {
                roots: Roots::Jets,
                depth: Some(Depth {
                    subject: Subject::Jets,
                    aperture: 0.025,
                }),
                particles: 0.6,
                shoulder: 0.9,
                white: 0.5,
                bloom: 1.0,
                print: Print {
                    ink: 2.3,
                    bleed: 0.4,
                    ..Print::SHARED
                },
                ..shared
            },
            Mode::Rings => Style {
                orb: 0.3,
                heart: 0.3,
                roots: Roots::None,
                particles: 1.6,
                shoulder: 0.35,
                knee: 2.0,
                white: 0.1,
                ramp: 0.75,
                print: Print {
                    ink: 2.2,
                    core: 1.0,
                    body: 0.55,
                    ..Print::SHARED
                },
                ..shared
            },
            Mode::Head => Style {
                roots: Roots::Jets,
                core: 1.0,
                depth: Some(Depth {
                    subject: Subject::Body,
                    aperture: 0.03,
                }),
                particles: 1.4,
                emission: 1.2,
                bloom: 1.4,
                print: Print {
                    bleed: 0.45,
                    ..Print::SHARED
                },
                ..shared
            },
            Mode::Circuit => Style {
                roots: Roots::None,
                depth: Some(Depth {
                    subject: Subject::Ahead(0.1),
                    aperture: 0.022,
                }),
                repeat: CIRCUIT_REPEAT,
                sight: 0.48 * CIRCUIT_REPEAT,
                veil: 0.0,
                near: (0.0, 0.05),
                fade: (2.0, 3.0),
                particles: 5.0,
                shoulder: 1.1,
                knee: 0.9,
                white: 0.45,
                bloom: 1.3,
                vignette: 0.45,
                tip: (2.5, 0.12),
                print: Print {
                    ink: 2.4,
                    bleed: 0.15,
                    ..Print::SHARED
                },
                ..shared
            },
            Mode::Storm => Style {
                roots: Roots::None,
                depth: Some(Depth {
                    subject: Subject::Ahead(0.25),
                    aperture: 0.01,
                }),
                repeat: 1.0,
                sight: 0.6,
                veil: 0.2,
                near: (0.15, 0.28),
                fade: (2.0, 3.0),
                // The clouds are gas: their particles drew as stray embers.
                particles: 0.0,
                sparks: Some(4.0),
                shoulder: 1.0,
                knee: 0.1,
                white: 0.6,
                bloom: 1.5,
                albedo: 0.7,
                smoke: Some(Smoke {
                    light: 1.8,
                    body: 0.3,
                    shadow: 70.0,
                    thick: 4.0,
                    from: Vec3::new(-0.3, 1.0, 0.2),
                }),
                print: Print {
                    ink: 2.3,
                    bleed: 0.3,
                    ..Print::SHARED
                },
                motes: (3.0 * MOTE_WEIGHT, 25.0 * MOTE_STREAK),
                rain: true,
                ..shared
            },
            Mode::Mandala => Style {
                roots: Roots::None,
                particles: 3.0,
                knee: 0.3,
                shoulder: 1.0,
                white: 0.5,
                bloom: 1.4,
                veil: 0.5,
                print: Print {
                    ink: 2.3,
                    bleed: 0.3,
                    ..Print::SHARED
                },
                ..shared
            },
            Mode::Swarm => Style {
                roots: Roots::None,
                depth: Some(Depth {
                    subject: Subject::Body,
                    aperture: 0.01,
                }),
                particles: 0.7,
                knee: 0.6,
                shoulder: 1.0,
                white: 0.5,
                bloom: 1.2,
                veil: 0.4,
                print: Print {
                    ink: 2.3,
                    bleed: 0.3,
                    ..Print::SHARED
                },
                ..shared
            },
            Mode::Reef => Style {
                roots: Roots::None,
                depth: Some(Depth {
                    subject: Subject::Ahead(0.25),
                    aperture: 0.014,
                }),
                repeat: 1.0,
                sight: 0.42,
                veil: 0.0,
                near: (0.04, 0.12),
                fade: (2.0, 3.0),
                particles: 2.5,
                shoulder: 0.6,
                knee: 0.6,
                white: 0.1,
                bloom: 0.7,
                vignette: 0.4,
                tip: (1.2, 0.12),
                motes: (3.0 * MOTE_WEIGHT, MOTE_STREAK),
                print: Print {
                    ink: 2.4,
                    bleed: 0.2,
                    ..Print::SHARED
                },
                floor: Some((crate::reef::ROOT_DEPTH, REEF_FOOT)),
                rays: REEF_RAYS,
                ..shared
            },
            Mode::Tendrils => Style {
                roots: Roots::None,
                depth: Some(Depth {
                    subject: Subject::Ahead(0.2),
                    aperture: 0.015,
                }),
                repeat: 1.0,
                sight: 0.6,
                veil: 0.0,
                near: (0.04, 0.12),
                fade: (2.0, 3.0),
                particles: 6.0,
                shoulder: 1.1,
                knee: 0.6,
                white: 0.45,
                bloom: 1.3,
                tip: (2.0, 0.12),
                print: Print {
                    ink: 2.4,
                    bleed: 0.2,
                    ..Print::SHARED
                },
                ..shared
            },
            Mode::Fission => Style {
                roots: Roots::None,
                depth: Some(Depth {
                    subject: Subject::Ahead(0.2),
                    aperture: 0.012,
                }),
                repeat: 1.0,
                sight: 0.6,
                near: (0.06, 0.16),
                fade: (2.0, 3.0),
                particles: 10.0,
                shoulder: 1.0,
                knee: 0.05,
                white: 0.5,
                bloom: 1.3,
                veil: 0.5,
                albedo: 0.6,
                smoke: Some(Smoke {
                    light: 1.4,
                    body: 0.08,
                    shadow: 50.0,
                    thick: 4.0,
                    from: Vec3::new(-0.5, 0.8, 0.3),
                }),
                print: Print {
                    ink: 2.3,
                    bleed: 0.3,
                    ..Print::SHARED
                },
                ..shared
            },
            Mode::Ink => Style {
                lit: true,
                roots: Roots::None,
                particles: 0.0,
                motes: (0.0, MOTE_STREAK),
                bloom: 0.0,
                vignette: 0.15,
                fade: (0.42, 0.49),
                ..shared
            },
        }
    }
}

/// Must match `Params` in `draw_common.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    inverse_view_projection: [[f32; 4]; 4],
    view_projection: [[f32; 4]; 4],
    eye: [f32; 4],
    size: [u32; 2],
    frame: u32,
    emitter_count: u32,
    radius: f32,
    flash: f32,
    spin: f32,
    level: f32,
    sphere: [f32; 4],
    shape: [f32; 4],
    flame: [f32; 4],
    bloom: [f32; 4],
    post: [f32; 4],
    particle: [f32; 4],
    resolve: [f32; 4],
    fade: [f32; 4],
    emitters: [[f32; 4]; MAX_EMITTERS],
    colours: [[f32; 4]; MAX_EMITTERS],
    back: [[f32; 4]; 2],
    scene: [f32; 4],
    focus: [f32; 4],
    glow: [f32; 4],
    key: [f32; 4],
    ink: [f32; 4],
    strands: [f32; 4],
    ground: [f32; 4],
    print: [f32; 4],
    pulse: [f32; 4],
    waves: [[f32; 4]; 2],
    sparks: [f32; 4],
    lens: [f32; 4],
    motes: [f32; 4],
    hand: [f32; 4],
    space: [f32; 4],
    extra: [f32; 4],
    dof: [f32; 4],
    dof_layers: [f32; 4],
    dof_scale: [f32; 4],
    change: [f32; 4],
    burn: [f32; 4],
    burn_look: [f32; 4],
    hits: [[f32; 4]; MAX_EMITTERS * crate::glow::HITS],
    hues: [[f32; 4]; crate::theme::STOPS],
    bands: [[f32; 4]; MAX_EMITTERS],
    smoke: [f32; 4],
    smoke_light: [f32; 4],
    bolt_from: [f32; 4],
    bolt_to: [f32; 4],
    water: [f32; 4],
}

struct Image {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl Image {
    fn new(gpu: &Gpu, label: &str, width: u32, height: u32) -> Image {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());

        Image {
            _texture: texture,
            view,
            width,
            height,
        }
    }
}

struct Step<'a> {
    label: &'static str,
    pipeline: &'a wgpu::ComputePipeline,
    group: &'a wgpu::BindGroup,
    groups: [u32; 3],
}

fn tiles(width: u32, height: u32) -> [u32; 3] {
    [width.div_ceil(8), height.div_ceil(8), 1]
}

fn bloom_sizes(width: u32, height: u32) -> Vec<(u32, u32)> {
    let mut sizes = Vec::with_capacity(BLOOM_LEVELS);
    let (mut w, mut h) = (width, height);
    while sizes.len() < BLOOM_LEVELS && (w > 1 || h > 1) {
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        sizes.push((w, h));
    }
    if sizes.is_empty() {
        sizes.push((1, 1));
    }
    sizes
}

fn default_emitters() -> Vec<Emitter> {
    let moment = Moment {
        radius: SPHERE_RADIUS,
        ..Moment::default()
    };
    Mode::Jets
        .places(&moment)
        .into_iter()
        .map(|place| Emitter {
            origin: place.origin,
            direction: place.direction,
            energy: 0.3,
            colour: Look::DEFAULT.jet(place.at),
            glow: 1.0,
            tint: 1.0,
        })
        .collect()
}

struct Pipelines {
    light: wgpu::ComputePipeline,
    shadow: wgpu::ComputePipeline,
    march: wgpu::ComputePipeline,
    prefilter: wgpu::ComputePipeline,
    down: wgpu::ComputePipeline,
    up: wgpu::ComputePipeline,
    post: wgpu::ComputePipeline,
    particles: wgpu::RenderPipeline,
    sparks: wgpu::RenderPipeline,
    motes: wgpu::RenderPipeline,
    veil_across: wgpu::ComputePipeline,
    veil_down: wgpu::ComputePipeline,
    particles_layered: wgpu::RenderPipeline,
    sparks_layered: wgpu::RenderPipeline,
    motes_layered: wgpu::RenderPipeline,
    resolve: wgpu::ComputePipeline,
    shrink: [wgpu::ComputePipeline; 2],
    blur: [wgpu::ComputePipeline; 3],
    veil_sum: wgpu::ComputePipeline,
}

struct Layers {
    density: [Image; 3],
    fine: [Image; 3],
    coarse: [Image; 2],
    blurred: [Image; 3],
    scales: [u32; 3],
    resolve_group: wgpu::BindGroup,
    shrink_groups: [wgpu::BindGroup; 2],
    blur_groups: [wgpu::BindGroup; 3],
    veil_group: wgpu::BindGroup,
}

impl Layers {
    fn new(
        gpu: &Gpu,
        pipes: &Pipelines,
        params: &wgpu::Buffer,
        sharp: &Image,
        half: &Image,
        (width, height): (u32, u32),
    ) -> Layers {
        let scales = layer_scales(height);
        let density = ["near", "mid", "far"]
            .map(|name| Image::new(gpu, &format!("draw dof {name} layer"), width, height));
        let working = |k: usize| {
            (
                width.div_ceil(scales[k]).max(1),
                height.div_ceil(scales[k]).max(1),
            )
        };
        let fine = std::array::from_fn(|_| {
            let (w, h) = working(0);
            Image::new(gpu, "draw dof lit", w, h)
        });
        let coarse = std::array::from_fn(|k| {
            let (w, h) = working(k + 1);
            Image::new(gpu, "draw dof lit coarse", w, h)
        });
        let blurred = std::array::from_fn(|k| {
            let (w, h) = working(k);
            Image::new(gpu, "draw dof blurred", w, h)
        });

        fn view(image: &Image) -> wgpu::BindingResource<'_> {
            wgpu::BindingResource::TextureView(&image.view)
        }
        let resolve_group = bind_at(
            gpu,
            &pipes.resolve,
            &[
                (0, params.as_entire_binding()),
                (1, view(&fine[0])),
                (2, view(&fine[1])),
                (3, view(&fine[2])),
                (8, view(sharp)),
                (9, view(&density[0])),
                (10, view(&density[1])),
                (11, view(&density[2])),
            ],
        );
        let shrink_groups = std::array::from_fn(|k| {
            bind_at(
                gpu,
                &pipes.shrink[k],
                &[
                    (0, params.as_entire_binding()),
                    (4, view(&fine[k + 1])),
                    (5, view(&coarse[k])),
                ],
            )
        });

        let sources = [&fine[0], &coarse[0], &coarse[1]];
        let blur_groups = std::array::from_fn(|k| {
            bind_at(
                gpu,
                &pipes.blur[k],
                &[
                    (0, params.as_entire_binding()),
                    (6, view(sources[k])),
                    (7, view(&blurred[k])),
                ],
            )
        });
        let veil_group = bind_at(
            gpu,
            &pipes.veil_sum,
            &[
                (8, view(sharp)),
                (9, view(&density[0])),
                (10, view(&density[1])),
                (11, view(&density[2])),
                (12, view(half)),
            ],
        );

        Layers {
            density,
            fine,
            coarse,
            blurred,
            scales,
            resolve_group,
            shrink_groups,
            blur_groups,
            veil_group,
        }
    }
}

fn layer_scales(height: u32) -> [u32; 3] {
    DOF_LAYERS.map(|share| {
        let texels = share * height as f32 / DOF_TEXELS;
        let mut scale = 2;
        while scale < 16 && (scale * 2) as f32 <= texels {
            scale *= 2;
        }
        scale
    })
}

fn bind_at(
    gpu: &Gpu,
    pipeline: &wgpu::ComputePipeline,
    resources: &[(u32, wgpu::BindingResource)],
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry> = resources
        .iter()
        .map(|(binding, resource)| wgpu::BindGroupEntry {
            binding: *binding,
            resource: resource.clone(),
        })
        .collect();

    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    })
}

struct Targets {
    output: Output,
    hdr: Image,
    down: Vec<Image>,
    up: Vec<Image>,
    density: Image,
    density_half: Image,
    density_quarter: Image,
    veil_across: Image,
    veil: Image,

    prefilter_group: wgpu::BindGroup,
    down_groups: Vec<wgpu::BindGroup>,
    up_groups: Vec<wgpu::BindGroup>,
    post_group: wgpu::BindGroup,
    veil_groups: [wgpu::BindGroup; 4],
    lent_group: Option<wgpu::BindGroup>,
    layers: Option<Layers>,
}

impl Targets {
    fn new(
        gpu: &Gpu,
        pipes: &Pipelines,
        params: &wgpu::Buffer,
        filtered: &wgpu::Sampler,
        (width, height): (u32, u32),
        lent: Option<&wgpu::TextureView>,
        layered: bool,
    ) -> Targets {
        let output = Output::new(gpu, width, height);
        let hdr = Image::new(gpu, "draw hdr", width, height);
        let down: Vec<Image> = bloom_sizes(width, height)
            .into_iter()
            .map(|(w, h)| Image::new(gpu, "draw bloom down", w, h))
            .collect();

        let up: Vec<Image> = down[..down.len() - 1]
            .iter()
            .map(|level| Image::new(gpu, "draw bloom up", level.width, level.height))
            .collect();

        let density = Image::new(gpu, "draw density", width, height);
        let (half_w, half_h) = ((width / 2).max(1), (height / 2).max(1));
        let (quarter_w, quarter_h) = ((width / 4).max(1), (height / 4).max(1));
        let density_half = Image::new(gpu, "draw density half", half_w, half_h);
        let density_quarter = Image::new(gpu, "draw density quarter", quarter_w, quarter_h);
        let veil_across = Image::new(gpu, "draw veil across", quarter_w, quarter_h);
        let veil = Image::new(gpu, "draw veil", quarter_w, quarter_h);

        let view = wgpu::BindingResource::TextureView;

        let chain = |pipeline: &wgpu::ComputePipeline, from: &Image, to: &Image| {
            gpu.bind(
                pipeline,
                &[
                    params.as_entire_binding(),
                    wgpu::BindingResource::TextureView(&from.view),
                    wgpu::BindingResource::Sampler(filtered),
                    wgpu::BindingResource::TextureView(&to.view),
                ],
            )
        };
        let blur = |pipeline: &wgpu::ComputePipeline, from: &Image, to: &Image| {
            gpu.bind(
                pipeline,
                &[
                    wgpu::BindingResource::TextureView(&from.view),
                    wgpu::BindingResource::Sampler(filtered),
                    wgpu::BindingResource::TextureView(&to.view),
                ],
            )
        };
        let veil_groups = [
            chain(&pipes.down, &density, &density_half),
            chain(&pipes.down, &density_half, &density_quarter),
            blur(&pipes.veil_across, &density_quarter, &veil_across),
            blur(&pipes.veil_down, &veil_across, &veil),
        ];

        let prefilter_group = gpu.bind(
            &pipes.prefilter,
            &[
                params.as_entire_binding(),
                view(&hdr.view),
                wgpu::BindingResource::Sampler(filtered),
                view(&down[0].view),
            ],
        );
        let down_groups = down
            .windows(2)
            .map(|pair| {
                gpu.bind(
                    &pipes.down,
                    &[
                        params.as_entire_binding(),
                        view(&pair[0].view),
                        wgpu::BindingResource::Sampler(filtered),
                        view(&pair[1].view),
                    ],
                )
            })
            .collect();
        let up_groups = (0..up.len())
            .map(|i| {
                let smaller = up.get(i + 1).unwrap_or(&down[i + 1]);
                gpu.bind(
                    &pipes.up,
                    &[
                        params.as_entire_binding(),
                        view(&smaller.view),
                        wgpu::BindingResource::Sampler(filtered),
                        view(&up[i].view),
                        view(&down[i].view),
                    ],
                )
            })
            .collect();

        let bloom = up.first().unwrap_or(&down[0]);
        let post = |into: &wgpu::TextureView| {
            gpu.bind(
                &pipes.post,
                &[
                    params.as_entire_binding(),
                    wgpu::BindingResource::TextureView(&hdr.view),
                    wgpu::BindingResource::TextureView(&bloom.view),
                    wgpu::BindingResource::Sampler(filtered),
                    wgpu::BindingResource::TextureView(into),
                ],
            )
        };
        let post_group = post(&output.view);
        let lent_group = lent.map(post);
        let layers = layered
            .then(|| Layers::new(gpu, pipes, params, &density, &density_half, (width, height)));

        Targets {
            output,
            hdr,
            down,
            up,
            density,
            density_half,
            density_quarter,
            veil_across,
            veil,
            prefilter_group,
            down_groups,
            up_groups,
            post_group,
            veil_groups,
            lent_group,
            layers,
        }
    }
}

pub struct Render {
    gpu: Gpu,
    cells: u32,
    params: wgpu::Buffer,
    filtered: wgpu::Sampler,
    pipes: Pipelines,
    _light_texture: wgpu::Texture,
    light: wgpu::TextureView,
    targets: Targets,
    lent: Option<wgpu::TextureView>,

    timer: Option<Timer>,

    emitters: Vec<Emitter>,
    radius: f32,
    fade: f32,
    style: Style,
    focus: Option<Focus>,
    look: Look,
    holding: bool,
    held: Option<Params>,
    frame: u32,
    clock: f32,
    flash: f32,
    level: f32,
    waves: [[f32; 4]; 2],
    ring: u32,
    lifetime: u32,
    sparks: bool,
    motes: bool,
    touch: crate::hand::Touch,
    burn: Option<(crate::glow::Glow, Vec<[f32; 4]>)>,
    resting: bool,
    blast: f32,
    cue: Option<Vec3>,
    bolt: Option<(Vec3, Vec3, f32)>,
    bands_to: [[f32; 2]; MAX_EMITTERS],
    bands: [[f32; 2]; MAX_EMITTERS],

    depth: f32,
    focus_depth: f32,
    aperture: f32,
    blank: Image,
    mode: Mode,
    change: Option<Change>,
    calm: Calm,
}

#[derive(Clone, Copy, Debug)]
struct Change {
    since: f32,
    dip: f32,
    haze: f32,
    old: f32,
    near: (f32, f32),
}

impl Change {
    fn through(&self, seconds: f32) -> f32 {
        if seconds <= 0.0 {
            return 1.0;
        }
        let t = (self.since / seconds).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    fn over(&self) -> bool {
        self.since >= self.dip.max(self.haze).max(self.old)
    }
}

impl Render {
    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Render {
        Render::sized(gpu, width, height, N)
    }

    /// `cells` has to be the size of the fields this draws.
    pub fn sized(gpu: &Gpu, width: u32, height: u32, cells: u32) -> Render {
        let cell = 1.0 / cells as f32;
        let light_cells = cells / 2;

        let common = format!(
            "const CELL: f32 = {cell:?};\n{}",
            include_str!("shaders/draw_common.wgsl")
        );
        let shader = |pass: &str| format!("{common}\n{pass}");
        let light_source = shader(include_str!("shaders/draw_light.wgsl"));
        let march_source = shader(include_str!("shaders/draw_march.wgsl"));
        let bloom_source = shader(include_str!("shaders/draw_bloom.wgsl"));
        let post_source = shader(include_str!("shaders/draw_post.wgsl"));
        let dof_source = shader(include_str!("shaders/draw_dof.wgsl"));

        let veil_source = include_str!("shaders/draw_veil.wgsl");

        let pipes = Pipelines {
            light: gpu.compute("draw light", &light_source, "main"),
            shadow: gpu.compute("draw shadow", &light_source, "shadow"),
            march: gpu.compute("draw march", &march_source, "main"),
            prefilter: gpu.compute("draw bloom prefilter", &bloom_source, "prefilter"),
            down: gpu.compute("draw bloom down", &bloom_source, "down"),
            up: gpu.compute("draw bloom up", &bloom_source, "up"),
            post: gpu.compute("draw post", &post_source, "main"),
            particles: particle_pipeline(
                gpu,
                &shader(include_str!("shaders/draw_particles.wgsl")),
                "vs",
            ),
            sparks: particle_pipeline(
                gpu,
                &shader(include_str!("shaders/draw_particles.wgsl")),
                "vs_sparks",
            ),
            motes: particle_pipeline(
                gpu,
                &shader(include_str!("shaders/draw_particles.wgsl")),
                "vs_motes",
            ),
            veil_across: gpu.compute("draw veil across", veil_source, "across"),
            veil_down: gpu.compute("draw veil down", veil_source, "down"),
            particles_layered: layered_pipeline(
                gpu,
                &shader(include_str!("shaders/draw_particles.wgsl")),
                "vs",
            ),
            sparks_layered: layered_pipeline(
                gpu,
                &shader(include_str!("shaders/draw_particles.wgsl")),
                "vs_sparks",
            ),
            motes_layered: layered_pipeline(
                gpu,
                &shader(include_str!("shaders/draw_particles.wgsl")),
                "vs_motes",
            ),
            resolve: gpu.compute("draw dof resolve", &dof_source, "resolve"),
            shrink: ["shrink_mid", "shrink_far"]
                .map(|entry| gpu.compute("draw dof shrink", &dof_source, entry)),
            blur: ["blur_near", "blur_mid", "blur_far"]
                .map(|entry| gpu.compute("draw dof blur", &dof_source, entry)),
            veil_sum: gpu.compute("draw dof veil", &dof_source, "veil_sum"),
        };

        let params = gpu.uniform("draw params", &Params::zeroed());
        let filtered = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("draw linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let light_texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("draw light"),
            size: wgpu::Extent3d {
                width: light_cells,
                height: light_cells,
                depth_or_array_layers: light_cells,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: HDR,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let light = light_texture.create_view(&Default::default());

        let targets = Targets::new(
            gpu,
            &pipes,
            &params,
            &filtered,
            (width, height),
            None,
            false,
        );

        let timer = gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| Timer::new(gpu));

        Render {
            gpu: gpu.clone(),
            cells,
            timer,
            params,
            filtered,
            pipes,
            _light_texture: light_texture,
            light,
            targets,
            lent: None,
            emitters: default_emitters(),
            radius: SPHERE_RADIUS,
            fade: Mode::Jets.fade_power(),
            style: Style::of(Mode::Jets),
            focus: None,
            look: Look::DEFAULT,
            holding: false,
            held: None,
            frame: 0,
            clock: 0.0,
            flash: 0.0,
            level: 0.0,
            waves: [[0.0; 4]; 2],
            ring: 0,
            lifetime: 1,
            sparks: false,
            motes: false,
            touch: crate::hand::Touch::default(),
            burn: None,
            resting: false,
            blast: 0.0,
            cue: None,
            bolt: None,
            bands_to: [[0.0; 2]; MAX_EMITTERS],
            bands: [[0.0; 2]; MAX_EMITTERS],
            depth: 0.0,
            focus_depth: 0.0,
            aperture: 0.0,
            blank: Image::new(gpu, "draw blank", 1, 1),
            mode: Mode::Jets,
            change: None,
            calm: Calm::PANEL,
        }
    }

    pub fn set_calm(&mut self, on: bool) {
        self.calm = if on { Calm::BACKDROP } else { Calm::PANEL };
    }

    pub fn size(&self) -> (u32, u32) {
        (self.targets.output.width, self.targets.output.height)
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if self.size() == (width, height) {
            return;
        }

        let layered = self.targets.layers.is_some();
        let make = |size, layered| {
            Targets::new(
                &self.gpu,
                &self.pipes,
                &self.params,
                &self.filtered,
                size,
                self.lent.as_ref(),
                layered,
            )
        };
        self.targets = make((1, 1), false);
        let _ = self.gpu.device.poll(wgpu::PollType::Poll);
        self.targets = make((width, height), layered);

        if let Some(held) = &mut self.held {
            held.size = [width, height];
        }
    }

    pub fn set_emitters(&mut self, emitters: &[Emitter]) {
        self.emitters.clear();
        self.emitters
            .extend(emitters.iter().take(MAX_EMITTERS).copied());
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if mode != self.mode && self.frame > 0 {
            let (from, to) = (self.mode.view(), mode.view());
            let inside = from.flies() || to.flies();
            let close = matches!(to, View::Inside | View::Near | View::Fly);
            self.change = Some(Change {
                since: 0.0,
                dip: if inside { CHANGE_DIP } else { 0.0 },
                haze: if close { CHANGE_HAZE } else { 0.0 },
                old: if close { CHANGE_OLD } else { 0.0 },
                near: self.style.near,
            });
        }
        self.mode = mode;
        self.radius = mode.sphere(SPHERE_RADIUS);
        self.fade = mode.fade_power();
        self.style = Style::of(mode);
    }

    pub fn set_focus(&mut self, focus: Option<Focus>) {
        self.focus = focus;
    }

    pub fn follow(&mut self, sim: &crate::sim::Sim) {
        self.set_emitters(sim.emitters());
        self.set_focus(sim.focus());
        self.set_waves(sim.waves(), sim.ring_step(), sim.lifetime());
        self.set_sparks(sim.sparks_flying());
        self.motes = sim.motes_fly();
        self.touch = sim.touching();
        self.burn = sim.glow();
        self.resting = sim.resting();
        self.blast = sim.blast_flash();
        self.cue = sim.cue().map(|cue| cue.point);
        if let Some(bolt) = sim.bolt() {
            self.bolt = Some((bolt.0, bolt.1, 1.0));
        }
        self.bands_to = sim.bands_now();
    }

    pub fn set_waves(&mut self, waves: [[f32; 4]; 2], ring: u32, lifetime: u32) {
        self.waves = waves;
        self.ring = ring;
        self.lifetime = lifetime.max(1);
    }

    pub fn set_sparks(&mut self, flying: bool) {
        self.sparks = flying;
    }

    pub fn hold(&mut self, on: bool) {
        if !on {
            self.held = None;
        }
        self.holding = on;
    }

    pub fn set_look(&mut self, look: &Look) {
        self.look = *look;
    }

    pub fn lend(&mut self, view: &wgpu::TextureView) {
        self.lent = Some(view.clone());
        self.targets = Targets::new(
            &self.gpu,
            &self.pipes,
            &self.params,
            &self.filtered,
            self.size(),
            self.lent.as_ref(),
            self.targets.layers.is_some(),
        );
    }

    pub fn set_depth(&mut self, strength: f32) {
        self.depth = if strength.is_finite() {
            strength.max(0.0)
        } else {
            0.0
        };
    }

    fn layered(&self) -> bool {
        self.aperture > 0.0 && self.targets.layers.is_some()
    }

    fn make_layers(&mut self) {
        if self.targets.layers.is_some() {
            return;
        }
        let size = self.size();
        self.targets = Targets::new(
            &self.gpu,
            &self.pipes,
            &self.params,
            &self.filtered,
            size,
            self.lent.as_ref(),
            true,
        );
        log::info!("depth of field's images made at {}x{}", size.0, size.1);
    }

    pub fn draw(&mut self, fields: &Fields, drive: &Drive, camera: &Camera) -> &wgpu::Buffer {
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.record(&mut encoder, fields, drive, camera);
        self.targets.output.copy(&mut encoder);
        self.gpu.queue.submit([encoder.finish()]);

        &self.targets.output.buffer
    }

    pub fn image(&self) -> &wgpu::TextureView {
        &self.targets.output.view
    }

    pub fn record(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        fields: &Fields,
        drive: &Drive,
        camera: &Camera,
    ) {
        self.record_to(encoder, fields, drive, camera, false);
    }

    pub fn record_lent(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        fields: &Fields,
        drive: &Drive,
        camera: &Camera,
    ) {
        self.record_to(encoder, fields, drive, camera, true);
    }

    fn record_to(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        fields: &Fields,
        drive: &Drive,
        camera: &Camera,
        lent: bool,
    ) {
        let params = match self.held {
            Some(params) => params,
            None => self.advance(drive, camera),
        };
        if self.holding {
            self.held = Some(params);
        }
        if params.dof[3] > 0.0 {
            self.make_layers();
        }
        let params = self.with_scales(params);
        self.gpu
            .queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));

        let smoke = &fields.smoke.read().view;
        let view = wgpu::BindingResource::TextureView;
        let sampler = wgpu::BindingResource::Sampler(&self.filtered);
        let light_pipeline = self.light();
        let light_group = self.gpu.bind(
            light_pipeline,
            &[
                self.params.as_entire_binding(),
                view(smoke),
                sampler.clone(),
                view(&self.light),
            ],
        );

        let blank = &self.blank;
        let (layers, blurred): ([&Image; 3], [&Image; 3]) = match &self.targets.layers {
            Some(layers) if self.layered() => (
                [&layers.density[0], &layers.density[1], &layers.density[2]],
                [&layers.blurred[0], &layers.blurred[1], &layers.blurred[2]],
            ),
            _ => ([blank; 3], [blank; 3]),
        };
        let march_group = self.gpu.bind(
            &self.pipes.march,
            &[
                self.params.as_entire_binding(),
                view(smoke),
                view(&self.light),
                sampler,
                view(&self.targets.hdr.view),
                view(&self.targets.density.view),
                view(&self.targets.veil.view),
                view(&layers[0].view),
                view(&layers[1].view),
                view(&layers[2].view),
                view(&blurred[0].view),
                view(&blurred[1].view),
                view(&blurred[2].view),
            ],
        );

        let layered = self.layered();
        let (particles, sparks, motes) = if layered {
            (
                &self.pipes.particles_layered,
                &self.pipes.sparks_layered,
                &self.pipes.motes_layered,
            )
        } else {
            (&self.pipes.particles, &self.pipes.sparks, &self.pipes.motes)
        };
        let particle_group = self
            .gpu
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("draw particles"),
                layout: &particles.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: fields.particles.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&self.light),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.filtered),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: fields.births.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(&fields.smoke.read().view),
                    },
                ],
            });

        let spark_group = self.sparks.then(|| {
            self.gpu
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("draw sparks"),
                    layout: &sparks.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.params.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: fields.sparks.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&self.light),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.filtered),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&fields.smoke.read().view),
                        },
                    ],
                })
        });

        let mote_group = self.motes.then(|| {
            self.gpu
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("draw motes"),
                    layout: &motes.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.params.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: fields.motes.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&self.light),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.filtered),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&fields.smoke.read().view),
                        },
                    ],
                })
        });

        let post = match &self.targets.lent_group {
            Some(group) if lent => group,
            _ => &self.targets.post_group,
        };

        self.draw_particles(
            encoder,
            &particle_group,
            spark_group.as_ref(),
            mote_group.as_ref(),
        );

        let steps = self.steps(&light_group, &march_group, post, layered);
        let last = steps.len() - 1;
        for (i, step) in steps.iter().enumerate() {
            let timestamp_writes = self.timer.as_ref().and_then(|timer| {
                (i == last).then_some(wgpu::ComputePassTimestampWrites {
                    query_set: &timer.set,
                    beginning_of_pass_write_index: None,
                    end_of_pass_write_index: Some(1),
                })
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some(step.label),
                    timestamp_writes,
                });
                pass.set_pipeline(step.pipeline);
                pass.set_bind_group(0, step.group, &[]);
                let [x, y, z] = step.groups;
                pass.dispatch_workgroups(x, y, z);
            }
        }
        if let Some(timer) = &self.timer {
            encoder.resolve_query_set(&timer.set, 0..QUERIES, &timer.resolve, 0);
            encoder.copy_buffer_to_buffer(&timer.resolve, 0, &timer.read, 0, None);
        }
    }

    fn light(&self) -> &wgpu::ComputePipeline {
        if self.style.lit {
            &self.pipes.shadow
        } else {
            &self.pipes.light
        }
    }

    fn draw_particles(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        group: &wgpu::BindGroup,
        sparks: Option<&wgpu::BindGroup>,
        motes: Option<&wgpu::BindGroup>,
    ) {
        let timestamp_writes = self
            .timer
            .as_ref()
            .map(|timer| wgpu::RenderPassTimestampWrites {
                query_set: &timer.set,
                beginning_of_pass_write_index: Some(0),
                end_of_pass_write_index: Some(2),
            });

        fn attach(view: &wgpu::TextureView) -> Option<wgpu::RenderPassColorAttachment<'_>> {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        }
        let mut attachments = vec![attach(&self.targets.density.view)];
        let layers = self.targets.layers.as_ref().filter(|_| self.layered());
        if let Some(layers) = layers {
            attachments.extend(layers.density.iter().map(|image| attach(&image.view)));
        }
        let (particles, spark_pipe, mote_pipe) = if layers.is_some() {
            (
                &self.pipes.particles_layered,
                &self.pipes.sparks_layered,
                &self.pipes.motes_layered,
            )
        } else {
            (&self.pipes.particles, &self.pipes.sparks, &self.pipes.motes)
        };

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("particles"),
            color_attachments: &attachments,
            timestamp_writes,
            ..Default::default()
        });
        pass.set_pipeline(particles);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..2 * PARTICLES, 0..1);

        if let Some(sparks) = sparks {
            pass.set_pipeline(spark_pipe);
            pass.set_bind_group(0, sparks, &[]);
            pass.draw(0..2 * SPARKS, 0..1);
        }
        if let Some(motes) = motes {
            pass.set_pipeline(mote_pipe);
            pass.set_bind_group(0, motes, &[]);
            pass.draw(0..2 * MOTES, 0..1);
        }
    }

    pub fn timing(&self) -> Option<f64> {
        self.timings().map(|(draw, _)| draw)
    }

    pub fn timings(&self) -> Option<(f64, f64)> {
        let timer = self.timer.as_ref()?;
        let bytes = crate::sim::map(&self.gpu, &timer.read)?;
        let ticks: Vec<u64> = bytemuck::pod_collect_to_vec(&bytes);
        let period = f64::from(self.gpu.queue.get_timestamp_period());
        let ms = |a: u64, b: u64| b.saturating_sub(a) as f64 * period / 1e6;
        Some((ms(ticks[0], ticks[1]), ms(ticks[0], ticks[2])))
    }

    fn steps<'a>(
        &'a self,
        light_group: &'a wgpu::BindGroup,
        march_group: &'a wgpu::BindGroup,
        post_group: &'a wgpu::BindGroup,
        layered: bool,
    ) -> Vec<Step<'a>> {
        let light = (self.cells / 2).div_ceil(4);
        let veil = [
            ("veil half", &self.pipes.down, &self.targets.density_half),
            (
                "veil quarter",
                &self.pipes.down,
                &self.targets.density_quarter,
            ),
            (
                "veil across",
                &self.pipes.veil_across,
                &self.targets.veil_across,
            ),
            ("veil down", &self.pipes.veil_down, &self.targets.veil),
        ];
        let mut steps: Vec<Step<'a>> = veil
            .into_iter()
            .zip(&self.targets.veil_groups)
            .map(|((label, pipeline, image), group)| Step {
                label,
                pipeline,
                group,
                groups: tiles(image.width, image.height),
            })
            .collect();

        let lean = self.targets.output.height > DOF_LEAN;
        if let Some(layers) = self.targets.layers.as_ref().filter(|_| layered) {
            if !lean {
                steps[0] = Step {
                    label: "veil half, every layer",
                    pipeline: &self.pipes.veil_sum,
                    group: &layers.veil_group,
                    groups: tiles(
                        self.targets.density_half.width,
                        self.targets.density_half.height,
                    ),
                };
            }
            steps.push(Step {
                label: "dof resolve",
                pipeline: &self.pipes.resolve,
                group: &layers.resolve_group,
                groups: tiles(layers.fine[0].width, layers.fine[0].height),
            });
            for k in 0..2 {
                steps.push(Step {
                    label: "dof shrink",
                    pipeline: &self.pipes.shrink[k],
                    group: &layers.shrink_groups[k],
                    groups: tiles(layers.coarse[k].width, layers.coarse[k].height),
                });
            }
            for k in 0..3 {
                steps.push(Step {
                    label: "dof blur",
                    pipeline: &self.pipes.blur[k],
                    group: &layers.blur_groups[k],
                    groups: tiles(layers.blurred[k].width, layers.blurred[k].height),
                });
            }
        }

        steps.extend([
            Step {
                label: "light",
                pipeline: self.light(),
                group: light_group,
                groups: [light, light, light],
            },
            Step {
                label: "march",
                pipeline: &self.pipes.march,
                group: march_group,
                groups: tiles(self.targets.hdr.width, self.targets.hdr.height),
            },
            Step {
                label: "bloom prefilter",
                pipeline: &self.pipes.prefilter,
                group: &self.targets.prefilter_group,
                groups: tiles(self.targets.down[0].width, self.targets.down[0].height),
            },
        ]);

        for (group, level) in self.targets.down_groups.iter().zip(&self.targets.down[1..]) {
            steps.push(Step {
                label: "bloom down",
                pipeline: &self.pipes.down,
                group,
                groups: tiles(level.width, level.height),
            });
        }

        for (group, level) in self.targets.up_groups.iter().zip(&self.targets.up).rev() {
            steps.push(Step {
                label: "bloom up",
                pipeline: &self.pipes.up,
                group,
                groups: tiles(level.width, level.height),
            });
        }

        steps.push(Step {
            label: "post",
            pipeline: &self.pipes.post,
            group: post_group,
            groups: tiles(self.targets.output.width, self.targets.output.height),
        });
        steps
    }

    fn advance(&mut self, drive: &Drive, camera: &Camera) -> Params {
        self.frame = self.frame.wrapping_add(1);
        self.clock += FRAME;

        let pulse = if matches!(self.mode, Mode::Fission | Mode::Tendrils | Mode::Storm) {
            (self.blast * BLAST_FLASH).clamp(0.0, BLAST_FLASH)
        } else {
            drive.pulse.clamp(0.0, 1.0)
        };
        self.flash = (self.flash * FLASH_DECAY).max(pulse);

        let ease = 1.0 - (-FRAME / RECOLOUR_EASE).exp();
        for (now, to) in self.bands.iter_mut().zip(&self.bands_to) {
            now[0] += (to[0] - now[0]) * ease;
            now[1] += (to[1] - now[1]) * ease;
        }
        let level = drive.level.clamp(0.0, 1.0);
        let follow = if level > self.level { 0.5 } else { 0.08 };
        self.level += (level - self.level) * follow;
        let calm = self.calm;
        let flash = self.flash * calm.flash;
        let high = drive.high.clamp(0.0, 1.0);

        let spin = drive.phase * 0.6 + self.clock * 0.12;

        let mut emitters = [[0.0; 4]; MAX_EMITTERS];
        let mut colours = [[0.0; 4]; MAX_EMITTERS];
        for (i, emitter) in self.emitters.iter().enumerate() {
            emitters[i] = emitter.origin.extend(emitter.energy.min(2.0)).to_array();
            colours[i] = emitter.colour.extend(0.0).to_array();
        }

        let height = self.targets.output.height as f32;
        let lines = (height / 1080.0).clamp(0.25, 2.0);
        let reach = if camera.inside() {
            INSIDE_PIXEL_AT
        } else {
            camera.eye.length()
        };
        let pixel = 2.0 * (camera.fov() * 0.5).tan() * reach / height;

        let style = self.style;
        let flash_bloom = if style.lit { 0.0 } else { FLASH_BLOOM };
        let bloom = style.bloom * calm.bloom;
        let (focus, glow) = match self.focus {
            Some(f) => (
                f.centre.extend(f.radius).to_array(),
                (f.colour * f.strength).extend(f.strength).to_array(),
            ),
            None => ([0.0; 4], [0.0; 4]),
        };

        let forward = (camera.target - camera.eye).normalize_or(Vec3::NEG_Z);
        let right = forward.cross(camera.up).normalize_or(Vec3::X);
        let up = right.cross(forward);
        let key = (right * INK_LIGHT[0] + up * INK_LIGHT[1] - forward * INK_LIGHT[2]).normalize();

        let extinction = if style.lit {
            INK_EXTINCTION
        } else {
            EXTINCTION
        };

        let ease = |tau: f32| 1.0 - (-FRAME / tau).exp();
        let wanted = match style.depth {
            Some(depth) if !style.lit => depth.aperture * self.depth,
            _ => 0.0,
        };
        self.aperture += (wanted - self.aperture) * ease(APERTURE_EASE);
        if wanted == 0.0 && self.aperture < 1e-4 {
            self.aperture = 0.0;
        }
        if let Some(depth) = style.depth {
            let goal = self
                .cue_depth(camera, forward)
                .unwrap_or_else(|| self.subject_depth(depth.subject, camera, forward));
            if self.focus_depth <= 0.0 {
                self.focus_depth = goal;
            }
            self.focus_depth += (goal - self.focus_depth) * ease(FOCUS_EASE);
        }
        let breath = 1.0 + DOF_BREATHE * (self.level - 0.5);

        if let Some(change) = &mut self.change {
            change.since += FRAME;
        }
        let change = self.change.filter(|c| !c.over());
        self.change = change;
        let (dip, haze, old) = match change {
            Some(c) => (c.through(c.dip), c.through(c.haze), [c.since, c.old]),
            None => (1.0, 1.0, [0.0, 0.0]),
        };
        let near = match change {
            Some(c) if c.haze > 0.0 => {
                let lerp = |a: f32, b: f32| a + (b - a) * haze;
                (lerp(c.near.0, style.near.0), lerp(c.near.1, style.near.1))
            }
            _ => style.near,
        };

        if let Some(bolt) = &mut self.bolt {
            bolt.2 *= (-FRAME / BOLT_FADE).exp();
        }
        self.bolt = self.bolt.filter(|bolt| bolt.2 > 0.01);
        let (bolt_from, bolt_to) = self.bolt.map_or(([0.0; 4], [0.0; 4]), |(a, b, flash)| {
            (a.extend(flash).to_array(), b.extend(0.0).to_array())
        });

        let view_projection = camera.view_projection();
        Params {
            inverse_view_projection: view_projection.inverse().to_cols_array_2d(),
            view_projection: view_projection.to_cols_array_2d(),
            eye: camera.eye.extend(self.clock).to_array(),
            size: [self.targets.output.width, self.targets.output.height],
            frame: self.frame,
            emitter_count: self.emitters.len() as u32,
            radius: self.radius,
            flash,
            spin,
            level: self.level,
            sphere: [
                0.06 + 0.08 * high,
                0.08 + 0.2 * flash,
                0.02,
                STEP * (1.0 / self.cells as f32),
            ],
            shape: [
                extinction * haze,
                (EMISSION + FLASH_EMISSION * flash) * style.emission * calm.emission * haze,
                VENT_LIGHT,
                ALBEDO * style.albedo,
            ],
            flame: [
                EMISSION_EXPONENT,
                RAMP_SCALE,
                FIRE_LIGHT,
                VENT_GLOW * (1.0 + 0.5 * flash),
            ],
            bloom: [
                BLOOM_THRESHOLD,
                BLOOM_KNEE,
                (BLOOM + flash_bloom * flash) * bloom / self.targets.down.len() as f32,
                256.0,
            ],
            post: [EXPOSURE * dip, 1.4 / 255.0, style.vignette, 1.0],
            particle: [
                PARTICLE_WEIGHT * lines * style.particles * calm.particles,
                STREAK,
                1.5 * pixel,
                PARTICLE_RAMP * style.ramp,
            ],
            resolve: [
                DENSITY_GLOW,
                WHITE_FROM,
                WHITE_GAIN * style.white * calm.white,
                VEIL * style.veil * calm.veil,
            ],
            fade: [self.fade, style.fade.0, style.fade.1, self.look.flush],
            emitters,
            colours,
            back: self.look.back.map(|c| c.extend(0.0).to_array()),
            scene: [
                style.orb,
                f32::from(u8::from(style.lit)),
                style.roots as u8 as f32,
                style.core,
            ],
            focus,
            glow: if style.lit { [0.0; 4] } else { glow },
            key: key.extend(INK_KEY).to_array(),
            ink: [INK_AMBIENT, INK_LIGHTNESS, INK_COVER, INK_FORWARD],
            strands: [style.shoulder, style.knee, style.heart, 0.0],
            ground: self
                .look
                .ground
                .extend(if style.lit { 0.0 } else { self.look.paper })
                .to_array(),
            print: [
                style.print.ink,
                style.print.grey,
                style.print.core,
                style.print.bleed,
            ],
            pulse: [
                self.ring as f32,
                self.lifetime as f32,
                WAVE_GLOW,
                style.print.body,
            ],
            waves: self.waves,
            sparks: [
                SPARK_WEIGHT * style.sparks.unwrap_or(style.particles),
                SPARK_STREAK,
                SPARK_RAMP,
                0.0,
            ],
            lens: [
                style.lens,
                self.radius,
                THROAT,
                PHOTON_RING * calm.ring * (1.0 + PHOTON_KICK * (flash + self.level)),
            ],
            motes: [
                style.motes.0 * calm.motes * lines.sqrt(),
                MOTE_TWINKLE * calm.twinkle * high,
                style.motes.1,
                if style.rain { 1.0 } else { 0.0 },
            ],
            hand: [
                self.touch.screen[0],
                self.touch.screen[1],
                self.touch.hover,
                HOVER_REACH,
            ],
            space: [style.repeat, style.sight, near.0, near.1],
            extra: [
                style.shimmer * calm.shimmer * high,
                if self.resting {
                    0.0
                } else {
                    style.tip.0 * calm.tip
                },
                style.tip.1,
                0.0,
            ],
            dof: [
                self.focus_depth,
                self.aperture * breath * height,
                DOF_LAYERS[2] * height,
                f32::from(u8::from(self.aperture > 0.0)),
            ],
            dof_layers: [
                DOF_LAYERS[0] * height,
                DOF_LAYERS[1] * height,
                DOF_LAYERS[2] * height,
                DOF_SHARP,
            ],
            dof_scale: [0.0; 4],
            change: [old[0], old[1], 0.0, 0.0],
            burn: match &self.burn {
                Some((glow, _)) => [
                    glow.cool,
                    glow.floor * calm.particles.sqrt(),
                    glow.speed,
                    glow.reach,
                ],
                None => [0.0; 4],
            },
            burn_look: match &self.burn {
                Some((glow, _)) => [glow.chroma, glow.ramp, glow.fade, 0.0],
                None => [0.0; 4],
            },
            hits: match &self.burn {
                Some((_, hits)) => {
                    std::array::from_fn(|i| hits.get(i).copied().unwrap_or([0.0; 4]))
                }
                None => [[0.0; 4]; MAX_EMITTERS * crate::glow::HITS],
            },
            hues: self.look.hues(),
            bands: self.bands.map(|ab| [ab[0], ab[1], 0.0, 0.0]),
            smoke: match style.smoke {
                Some(smoke) if !style.lit => [smoke.light, smoke.body, smoke.shadow, smoke.thick],
                _ => [0.0; 4],
            },
            bolt_from,
            bolt_to,
            water: match style.floor {
                Some((depth, foot)) => [depth, foot, style.rays, 0.0],
                None => [0.0, 0.0, style.rays, 0.0],
            },
            smoke_light: style
                .smoke
                .map_or(Vec3::NEG_Y, |smoke| smoke.from.normalize_or(Vec3::NEG_Y))
                .extend(0.0)
                .to_array(),
        }
    }

    fn with_scales(&self, mut params: Params) -> Params {
        match &self.targets.layers {
            Some(layers) if params.dof[3] > 0.0 => {
                let [near, mid, far] = layers.scales.map(|s| s as f32);
                params.dof_scale = [near, mid, far, 0.0];
                if params.size[1] > DOF_LEAN {
                    params.dof[3] = 2.0;
                }
            }
            _ => params.dof[3] = 0.0,
        }
        params
    }

    /// How far ahead a big blast is, for the focus to pull to while it's in front.
    fn cue_depth(&self, camera: &Camera, forward: Vec3) -> Option<f32> {
        let mut to = self.cue? - camera.eye;
        if camera.inside() {
            to -= to.round();
        }
        let depth = to.dot(forward);
        (depth > FOCUS_NEAREST && depth < CUE_FARTHEST).then_some(depth)
    }

    fn subject_depth(&self, subject: Subject, camera: &Camera, forward: Vec3) -> f32 {
        let point = match subject {
            Subject::Body => self.focus.map_or(camera.target, |focus| focus.centre),
            Subject::Jets => {
                let (sum, weight) =
                    self.emitters
                        .iter()
                        .fold((Vec3::ZERO, 0.0), |(sum, weight), e| {
                            let w = e.energy.clamp(0.0, 2.0).powi(2);
                            (sum + e.origin * w, weight + w)
                        });
                if weight > 1e-4 {
                    sum / weight
                } else {
                    camera.target
                }
            }
            Subject::Ahead(distance) => return distance,
        };
        (point - camera.eye).dot(forward).max(FOCUS_NEAREST)
    }
}

fn particle_pipeline(gpu: &Gpu, source: &str, entry: &str) -> wgpu::RenderPipeline {
    let module = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("draw particles"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    let add = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };

    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("draw particles"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR,
                    blend: Some(wgpu::BlendState {
                        color: add,
                        alpha: add,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
}

fn layered_pipeline(gpu: &Gpu, source: &str, entry: &str) -> wgpu::RenderPipeline {
    let module = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("draw particles layered"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    let add = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    let target = Some(wgpu::ColorTargetState {
        format: HDR,
        blend: Some(wgpu::BlendState {
            color: add,
            alpha: add,
        }),
        write_mask: wgpu::ColorWrites::ALL,
    });

    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("draw particles layered"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_layers"),
                compilation_options: Default::default(),
                targets: &[target.clone(), target.clone(), target.clone(), target],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
}

const QUERIES: u32 = 3;

struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
}

impl Timer {
    fn new(gpu: &Gpu) -> Timer {
        let size = u64::from(QUERIES) * wgpu::QUERY_SIZE as u64;
        let buffer = |label: &str, usage: wgpu::BufferUsages| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };

        Timer {
            set: gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("draw timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: QUERIES,
            }),
            resolve: buffer(
                "draw timestamps resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            read: buffer(
                "draw timestamps read",
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::readback::padded_row;
    use crate::sim::Focus;

    #[test]
    fn bloom_copes_with_any_size() {
        assert_eq!(
            bloom_sizes(1920, 1080),
            [(960, 540), (480, 270), (240, 135), (120, 67), (60, 33)]
        );
        assert_eq!(bloom_sizes(16, 16), [(8, 8), (4, 4), (2, 2), (1, 1)]);
        assert_eq!(bloom_sizes(17, 2160).last(), Some(&(1, 67)));
        assert_eq!(bloom_sizes(1, 1), [(1, 1)]);
    }

    /// An f32 as the bits of an f16, for values in the normal range.
    fn half(value: f32) -> u16 {
        if value <= 0.0 {
            return 0;
        }

        let bits = value.to_bits();
        let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
        if exponent <= 0 {
            return 0;
        }
        ((exponent.min(30) as u16) << 10) | ((bits >> 13) & 0x3ff) as u16
    }

    fn known_field(gpu: &Gpu, fields: &Fields) {
        let mut texels = Vec::with_capacity((N * N * N * 4) as usize);
        for z in 0..N {
            for y in 0..N {
                for x in 0..N {
                    let p = (Vec3::new(x as f32, y as f32, z as f32) + 0.5) / N as f32 - 0.5;
                    let shell = (p.length() - 0.22) / 0.05;
                    let density = (-shell * shell).exp() * 0.6;
                    let heat = density * p.x.max(0.0) * 6.0;
                    for value in [density, heat, 0.1 * density, 0.08 * density] {
                        texels.push(half(value));
                    }
                }
            }
        }

        gpu.queue.write_texture(
            fields.smoke.read().texture.as_image_copy(),
            bytemuck::cast_slice(&texels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(N * 8),
                rows_per_image: Some(N),
            },
            wgpu::Extent3d {
                width: N,
                height: N,
                depth_or_array_layers: N,
            },
        );
    }

    fn frame_of(gpu: &Gpu, buffer: &wgpu::Buffer, width: u32, height: u32) -> Vec<u8> {
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| result.expect("map"));
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");

        let pixels = {
            let data = slice.get_mapped_range().expect("mapped");
            let row = (width * 4) as usize;
            data.chunks_exact(padded_row(width) as usize)
                .take(height as usize)
                .flat_map(|line| line[..row].to_vec())
                .collect()
        };
        buffer.unmap();
        pixels
    }

    #[test]
    fn every_mode_draws_a_known_field_lit_and_opaque() {
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let fields = Fields::new(&gpu);
        known_field(&gpu, &fields);
        let (width, height) = (320, 180);
        let mut render = Render::new(&gpu, width, height);
        let mut camera = Camera::new(width as f32 / height as f32);

        for mode in Mode::ALL {
            render.set_mode(mode);

            render.change = None;
            render.set_look(&Look::own(mode));
            camera.set_view(mode.view());
            render.set_focus(match mode {
                Mode::Ribbons | Mode::Rings | Mode::Head => Some(Focus {
                    centre: Vec3::new(0.05, 0.0, 0.0),
                    radius: mode.sphere(SPHERE_RADIUS).max(0.02),
                    colour: Vec3::new(0.2, 0.4, 1.0),
                    strength: 1.0,
                }),
                _ => None,
            });

            let mut pixels = Vec::new();
            for n in 0..10 {
                let drive = Drive {
                    level: 0.5,
                    pulse: if n == 7 { 1.0 } else { 0.0 },
                    ..Drive::default()
                };
                camera.update(&drive, FRAME);
                let buffer = render.draw(&fields, &drive, &camera);
                pixels = frame_of(&gpu, buffer, width, height);
            }

            let px = pixels.as_chunks::<4>().0;
            assert!(px.iter().all(|p| p[3] == 255), "{mode:?}: alpha isn't 255");
            let lit = px.iter().filter(|p| p[..3].iter().any(|&c| c > 40)).count();
            let white = px
                .iter()
                .filter(|p| p[..3].iter().all(|&c| c == 255))
                .count();
            let total = (width * height) as usize;

            // A view that flies starts inside the known field's shell, looking through its far wall.
            if !mode.view().flies() {
                assert!(
                    lit > total / 50,
                    "{mode:?}: only {lit} of {total} pixels lit"
                );
            }
            assert!(
                white < total / 50,
                "{mode:?}: {white} of {total} clip to white"
            );
        }
    }

    #[test]
    fn each_depth_layer_spans_a_few_working_texels_at_any_size() {
        for height in [16, 360, 720, 1080, 1440, 2160] {
            let scales = layer_scales(height);
            for (share, scale) in DOF_LAYERS.iter().zip(scales) {
                assert!(scale.is_power_of_two() && (2..=16).contains(&scale));
                let texels = share * height as f32 / scale as f32;
                if scale > 2 {
                    assert!(texels >= DOF_TEXELS, "{height}: {texels} texels");
                }
                assert!(
                    texels < 2.0 * DOF_TEXELS || scale == 16,
                    "{height}: {texels} texels"
                );
            }
        }
    }

    #[test]
    fn depth_of_field_draws_every_scene_and_leaves_those_without_it_alone() {
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let fields = Fields::new(&gpu);
        known_field(&gpu, &fields);

        let run = |depth: f32, mode: Mode| {
            let mut render = Render::new(&gpu, 320, 180);
            let mut camera = Camera::with_view(320.0 / 180.0, mode.view());
            render.set_depth(depth);
            render.set_mode(mode);
            render.set_look(&Look::own(mode));
            let mut pixels = Vec::new();
            for n in 0..40 {
                if n == 30 {
                    render.resize(256, 144);
                    camera.set_aspect(256.0 / 144.0);
                }
                let drive = Drive {
                    level: 0.5,
                    ..Drive::default()
                };
                camera.update(&drive, FRAME);
                let (width, height) = render.size();
                let buffer = render.draw(&fields, &drive, &camera);
                pixels = frame_of(&gpu, buffer, width, height);
            }
            (pixels, render.targets.layers.is_some())
        };

        for mode in Mode::ALL {
            let (off, made_off) = run(0.0, mode);
            let (on, made_on) = run(1.0, mode);
            assert!(!made_off, "{mode:?}: images made with the setting off");
            let has = Style::of(mode).depth.is_some();
            assert_eq!(made_on, has, "{mode:?}");
            if !has {
                assert!(off == on, "{mode:?}: drew otherwise with the setting on");
            }
            let px = on.as_chunks::<4>().0;
            assert!(px.iter().all(|p| p[3] == 255), "{mode:?}: alpha isn't 255");
        }
    }

    #[test]
    fn a_change_into_the_field_dips_and_eases_the_gas_back() {
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let mut render = Render::new(&gpu, 64, 36);
        let camera = Camera::new(64.0 / 36.0);
        let drive = Drive::default();
        let emission = |p: &Params| p.shape[1];

        let before = render.advance(&drive, &camera);
        render.set_mode(Mode::Circuit);
        let first = render.advance(&drive, &camera);
        assert!(first.post[0] < 0.1 * EXPOSURE, "{}", first.post[0]);
        assert!(emission(&first) < 0.1 * emission(&before));
        assert!(first.change[1] > 0.0, "the old particles fade");

        let mut last = first;
        for _ in 0..60 {
            last = render.advance(&drive, &camera);
        }
        assert!((last.post[0] - EXPOSURE).abs() < 1e-4);
        for _ in 0..200 {
            last = render.advance(&drive, &camera);
        }
        assert!(render.change.is_none() && last.change[1] == 0.0);

        render.set_mode(Mode::Rings);
        render.set_mode(Mode::Vortex);
        let after = render.advance(&drive, &camera);
        assert_eq!(after.post[0], EXPOSURE);
    }

    #[test]
    fn a_resize_draws_the_next_frame_whole_at_the_new_size() {
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let fields = Fields::new(&gpu);
        known_field(&gpu, &fields);
        let mut render = Render::new(&gpu, 320, 180);
        let mut camera = Camera::new(320.0 / 180.0);
        let drive = Drive {
            level: 0.5,
            ..Drive::default()
        };

        for (width, height) in [(320, 180), (200, 120), (320, 180)] {
            render.resize(width, height);
            camera.set_aspect(width as f32 / height as f32);
            assert_eq!(render.size(), (width, height));

            let frame = render.frame;
            let buffer = render.draw(&fields, &drive, &camera);
            let pixels = frame_of(&gpu, buffer, width, height);
            assert_eq!(render.frame, frame + 1, "the draw's own state carries on");

            let px = pixels.as_chunks::<4>().0;
            assert_eq!(px.len(), (width * height) as usize);
            assert!(
                px.iter().all(|p| p[3] == 255),
                "{width}x{height}: alpha isn't 255"
            );
            let lit = px.iter().filter(|p| p[..3].iter().any(|&c| c > 40)).count();
            assert!(lit > px.len() / 50, "{width}x{height}: only {lit} lit");
        }
    }

    #[test]
    fn ten_frames_of_a_known_field_are_lit_and_opaque() {
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let fields = Fields::new(&gpu);
        known_field(&gpu, &fields);

        for (width, height) in [(320, 180), (17, 33)] {
            let mut render = Render::new(&gpu, width, height);
            let mut camera = Camera::new(width as f32 / height as f32);
            let mut pixels = Vec::new();

            for n in 0..10 {
                let drive = Drive {
                    level: 0.5,
                    pulse: if n == 7 { 1.0 } else { 0.0 },
                    ..Drive::default()
                };
                camera.update(&drive, FRAME);
                let buffer = render.draw(&fields, &drive, &camera);
                pixels = frame_of(&gpu, buffer, width, height);
            }

            assert!(
                pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255),
                "alpha isn't 255 everywhere"
            );

            let lit = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[..3].iter().any(|&c| c > 40))
                .count();
            let white = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[..3].iter().all(|&c| c == 255))
                .count();
            let total = (width * height) as usize;
            assert!(
                lit > total / 50,
                "{width}x{height}: only {lit} of {total} pixels are lit"
            );
            assert!(
                white < total / 50,
                "{width}x{height}: {white} of {total} pixels clip to white"
            );
        }
    }
}
