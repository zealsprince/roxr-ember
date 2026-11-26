//! The draw: a light volume, the volume march into an HDR image, a bloom
//! chain and the post pass into the rgba8 image the readback maps. All
//! compute, each step in a pass of its own, since wgpu puts no barrier
//! between dispatches in one pass.
//!
//! The sphere at the centre is the scene's lamp. Its light reaches the smoke
//! through the light volume, which holds the smoke's transmittance from the
//! sphere's surface, so smoke behind smoke falls dark. Hot smoke glows on
//! its own along a fire ramp.

use std::f32::consts::TAU;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::camera::Camera;
use crate::drive::Drive;
use crate::fields::{Fields, N, SPHERE_RADIUS};
use crate::gpu::Gpu;
use crate::readback::Output;
use crate::theme::Look;

/// The light volume's cells a side: half the grid's.
const LIGHT_N: u32 = N / 2;

/// The bloom chain's levels, the first at half the output's size.
const BLOOM_LEVELS: usize = 5;

/// The HDR image and the bloom chain.
const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The most emitters the sphere is shaded from.
pub const MAX_EMITTERS: usize = 8;

/// The main loop steps at 60 Hz and draws once a step.
const FRAME: f32 = 1.0 / 60.0;

/// How much of a pulse's flash is left after each frame.
const FLASH_DECAY: f32 = 0.8;

/// The march's step, in units of the cube's side: one grid cell.
const STEP: f32 = 1.0 / N as f32;

// The look. Each says what an eye sees change when it moves.

/// How bright flame glows per unit of heat. Up, every tongue brightens
/// against the smoke and the sphere; down, fire sinks into the smoke.
const EMISSION: f32 = 24.0;
/// What a pulse's flash adds to `EMISSION` for its few frames: the burst
/// flaring as it leaves.
const FLASH_EMISSION: f32 = 3.0;
/// How steeply brightness follows heat. Higher, only the hottest cores
/// show and the cooling tongues go dark early; lower, the whole tongue
/// glows evenly, up to its red tip.
const EMISSION_EXPONENT: f32 = 1.5;
/// Heat to a place on the fire ramp. Up, more of a flame climbs to orange
/// and yellow; down, it stays red. The ramp turns yellow-white only past
/// 1.1, so at 0.85 that takes heat over 1.3, the base of a fresh burst.
const RAMP_SCALE: f32 = 0.8;
/// How much light hot gas throws on the smoke around it. Up, smoke near the
/// fire warms to orange; zero, smoke is lit only by the sphere and the sky.
const FIRE_LIGHT: f32 = 1.2;
/// How much of the sphere's light the smoke scatters, against the light it
/// gets in full. Down, the warm haze round the sphere thins and the flames
/// stand out from it; up, the smoke round the sphere glows.
const LAMP_ON_SMOKE: f32 = 0.55;
/// The light from above that tints smoke away from the fire blue-grey.
/// Up, high smoke shows paler and bluer; zero, it falls black.
const SKY: f32 = 0.38;
/// How much light smoke scatters rather than absorbs. Up, smoke shows
/// paler and lighter; down, sootier and darker.
const ALBEDO: f32 = 0.5;
/// How quickly smoke blocks light, per unit of density. Up, plumes go
/// solid and hide what's behind them; down, they turn to a thin veil.
const EXTINCTION: f32 = 34.0;
/// The same for the light volume: how deep the sphere's light gets into
/// smoke before it's in shadow. Down, light carries further through thick
/// smoke; up, smoke past the first layer falls dark.
const SHADOW_EXTINCTION: f32 = 40.0;
/// How much the low band pulls the fire towards crimson. Up, heavy music
/// reddens the flames; zero, the colour holds.
const LOW_CRIMSON: f32 = 0.25;
/// Where bloom starts, in HDR brightness, and how soft the start is. Down,
/// more of the picture glows; up, only flame cores and threads do.
const BLOOM_THRESHOLD: f32 = 1.0;
const BLOOM_KNEE: f32 = 0.5;
/// How much bloom is added, at rest and on a pulse's flash. Up, a halo
/// round every flame and the sphere; too far and the picture goes misty.
const BLOOM: f32 = 0.035;
const FLASH_BLOOM: f32 = 0.05;
/// Overall brightness before the film curve. Up brightens everything and
/// pushes flames towards white; down darkens and deepens them.
const EXPOSURE: f32 = 0.9;

/// Must match `Params` in `draw_common.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    inverse_view_projection: [[f32; 4]; 4],
    eye: [f32; 4],
    size: [u32; 2],
    frame: u32,
    emitter_count: u32,
    radius: f32,
    lamp: f32,
    flash: f32,
    spin: f32,
    fire_tint: [f32; 4],
    lamp_colour: [f32; 4],
    sphere: [f32; 4],
    shape: [f32; 4],
    flame: [f32; 4],
    bloom: [f32; 4],
    post: [f32; 4],
    emitters: [[f32; 4]; MAX_EMITTERS],
    fire_stops: [[f32; 4]; 5],
    glow_stops: [[f32; 4]; 5],
    sky: [f32; 4],
    back: [[f32; 4]; 2],
}

/// A 2D image a pass writes and later passes sample.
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
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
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

/// One compute dispatch, recorded in a pass of its own.
struct Step<'a> {
    label: &'static str,
    pipeline: &'a wgpu::ComputePipeline,
    group: &'a wgpu::BindGroup,
    groups: [u32; 3],
}

/// Workgroups of 8x8 over an image.
fn tiles(width: u32, height: u32) -> [u32; 3] {
    [width.div_ceil(8), height.div_ceil(8), 1]
}

/// The bloom chain's sizes: each half the last, flooring at one texel, and
/// ending early once a level is a single texel.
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

/// The emitters the sphere is shaded from until it's told others: three
/// round its middle, turning with the phase.
fn default_emitters(turn: f32) -> Vec<(Vec3, f32)> {
    [(0.0, 0.35), (TAU / 3.0, -0.25), (2.0 * TAU / 3.0, 0.1)]
        .iter()
        .map(|&(at, height)| {
            let a = turn + at;
            (Vec3::new(a.cos(), height, a.sin()).normalize(), 0.6)
        })
        .collect()
}

pub struct Render {
    gpu: Gpu,
    output: Output,
    params: wgpu::Buffer,
    filtered: wgpu::Sampler,

    light_pipeline: wgpu::ComputePipeline,
    march_pipeline: wgpu::ComputePipeline,
    prefilter_pipeline: wgpu::ComputePipeline,
    down_pipeline: wgpu::ComputePipeline,
    up_pipeline: wgpu::ComputePipeline,
    post_pipeline: wgpu::ComputePipeline,

    _light_texture: wgpu::Texture,
    light: wgpu::TextureView,
    hdr: Image,
    down: Vec<Image>,
    up: Vec<Image>,

    /// The bloom chain and post pass bind only images made here, so their
    /// groups are made once.
    prefilter_group: wgpu::BindGroup,
    down_groups: Vec<wgpu::BindGroup>,
    up_groups: Vec<wgpu::BindGroup>,
    post_group: wgpu::BindGroup,
    /// The post pass writing into an image lent from outside, rox's GPU
    /// texture, in place of `output`.
    lent_group: Option<wgpu::BindGroup>,

    /// GPU timestamps at the first pass's start and the last pass's end,
    /// when the device has them.
    timer: Option<Timer>,

    /// What `set_emitters` last gave, or `None` for the defaults.
    emitters: Option<Vec<(Vec3, f32)>>,
    look: Look,
    /// Whether the draw is held, and the uniform it holds once it has one.
    holding: bool,
    held: Option<Params>,
    frame: u32,
    clock: f32,
    flash: f32,
    level: f32,
}

impl Render {
    pub fn new(gpu: &Gpu, width: u32, height: u32) -> Render {
        // The grid's cell size goes in as a constant, so the shaders follow N.
        let common = format!(
            "const CELL: f32 = {STEP:?};\n{}",
            include_str!("shaders/draw_common.wgsl")
        );
        let shader = |pass: &str| format!("{common}\n{pass}");
        let light_source = shader(include_str!("shaders/draw_light.wgsl"));
        let march_source = shader(include_str!("shaders/draw_march.wgsl"));
        let bloom_source = shader(include_str!("shaders/draw_bloom.wgsl"));
        let post_source = shader(include_str!("shaders/draw_post.wgsl"));

        let light_pipeline = gpu.compute("draw light", &light_source, "main");
        let march_pipeline = gpu.compute("draw march", &march_source, "main");
        let prefilter_pipeline = gpu.compute("draw bloom prefilter", &bloom_source, "prefilter");
        let down_pipeline = gpu.compute("draw bloom down", &bloom_source, "down");
        let up_pipeline = gpu.compute("draw bloom up", &bloom_source, "up");
        let post_pipeline = gpu.compute("draw post", &post_source, "main");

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
                width: LIGHT_N,
                height: LIGHT_N,
                depth_or_array_layers: LIGHT_N,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: HDR,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let light = light_texture.create_view(&Default::default());

        let output = Output::new(gpu, width, height);
        let hdr = Image::new(gpu, "draw hdr", width, height);
        let down: Vec<Image> = bloom_sizes(width, height)
            .into_iter()
            .map(|(w, h)| Image::new(gpu, "draw bloom down", w, h))
            .collect();
        // up[i] is down[i] with everything smaller added, so the smallest
        // level has none.
        let up: Vec<Image> = down[..down.len() - 1]
            .iter()
            .map(|level| Image::new(gpu, "draw bloom up", level.width, level.height))
            .collect();

        let view = wgpu::BindingResource::TextureView;
        let prefilter_group = gpu.bind(
            &prefilter_pipeline,
            &[
                params.as_entire_binding(),
                view(&hdr.view),
                wgpu::BindingResource::Sampler(&filtered),
                view(&down[0].view),
            ],
        );
        let down_groups = down
            .windows(2)
            .map(|pair| {
                gpu.bind(
                    &down_pipeline,
                    &[
                        params.as_entire_binding(),
                        view(&pair[0].view),
                        wgpu::BindingResource::Sampler(&filtered),
                        view(&pair[1].view),
                    ],
                )
            })
            .collect();
        let up_groups = (0..up.len())
            .map(|i| {
                let smaller = up.get(i + 1).unwrap_or(&down[i + 1]);
                gpu.bind(
                    &up_pipeline,
                    &[
                        params.as_entire_binding(),
                        view(&smaller.view),
                        wgpu::BindingResource::Sampler(&filtered),
                        view(&up[i].view),
                        view(&down[i].view),
                    ],
                )
            })
            .collect();
        let bloom = up.first().unwrap_or(&down[0]);
        let post_group = gpu.bind(
            &post_pipeline,
            &[
                params.as_entire_binding(),
                view(&hdr.view),
                view(&bloom.view),
                wgpu::BindingResource::Sampler(&filtered),
                view(&output.view),
            ],
        );

        let timer = gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| Timer::new(gpu));

        Render {
            gpu: gpu.clone(),
            timer,
            output,
            params,
            filtered,
            light_pipeline,
            march_pipeline,
            prefilter_pipeline,
            down_pipeline,
            up_pipeline,
            post_pipeline,
            _light_texture: light_texture,
            light,
            hdr,
            down,
            up,
            prefilter_group,
            down_groups,
            up_groups,
            post_group,
            lent_group: None,
            emitters: None,
            look: Look::DEFAULT,
            holding: false,
            held: None,
            frame: 0,
            clock: 0.0,
            flash: 0.0,
            level: 0.0,
        }
    }

    /// The directions the sphere's light bursts from, each a unit vector
    /// from its centre with a heat of 0 to 1. Holds until the next call;
    /// past the eighth they're dropped.
    pub fn set_emitters(&mut self, emitters: &[(Vec3, f32)]) {
        let list = self.emitters.get_or_insert_with(Vec::new);
        list.clear();
        list.extend(
            emitters
                .iter()
                .take(MAX_EMITTERS)
                .map(|&(direction, heat)| (direction.normalize_or(Vec3::Y), heat.clamp(0.0, 1.0))),
        );
    }

    /// Holds the draw on its last frame, grain and all, so every draw from
    /// here writes the same pixels, or lets it move on again.
    pub fn hold(&mut self, on: bool) {
        if !on {
            self.held = None;
        }
        self.holding = on;
    }

    /// The colours to draw with from the next frame on.
    pub fn set_look(&mut self, look: &Look) {
        self.look = *look;
    }

    /// Has the post pass write into `view` in place of the image read
    /// back, from [`Render::record_lent`]. `view` is an `Rgba8Unorm`
    /// storage view at the output's size.
    pub fn lend(&mut self, view: &wgpu::TextureView) {
        let view_binding = wgpu::BindingResource::TextureView;
        let bloom = self.up.first().unwrap_or(&self.down[0]);
        self.lent_group = Some(self.gpu.bind(
            &self.post_pipeline,
            &[
                self.params.as_entire_binding(),
                view_binding(&self.hdr.view),
                view_binding(&bloom.view),
                wgpu::BindingResource::Sampler(&self.filtered),
                view_binding(view),
            ],
        ));
    }

    /// Draws the frame and submits it with its copy into the readback
    /// buffer, which it returns. The buffer is ready once the GPU is done.
    pub fn draw(&mut self, fields: &Fields, drive: &Drive, camera: &Camera) -> &wgpu::Buffer {
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.record(&mut encoder, fields, drive, camera);
        self.output.copy(&mut encoder);
        self.gpu.queue.submit([encoder.finish()]);

        &self.output.buffer
    }

    /// The final rgba8 image, sRGB-encoded, which a window can show in
    /// place of reading it back.
    pub fn image(&self) -> &wgpu::TextureView {
        &self.output.view
    }

    /// Records the frame's passes into `encoder`, ending with the final
    /// image written and nothing read back.
    pub fn record(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        fields: &Fields,
        drive: &Drive,
        camera: &Camera,
    ) {
        self.record_to(encoder, fields, drive, camera, false);
    }

    /// Records the frame's passes with the last one writing the image
    /// [`Render::lend`] was given. Without one it writes the output image.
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
        self.gpu
            .queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));

        // The smoke's front volume swaps every step, so these two groups
        // are made each frame.
        let smoke = &fields.smoke.read().view;
        let view = wgpu::BindingResource::TextureView;
        let sampler = wgpu::BindingResource::Sampler(&self.filtered);
        let light_group = self.gpu.bind(
            &self.light_pipeline,
            &[
                self.params.as_entire_binding(),
                view(smoke),
                sampler.clone(),
                view(&self.light),
            ],
        );
        let march_group = self.gpu.bind(
            &self.march_pipeline,
            &[
                self.params.as_entire_binding(),
                view(smoke),
                view(&self.light),
                sampler,
                view(&self.hdr.view),
            ],
        );

        let post = match &self.lent_group {
            Some(group) if lent => group,
            _ => &self.post_group,
        };
        let steps = self.steps(&light_group, &march_group, post);
        let last = steps.len() - 1;
        for (i, step) in steps.iter().enumerate() {
            let timestamp_writes = self.timer.as_ref().and_then(|timer| {
                (i == 0 || i == last).then_some(wgpu::ComputePassTimestampWrites {
                    query_set: &timer.set,
                    beginning_of_pass_write_index: (i == 0).then_some(0),
                    end_of_pass_write_index: (i == last).then_some(1),
                })
            });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(step.label),
                timestamp_writes,
            });
            pass.set_pipeline(step.pipeline);
            pass.set_bind_group(0, step.group, &[]);
            let [x, y, z] = step.groups;
            pass.dispatch_workgroups(x, y, z);
        }
        if let Some(timer) = &self.timer {
            encoder.resolve_query_set(&timer.set, 0..2, &timer.resolve, 0);
            encoder.copy_buffer_to_buffer(&timer.resolve, 0, &timer.read, 0, None);
        }
    }

    /// The last frame's draw on the GPU in milliseconds, from the first
    /// pass's start to the last pass's end. Waits for the GPU. `None` when
    /// the device has no timestamp queries.
    pub fn timing(&self) -> Option<f64> {
        let timer = self.timer.as_ref()?;
        let bytes = crate::sim::map(&self.gpu, &timer.read)?;
        let ticks: Vec<u64> = bytemuck::pod_collect_to_vec(&bytes);
        let period = f64::from(self.gpu.queue.get_timestamp_period());
        Some(ticks[1].saturating_sub(ticks[0]) as f64 * period / 1e6)
    }

    /// The passes in order: light, march, the bloom chain down and up, post.
    fn steps<'a>(
        &'a self,
        light_group: &'a wgpu::BindGroup,
        march_group: &'a wgpu::BindGroup,
        post_group: &'a wgpu::BindGroup,
    ) -> Vec<Step<'a>> {
        let light = LIGHT_N.div_ceil(4);
        let mut steps = vec![
            Step {
                label: "light",
                pipeline: &self.light_pipeline,
                group: light_group,
                groups: [light, light, light],
            },
            Step {
                label: "march",
                pipeline: &self.march_pipeline,
                group: march_group,
                groups: tiles(self.hdr.width, self.hdr.height),
            },
            Step {
                label: "bloom prefilter",
                pipeline: &self.prefilter_pipeline,
                group: &self.prefilter_group,
                groups: tiles(self.down[0].width, self.down[0].height),
            },
        ];

        for (group, level) in self.down_groups.iter().zip(&self.down[1..]) {
            steps.push(Step {
                label: "bloom down",
                pipeline: &self.down_pipeline,
                group,
                groups: tiles(level.width, level.height),
            });
        }

        // Smallest first: each level up adds the one below it.
        for (group, level) in self.up_groups.iter().zip(&self.up).rev() {
            steps.push(Step {
                label: "bloom up",
                pipeline: &self.up_pipeline,
                group,
                groups: tiles(level.width, level.height),
            });
        }

        steps.push(Step {
            label: "post",
            pipeline: &self.post_pipeline,
            group: post_group,
            groups: tiles(self.output.width, self.output.height),
        });
        steps
    }

    /// Moves the draw's own state on by a frame and turns the drive into
    /// the passes' uniform.
    fn advance(&mut self, drive: &Drive, camera: &Camera) -> Params {
        self.frame = self.frame.wrapping_add(1);
        self.clock += FRAME;

        // A pulse flashes at once and fades over a few frames. The level
        // rises fast and falls slower, so the lamp doesn't flicker with it.
        self.flash = (self.flash * FLASH_DECAY).max(drive.pulse.clamp(0.0, 1.0));
        let level = drive.level.clamp(0.0, 1.0);
        let follow = if level > self.level { 0.5 } else { 0.08 };
        self.level += (level - self.level) * follow;

        let (low, mid, high) = (
            drive.low.clamp(0.0, 1.0),
            drive.mid.clamp(0.0, 1.0),
            drive.high.clamp(0.0, 1.0),
        );
        let flash = self.flash;

        // The phase turns the sphere, and the clock keeps it moving slowly
        // when nothing plays.
        let spin = drive.phase * 0.6 + self.clock * 0.12;
        let defaults;
        let emitters: &[(Vec3, f32)] = match &self.emitters {
            Some(list) => list,
            None => {
                defaults = default_emitters(spin * 0.8);
                &defaults
            }
        };
        let mut packed = [[0.0; 4]; MAX_EMITTERS];
        for (slot, (direction, heat)) in packed.iter_mut().zip(emitters) {
            // A pulse heats every emitter for its flash.
            let heat = (heat * (1.0 + 0.25 * flash)).min(1.5);
            *slot = direction.extend(heat).to_array();
        }

        // The low band deepens the fire towards its base's colour, crimson
        // built in, and the high band cools its top towards white.
        let look = &self.look;
        let tint =
            Vec3::ONE.lerp(look.crimson, low * LOW_CRIMSON) * Vec3::ONE.lerp(look.cool, high * 0.6);
        let lamp = look.lamp.lerp(look.lamp_flash, flash);
        let stops = |ramp: &[Vec3; 5]| ramp.map(|c| c.extend(0.0).to_array());

        Params {
            inverse_view_projection: camera.view_projection().inverse().to_cols_array_2d(),
            eye: camera.eye.extend(self.clock).to_array(),
            size: [self.output.width, self.output.height],
            frame: self.frame,
            emitter_count: emitters.len().min(MAX_EMITTERS) as u32,
            radius: SPHERE_RADIUS,
            lamp: 0.6 + 0.8 * self.level + 0.7 * flash,
            flash,
            spin,
            fire_tint: tint.extend(high).to_array(),
            lamp_colour: lamp.extend(SKY).to_array(),
            sphere: [
                1.3 + 0.8 * self.level + 1.2 * flash,
                0.5 + 0.8 * high + 0.8 * flash,
                0.02 * (1.0 + 0.8 * mid),
                STEP,
            ],
            shape: [
                EXTINCTION,
                EMISSION + FLASH_EMISSION * flash,
                SHADOW_EXTINCTION,
                ALBEDO,
            ],
            flame: [EMISSION_EXPONENT, RAMP_SCALE, FIRE_LIGHT, LAMP_ON_SMOKE],
            bloom: [
                BLOOM_THRESHOLD,
                BLOOM_KNEE,
                (BLOOM + FLASH_BLOOM * flash) / self.down.len() as f32,
                256.0,
            ],
            post: [EXPOSURE, 1.4 / 255.0, 0.35, 1.0],
            emitters: packed,
            fire_stops: stops(&look.fire),
            glow_stops: stops(&look.glow),
            sky: look.sky.extend(0.0).to_array(),
            back: look.back.map(|c| c.extend(0.0).to_array()),
        }
    }
}

/// Two timestamps and the buffers they're read back through.
struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
}

impl Timer {
    fn new(gpu: &Gpu) -> Timer {
        let size = 2 * wgpu::QUERY_SIZE as u64;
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
                count: 2,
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

    /// A shell of smoke round the sphere, hot on one side.
    fn known_field(gpu: &Gpu, fields: &Fields) {
        let mut texels = Vec::with_capacity((N * N * N * 4) as usize);
        for z in 0..N {
            for y in 0..N {
                for x in 0..N {
                    let p = (Vec3::new(x as f32, y as f32, z as f32) + 0.5) / N as f32 - 0.5;
                    let shell = (p.length() - 0.26) / 0.05;
                    let density = (-shell * shell).exp() * 0.6;
                    let heat = density * p.x.max(0.0) * 3.0;
                    for value in [density, heat, 0.0, 0.0] {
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
