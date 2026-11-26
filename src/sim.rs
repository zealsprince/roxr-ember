//! The simulation: an incompressible gas on the grid around the solid
//! sphere, in the semi-Lagrangian stable-fluids form, each stage a compute
//! pass over the fields' 3D textures. A step advects, injects and burns and
//! applies the forces, then projects the velocity to be divergence free.
//!
//! A few emitters on the sphere's surface turn with the phase. The low band
//! holds a steady seep of warm fuel and smoke at them, a pulse fires a
//! short, hot, fast burst at the next ones round. Fuel past its ignition
//! temperature burns into heat and smoke, heat lifts and cools, and the
//! swirl winds what's left round the vertical axis.
//!
//! Dispatches in one wgpu compute pass get no barrier between them, so each
//! dependent stage is its own pass. After [`Sim::step`] the newest state is
//! in `read()` of every pair.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use crate::drive::Drive;
use crate::fields::{Fields, N, SPHERE_RADIUS, Volume};
use crate::gpu::Gpu;

/// At most this many emitters, the size of the uniform's array.
pub const MAX_EMITTERS: usize = 8;

/// Every constant the simulation runs on. Lengths are in sides of the cube
/// and times in seconds, so they read the same at any `N`.
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    /// Emitters on the sphere, up to [`MAX_EMITTERS`].
    pub emitters: u32,
    /// An emitter's spot radius on the sphere, in radians. Its injection
    /// falls to a third this far from its centre.
    pub spot: f32,
    /// How far above the surface the seep injects, in sides: the depth of
    /// the warm skin the threads of smoke leave from.
    pub shell: f32,
    /// A burst's spot radius on the sphere, in radians, like `spot`. Wide,
    /// a burst throws a crown of tongues; narrow, a single jet.
    pub burst_spot: f32,
    /// How deep the hot skin a burst starts in is, in sides. Deeper puts
    /// more gas alight, so the tongues are fatter and last longer.
    pub burst_shell: f32,
    /// The seep with no music, 0..1. Enough for a thin thread of smoke off
    /// each emitter at rest.
    pub idle_seep: f32,
    /// How fast the emitters creep round the vertical axis on Ember's own
    /// clock, in radians a second. Keeps the scene moving with no music.
    pub drift: f32,
    /// How far the emitters turn per unit of the phase, in radians.
    pub phase_turn: f32,

    /// The smallest pulse that fires a burst.
    pub pulse_threshold: f32,
    /// How long a pulse holds off the next, to 1/e. A pulse fires only if
    /// it beats the earlier ones decayed over this, so a held pulse fires
    /// once.
    pub pulse_hold: f32,
    /// How many emitters each burst fires, taken in turn round the sphere.
    pub burst_emitters: u32,
    /// How long a burst keeps injecting, to 1/e. Short is a flash, long a
    /// jet.
    pub burst_time: f32,

    /// How fast the seep leaves the surface, sides a second.
    pub seep_speed: f32,
    /// How fast a full burst leaves the surface, sides a second.
    pub burst_speed: f32,
    /// The fuel a full seep holds its spots at.
    pub seep_fuel: f32,
    /// The heat a full seep holds its spots at.
    pub seep_heat: f32,
    /// The smoke a full seep holds its spots at, the thread you see at rest.
    pub seep_smoke: f32,
    /// The fuel a full burst holds its spots at.
    pub burst_fuel: f32,
    /// The heat a full burst holds its spots at. A burst brings no smoke of
    /// its own: its smoke comes from burning.
    pub burst_heat: f32,
    /// How hard a full burst expands the gas above its spot, in divergence
    /// per second. The pressure solve turns it into an outward push, so a
    /// burst throws gas out instead of only heating it.
    pub expansion: f32,

    /// The temperature fuel starts to burn at. Fully alight at twice it.
    pub ignition: f32,
    /// How fast lit fuel burns, a rate a second. High is a flash at the
    /// surface, low a flame that licks upward.
    pub burn_rate: f32,
    /// The heat one unit of fuel gives as it burns.
    pub heat_per_fuel: f32,
    /// The smoke one unit of fuel leaves as it burns.
    pub smoke_per_fuel: f32,
    /// How fast heat fades, a rate a second. Sets how high the fire climbs
    /// before it's only smoke.
    pub cooling: f32,
    /// How fast smoke thins, a rate a second. Sets how long trails last.
    pub density_decay: f32,
    /// How fast unburnt fuel thins, a rate a second.
    pub fuel_decay: f32,
    /// How thick the layer is where everything fades faster, in sides,
    /// inside a cylinder round the axis and above the floor. Thicker, the
    /// smoke the swirl flings out dies away before it nears the box.
    pub wall: f32,
    /// The extra fade at the faces, a rate a second at the face itself.
    pub wall_decay: f32,

    /// How hard heat lifts, sides a second squared per unit of temperature.
    /// Low, flames bend round the sphere; high, they shoot straight up.
    pub buoyancy: f32,
    /// What the low band at full adds to the lift, so heavy music stands
    /// the column taller.
    pub low_buoyancy: f32,
    /// How hard smoke sinks, sides a second squared per unit of density.
    pub weight: f32,
    /// The swirl's speed at its radius with the mid band silent, sides a
    /// second.
    pub swirl_speed: f32,
    /// What the mid band at full adds to the swirl's speed.
    pub mid_swirl: f32,
    /// The swirl's radius: inside it the gas turns as a solid, outside it
    /// the speed falls off with distance. In sides.
    pub swirl_radius: f32,
    /// How fast the gas takes up the swirl's speed, a rate a second.
    pub swirl_grip: f32,
    /// Vorticity confinement with the high band silent: how hard small
    /// curls get fed back.
    pub confinement: f32,
    /// What the high band at full adds to the confinement.
    pub high_confinement: f32,
    /// How hard a field of noise shakes hot gas, sides a second squared at
    /// full heat. Zero, a burst rises as one smooth bulb; up, it tears into
    /// flickering tongues.
    pub turbulence: f32,
    /// What the high band at full adds to the shaking: bright music makes
    /// a busier fire.
    pub high_turbulence: f32,
    /// The share of the shaking cool smoke gets. Up, plumes wobble and
    /// curl; zero, they rise as smooth columns.
    pub smoke_turbulence: f32,
    /// The size of the noise's features, in sides: the width of a tongue.
    pub turbulence_scale: f32,
    /// How fast the noise field drifts, in features a second. Fast is a
    /// nervous flicker, slow a lazy roll.
    pub turbulence_rate: f32,
    /// How finely a burst's spot is cut into tongues: the noise's frequency
    /// over the sphere. Low is two or three fat jets, high many thin ones.
    pub fingers: f32,
    /// The share of a burst's spot that fires, 0..1. Low leaves a few
    /// separate tongues, high a solid sheet of flame.
    pub finger_cover: f32,
    /// The draft's speed high in the cube, sides a second. It carries smoke
    /// out of the top instead of letting it spread into a ceiling.
    pub updraft: f32,
    /// How high above the sphere's centre the draft and the thinning start,
    /// in sides. They grow from there to the top face.
    pub updraft_from: f32,
    /// The extra fade on smoke at the top face, a rate a second, easing in
    /// from `updraft_from`. Smoke dims as it climbs instead of ending in a
    /// line.
    pub rise_thinning: f32,
    /// Drag on all motion, a rate a second.
    pub velocity_decay: f32,
    /// The speed limit, sides a second.
    pub max_speed: f32,
    /// The most smoke a cell can hold.
    pub max_density: f32,
    /// The hottest a cell can get.
    pub max_temperature: f32,
    /// Jacobi iterations in the pressure solve. Fewer is cheaper and lets
    /// the gas compress more.
    pub iterations: u32,
}

impl Default for Tuning {
    fn default() -> Tuning {
        Tuning {
            emitters: 6,
            spot: 0.3,
            shell: 0.03,
            burst_spot: 0.5,
            burst_shell: 0.06,
            idle_seep: 0.45,
            drift: 0.12,
            phase_turn: 0.25,

            pulse_threshold: 0.15,
            pulse_hold: 0.08,
            burst_emitters: 2,
            burst_time: 0.15,

            seep_speed: 0.1,
            burst_speed: 1.6,
            seep_fuel: 0.5,
            seep_heat: 0.6,
            seep_smoke: 0.8,
            burst_fuel: 1.0,
            burst_heat: 1.0,
            expansion: 40.0,

            ignition: 0.15,
            burn_rate: 3.0,
            heat_per_fuel: 0.9,
            smoke_per_fuel: 0.8,
            cooling: 1.3,
            density_decay: 0.25,
            fuel_decay: 1.0,
            wall: 0.12,
            wall_decay: 4.0,

            buoyancy: 1.5,
            low_buoyancy: 0.8,
            weight: 0.08,
            swirl_speed: 0.06,
            mid_swirl: 0.25,
            swirl_radius: 0.25,
            swirl_grip: 1.5,
            confinement: 1.0,
            high_confinement: 4.0,
            turbulence: 3.0,
            high_turbulence: 1.5,
            smoke_turbulence: 0.25,
            turbulence_scale: 0.06,
            turbulence_rate: 0.8,
            fingers: 5.0,
            finger_cover: 0.45,
            updraft: 0.12,
            updraft_from: 0.25,
            rise_thinning: 0.8,
            velocity_decay: 0.2,
            max_speed: 2.0,
            max_density: 1.0,
            max_temperature: 1.5,
            iterations: 36,
        }
    }
}

/// An emitter as the draw sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitter {
    /// The unit direction from the sphere's centre to the emitter.
    pub direction: Vec3,
    /// How hot it's injecting, 0..1: its seep and burst together.
    pub heat: f32,
}

/// The step's uniform, `Params` in `sim_common.wgsl`, in cells and cells a
/// second.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    n: u32,
    radius: f32,
    dt: f32,
    time: f32,

    seep: f32,
    spot: f32,
    shell: f32,
    seep_speed: f32,

    burst_speed: f32,
    seep_fuel: f32,
    seep_heat: f32,
    seep_smoke: f32,

    burst_fuel: f32,
    burst_heat: f32,
    expansion: f32,
    ignition: f32,

    burn_rate: f32,
    heat_per_fuel: f32,
    smoke_per_fuel: f32,
    cooling: f32,

    density_decay: f32,
    fuel_decay: f32,
    wall: f32,
    wall_decay: f32,

    buoyancy: f32,
    weight: f32,
    swirl_speed: f32,
    swirl_radius: f32,

    swirl_grip: f32,
    confinement: f32,
    velocity_decay: f32,
    max_speed: f32,

    max_density: f32,
    max_temperature: f32,
    count: u32,
    turbulence: f32,

    turbulence_scale: f32,
    turbulence_rate: f32,
    smoke_turbulence: f32,
    fingers: f32,

    finger_cover: f32,
    updraft: f32,
    updraft_from: f32,
    rise_thinning: f32,

    burst_spot: f32,
    burst_shell: f32,
    _pad: [f32; 2],

    emitters: [[f32; 4]; MAX_EMITTERS],
}

/// The stages in the order a step runs them, for the timings.
const STAGES: [&str; 7] = [
    "advect",
    "correct",
    "curl",
    "forces",
    "divergence",
    "jacobi",
    "project",
];

struct Pipelines {
    advect: wgpu::ComputePipeline,
    correct: wgpu::ComputePipeline,
    curl: wgpu::ComputePipeline,
    forces: wgpu::ComputePipeline,
    divergence: wgpu::ComputePipeline,
    jacobi: wgpu::ComputePipeline,
    project: wgpu::ComputePipeline,
}

/// GPU timestamps around every pass, when the device has them.
struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    count: u32,
}

pub struct Sim {
    gpu: Gpu,
    tuning: Tuning,
    pipelines: Pipelines,
    params: wgpu::Buffer,
    trilinear: wgpu::Sampler,
    timer: Option<Timer>,

    /// Ember's own clock, so the scene moves with no music.
    time: f64,
    trigger: Trigger,
    /// The next emitter a burst fires.
    next: usize,
    /// Bursts fired since the start, for the log.
    fired: u64,
    bursts: [f32; MAX_EMITTERS],
    seep: f32,
    emitters: Vec<Emitter>,
}

impl Sim {
    pub fn new(gpu: &Gpu) -> Sim {
        Sim::with_tuning(gpu, Tuning::default())
    }

    pub fn with_tuning(gpu: &Gpu, tuning: Tuning) -> Sim {
        let common = include_str!("shaders/sim_common.wgsl");
        let pipeline =
            |label: &str, source: &str| gpu.compute(label, &format!("{common}\n{source}"), "main");
        let pipelines = Pipelines {
            advect: pipeline("sim advect", include_str!("shaders/sim_advect.wgsl")),
            correct: pipeline("sim correct", include_str!("shaders/sim_correct.wgsl")),
            curl: pipeline("sim curl", include_str!("shaders/sim_curl.wgsl")),
            forces: pipeline("sim forces", include_str!("shaders/sim_forces.wgsl")),
            divergence: pipeline(
                "sim divergence",
                include_str!("shaders/sim_divergence.wgsl"),
            ),
            jacobi: pipeline("sim jacobi", include_str!("shaders/sim_jacobi.wgsl")),
            project: pipeline("sim project", include_str!("shaders/sim_project.wgsl")),
        };

        let trilinear = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sim trilinear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let mut tuning = tuning;
        tuning.emitters = tuning.emitters.clamp(1, MAX_EMITTERS as u32);
        tuning.iterations = tuning.iterations.max(1);

        // Two timestamps a pass: five stages, the iterations, the projection.
        let timer = gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| Timer::new(gpu, 2 * (6 + tuning.iterations)));

        Sim {
            gpu: gpu.clone(),
            tuning,
            pipelines,
            params: gpu.uniform("sim params", &Params::zeroed()),
            trilinear,
            timer,
            time: 0.0,
            trigger: Trigger::default(),
            next: 0,
            fired: 0,
            bursts: [0.0; MAX_EMITTERS],
            seep: 0.0,
            emitters: Vec::new(),
        }
    }

    /// The emitters as they stood for the last step, at most
    /// [`MAX_EMITTERS`] of them.
    pub fn emitters(&self) -> &[Emitter] {
        &self.emitters
    }

    /// How many bursts have fired since the start.
    pub fn fired(&self) -> u64 {
        self.fired
    }

    /// Advances the fields by `dt` seconds and submits the work.
    pub fn step(&mut self, fields: &mut Fields, drive: &Drive, dt: f32) {
        // A hitch longer than this would trace too far in one go.
        let dt = if dt.is_finite() {
            dt.clamp(1.0 / 240.0, 1.0 / 20.0)
        } else {
            1.0 / 60.0
        };
        let drive = Signals::from(drive);
        self.time += f64::from(dt);

        self.move_emitters(&drive, dt);
        let params = self.params(&drive, dt);
        self.gpu
            .queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));

        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let uniform = || self.params.as_entire_binding();
        let mut slot = 0;

        // Velocity and smoke advect together, both along the old velocity.
        // The smoke goes to a scratch volume first, for its correction.
        let group = self.gpu.bind(
            &self.pipelines.advect,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.smoke.read()),
                wgpu::BindingResource::Sampler(&self.trilinear),
                view(fields.velocity.write()),
                view(&fields.advected),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.advect, &group, &mut slot);

        // The correction traces the advected smoke back the other way and
        // puts back what the trilinear sampling blurred off, so plumes keep
        // their edges. It still reads the old velocity.
        let group = self.gpu.bind(
            &self.pipelines.correct,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.smoke.read()),
                view(&fields.advected),
                wgpu::BindingResource::Sampler(&self.trilinear),
                view(fields.smoke.write()),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.correct, &group, &mut slot);
        fields.velocity.swap();
        fields.smoke.swap();

        // The curl's strength goes in the divergence pair, which the forces
        // read and the divergence pass then overwrites.
        let group = self.gpu.bind(
            &self.pipelines.curl,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.divergence.write()),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.curl, &group, &mut slot);
        fields.divergence.swap();

        let group = self.gpu.bind(
            &self.pipelines.forces,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.smoke.read()),
                view(fields.divergence.read()),
                view(fields.velocity.write()),
                view(fields.smoke.write()),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.forces, &group, &mut slot);
        fields.velocity.swap();
        fields.smoke.swap();

        let group = self.gpu.bind(
            &self.pipelines.divergence,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.divergence.write()),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.divergence, &group, &mut slot);
        fields.divergence.swap();

        // The solve starts from the last step's pressure. The iterations
        // alternate between two bind groups, so those are built once.
        let jacobi = |fields: &Fields| {
            self.gpu.bind(
                &self.pipelines.jacobi,
                &[
                    uniform(),
                    view(fields.pressure.read()),
                    view(fields.divergence.read()),
                    view(fields.pressure.write()),
                ],
            )
        };
        let even = jacobi(fields);
        fields.pressure.swap();
        let odd = jacobi(fields);
        fields.pressure.swap();

        for i in 0..self.tuning.iterations {
            let group = if i.is_multiple_of(2) { &even } else { &odd };
            self.dispatch(&mut encoder, &self.pipelines.jacobi, group, &mut slot);
            fields.pressure.swap();
        }

        let group = self.gpu.bind(
            &self.pipelines.project,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.pressure.read()),
                view(fields.velocity.write()),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.project, &group, &mut slot);
        fields.velocity.swap();

        if let Some(timer) = &self.timer {
            timer.record(&mut encoder);
        }
        self.gpu.queue.submit([encoder.finish()]);
    }

    /// The GPU time of each stage of the last step in milliseconds, the
    /// Jacobi iterations summed, and the whole step from its first pass's
    /// start to its last pass's end. Waits for the GPU. `None` when the
    /// device has no timestamp queries.
    pub fn timings(&self) -> Option<(Vec<(&'static str, f64)>, f64)> {
        let timer = self.timer.as_ref()?;
        let ticks = timer.read(&self.gpu)?;
        let period = f64::from(self.gpu.queue.get_timestamp_period());
        let ms = |begin: u64, end: u64| end.saturating_sub(begin) as f64 * period / 1e6;
        let pass = |i: usize| ms(ticks[2 * i], ticks[2 * i + 1]);

        let iterations = self.tuning.iterations as usize;
        let mut stages: Vec<(&'static str, f64)> = STAGES[..5]
            .iter()
            .enumerate()
            .map(|(i, &name)| (name, pass(i)))
            .collect();
        stages.push((STAGES[5], (5..5 + iterations).map(pass).sum()));
        stages.push((STAGES[6], pass(5 + iterations)));

        let total = ms(ticks[0], ticks[ticks.len() - 1]);
        Some((stages, total))
    }

    fn dispatch(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::ComputePipeline,
        group: &wgpu::BindGroup,
        slot: &mut u32,
    ) {
        let timestamp_writes = self
            .timer
            .as_ref()
            .map(|timer| wgpu::ComputePassTimestampWrites {
                query_set: &timer.set,
                beginning_of_pass_write_index: Some(2 * *slot),
                end_of_pass_write_index: Some(2 * *slot + 1),
            });
        *slot += 1;

        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: None,
            timestamp_writes,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(N / 4, N / 4, N / 4);
    }

    /// Turns the emitters with the phase and the clock, fires bursts on new
    /// pulses and lets the old ones die down.
    fn move_emitters(&mut self, drive: &Signals, dt: f32) {
        let tuning = &self.tuning;
        let count = tuning.emitters as usize;

        let decay = (-dt / tuning.burst_time.max(1e-3)).exp();
        for burst in &mut self.bursts {
            *burst *= decay;
        }

        if self.trigger.fires(drive.pulse, tuning, dt) {
            self.fired += 1;
            for _ in 0..tuning.burst_emitters.min(tuning.emitters) {
                let burst = &mut self.bursts[self.next];
                *burst = burst.max(drive.pulse);
                self.next = (self.next + 1) % count;
            }
        }

        self.seep = tuning.idle_seep + (1.0 - tuning.idle_seep) * drive.low;

        // Spread in a spiral by the golden angle, bobbing a little, all
        // turning together. The turn wraps in f64 so hours of play keep it
        // exact.
        let turn = (self.time * f64::from(tuning.drift)
            + f64::from(drive.phase) * f64::from(tuning.phase_turn))
        .rem_euclid(std::f64::consts::TAU) as f32;
        let clock = (self.time % 3600.0) as f32;

        self.emitters.clear();
        for i in 0..count {
            let f = i as f32;
            let along = (f + 0.5) / count as f32;
            let bob = 0.1 * (clock * 0.31 + f * 2.1).sin();
            let height = (0.75 - 1.35 * along + bob).clamp(-0.95, 0.95);
            let azimuth = f * 2.399_963 + turn + 0.15 * (clock * 0.23 + f * 1.3).sin();
            let ring = (1.0 - height * height).sqrt();
            let direction = Vec3::new(ring * azimuth.cos(), height, ring * azimuth.sin());

            let heat = self.seep * tuning.seep_heat + self.bursts[i] * tuning.burst_heat;
            self.emitters.push(Emitter {
                direction,
                heat: heat.clamp(0.0, 1.0),
            });
        }
    }

    fn params(&self, drive: &Signals, dt: f32) -> Params {
        let t = &self.tuning;
        let cells = N as f32;

        let mut emitters = [[0.0; 4]; MAX_EMITTERS];
        for (slot, (emitter, burst)) in emitters
            .iter_mut()
            .zip(self.emitters.iter().zip(self.bursts))
        {
            *slot = emitter.direction.extend(burst).to_array();
        }

        Params {
            n: N,
            radius: SPHERE_RADIUS * cells,
            dt,
            time: (self.time % 3600.0) as f32,

            seep: self.seep,
            spot: 1.0 / (1.0 - t.spot.cos()).max(1e-4),
            shell: t.shell * cells,
            seep_speed: t.seep_speed * cells,

            burst_speed: t.burst_speed * cells,
            seep_fuel: t.seep_fuel,
            seep_heat: t.seep_heat,
            seep_smoke: t.seep_smoke,

            burst_fuel: t.burst_fuel,
            burst_heat: t.burst_heat,
            expansion: t.expansion,
            ignition: t.ignition,

            burn_rate: t.burn_rate,
            heat_per_fuel: t.heat_per_fuel,
            smoke_per_fuel: t.smoke_per_fuel,
            cooling: t.cooling,

            density_decay: t.density_decay,
            fuel_decay: t.fuel_decay,
            wall: t.wall * cells,
            wall_decay: t.wall_decay,

            buoyancy: (t.buoyancy + t.low_buoyancy * drive.low) * cells,
            weight: t.weight * cells,
            swirl_speed: (t.swirl_speed + t.mid_swirl * drive.mid) * cells,
            swirl_radius: t.swirl_radius * cells,

            swirl_grip: t.swirl_grip,
            confinement: t.confinement + t.high_confinement * drive.high,
            velocity_decay: t.velocity_decay,
            max_speed: t.max_speed * cells,

            max_density: t.max_density,
            max_temperature: t.max_temperature,
            count: t.emitters,
            turbulence: (t.turbulence + t.high_turbulence * drive.high) * cells,

            turbulence_scale: t.turbulence_scale * cells,
            turbulence_rate: t.turbulence_rate,
            smoke_turbulence: t.smoke_turbulence,
            fingers: t.fingers,

            finger_cover: t.finger_cover,
            updraft: t.updraft * cells,
            updraft_from: t.updraft_from * cells,
            rise_thinning: t.rise_thinning,

            burst_spot: 1.0 / (1.0 - t.burst_spot.cos()).max(1e-4),
            burst_shell: t.burst_shell * cells,
            _pad: [0.0; 2],

            emitters,
        }
    }
}

/// Which pulses fire a burst: one at least `pulse_threshold` that beats the
/// earlier ones decayed over `pulse_hold`, so a held or decaying pulse fires
/// once. On the CPU alone, so a burst count can be worked out without a GPU.
#[derive(Clone, Copy, Debug, Default)]
pub struct Trigger {
    /// The earlier pulses, decayed, which a new one has to beat to fire.
    held: f32,
}

impl Trigger {
    /// Whether `pulse`, this step's, fires a burst.
    pub fn fires(&mut self, pulse: f32, tuning: &Tuning, dt: f32) -> bool {
        let pulse = if pulse.is_finite() {
            pulse.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fires = pulse >= tuning.pulse_threshold && pulse > self.held;

        let hold = (-dt / tuning.pulse_hold.max(1e-3)).exp();
        self.held = (self.held * hold).max(pulse);
        fires
    }
}

fn view(volume: &Volume) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::TextureView(&volume.view)
}

/// The drive's values the simulation reads: each finite and in 0..1, but
/// the phase, which is only finite.
struct Signals {
    low: f32,
    mid: f32,
    high: f32,
    pulse: f32,
    phase: f32,
}

impl From<&Drive> for Signals {
    fn from(drive: &Drive) -> Signals {
        let unit = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };

        Signals {
            low: unit(drive.low),
            mid: unit(drive.mid),
            high: unit(drive.high),
            pulse: unit(drive.pulse),
            phase: if drive.phase.is_finite() {
                drive.phase
            } else {
                0.0
            },
        }
    }
}

impl Timer {
    fn new(gpu: &Gpu, count: u32) -> Timer {
        let size = u64::from(count) * wgpu::QUERY_SIZE as u64;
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
                label: Some("sim timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count,
            }),
            resolve: buffer(
                "sim timestamps resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            read: buffer(
                "sim timestamps read",
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            ),
            count,
        }
    }

    fn record(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.resolve_query_set(&self.set, 0..self.count, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, None);
    }

    fn read(&self, gpu: &Gpu) -> Option<Vec<u64>> {
        let bytes = map(gpu, &self.read)?;
        Some(bytemuck::pod_collect_to_vec(&bytes))
    }
}

/// Maps all of `buffer` for reading, waits for it, copies it out and
/// unmaps it.
pub fn map(gpu: &Gpu, buffer: &wgpu::Buffer) -> Option<Vec<u8>> {
    let (done, mapped) = std::sync::mpsc::channel();
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = done.send(result);
    });
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    mapped.recv().ok()?.ok()?;

    let bytes = slice.get_mapped_range().ok()?.to_vec();
    buffer.unmap();
    Some(bytes)
}

/// Reads an `Rgba16Float` volume back to the CPU, x fastest, then y, then
/// z. Waits for the GPU.
pub fn read_volume(gpu: &Gpu, volume: &Volume) -> Vec<[f32; 4]> {
    let row = N * 8;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sim volume readback"),
        size: u64::from(row * N * N),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        volume.texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(N),
            },
        },
        wgpu::Extent3d {
            width: N,
            height: N,
            depth_or_array_layers: N,
        },
    );
    gpu.queue.submit([encoder.finish()]);

    let bytes = map(gpu, &buffer).expect("the volume readback failed");
    let halves: Vec<u16> = bytemuck::pod_collect_to_vec(&bytes);
    halves
        .as_chunks::<4>()
        .0
        .iter()
        .map(|texel| texel.map(from_half))
        .collect()
}

/// IEEE half to f32, so the readback needs no crate for it.
fn from_half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let mantissa = f32::from(bits & 0x3ff);

    match exponent {
        0 => sign * mantissa * 2f32.powi(-24),
        31 if mantissa == 0.0 => sign * f32::INFINITY,
        31 => f32::NAN,
        _ => sign * (1.0 + mantissa / 1024.0) * 2f32.powi(exponent - 15),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu() -> Option<Gpu> {
        match Gpu::new() {
            Ok((gpu, _)) => Some(gpu),
            Err(why) => {
                eprintln!("skipped, no GPU: {why}");
                None
            }
        }
    }

    /// A cell's centre relative to the sphere's, in cells, by its index in
    /// a readback.
    fn centre(i: usize) -> Vec3 {
        let i = i as u32;
        let cell = Vec3::new((i % N) as f32, ((i / N) % N) as f32, (i / (N * N)) as f32);
        cell + 0.5 - 0.5 * N as f32
    }

    /// The mean temperature in the six cells above the sphere's surface.
    fn surface_heat(smoke: &[[f32; 4]]) -> f64 {
        let radius = SPHERE_RADIUS * N as f32;
        let (sum, cells) = smoke
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                let r = centre(*i).length();
                r >= radius && r < radius + 6.0
            })
            .fold((0.0, 0u32), |(sum, cells), (_, s)| {
                (sum + f64::from(s[1]), cells + 1)
            });
        sum / f64::from(cells)
    }

    #[test]
    fn stays_finite_bounded_and_out_of_the_sphere() {
        let Some(gpu) = gpu() else { return };
        let mut fields = Fields::new(&gpu);
        let mut sim = Sim::new(&gpu);
        let tuning = Tuning::default();

        // Everything at full, the pulse held, the step jittering between
        // 120 and 30 a second.
        let drive = Drive {
            low: 1.0,
            mid: 1.0,
            high: 1.0,
            level: 1.0,
            pulse: 1.0,
            phase: 0.0,
            ..Default::default()
        };
        let mut seed = 1u32;
        for _ in 0..200 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let u = (seed >> 8) as f32 / (1 << 24) as f32;
            sim.step(
                &mut fields,
                &drive,
                1.0 / 120.0 + u * (1.0 / 30.0 - 1.0 / 120.0),
            );
        }

        let smoke = read_volume(&gpu, fields.smoke.read());
        let velocity = read_volume(&gpu, fields.velocity.read());
        let radius = SPHERE_RADIUS * N as f32;
        let max_speed = tuning.max_speed * N as f32;
        let mut total = 0.0f64;

        for (i, (s, v)) in smoke.iter().zip(&velocity).enumerate() {
            assert!(
                s.iter().chain(v).all(|x| x.is_finite()),
                "not finite at {i}"
            );
            assert!(
                s[0] >= 0.0 && s[0] <= tuning.max_density * 1.01,
                "density {}",
                s[0]
            );
            assert!(
                s[1] >= 0.0 && s[1] <= tuning.max_temperature * 1.01,
                "heat {}",
                s[1]
            );

            let v = Vec3::new(v[0], v[1], v[2]);
            assert!(v.length() <= max_speed * 1.01, "speed {}", v.length());
            total += f64::from(s[0]);

            let p = centre(i);
            let r = p.length();
            if r < radius {
                assert_eq!(v, Vec3::ZERO, "flow inside the sphere at {p}");
                assert_eq!(s[0], 0.0, "smoke inside the sphere at {p}");
            } else if r < radius + 1.5 {
                let inward = -v.dot(p / r);
                assert!(
                    inward < 0.01 * v.length() + 0.01,
                    "flow into the sphere at {p}: {inward}"
                );
            }
        }

        // The cube never fills: all the smoke together would fill a twentieth
        // of it at most.
        let full = f64::from(N * N * N) * f64::from(tuning.max_density);
        eprintln!("density {:.4} of a full cube", total / full);
        assert!(
            total < 0.05 * full,
            "density {:.4} of a full cube",
            total / full
        );
    }

    #[test]
    fn a_pulse_heats_the_surface_then_it_cools() {
        let Some(gpu) = gpu() else { return };
        let mut fields = Fields::new(&gpu);
        let mut sim = Sim::new(&gpu);
        let rest = Drive::default();
        let dt = 1.0 / 60.0;

        for _ in 0..120 {
            sim.step(&mut fields, &rest, dt);
        }
        let before = surface_heat(&read_volume(&gpu, fields.smoke.read()));

        let pulse = Drive {
            pulse: 1.0,
            ..Default::default()
        };
        sim.step(&mut fields, &pulse, dt);

        // A sample every five steps for two and a half seconds.
        let mut heat = Vec::new();
        for i in 1..=150u32 {
            sim.step(&mut fields, &rest, dt);
            if i.is_multiple_of(5) {
                heat.push(surface_heat(&read_volume(&gpu, fields.smoke.read())));
            }
        }

        let peak = heat.iter().copied().fold(0.0, f64::max);
        let after = *heat.last().unwrap();
        eprintln!("surface heat before {before:.4}, peak {peak:.4}, after {after:.4}");

        let peak_at = heat.iter().position(|&h| h == peak).unwrap();
        assert!(peak_at < 6, "the peak came late, sample {peak_at}");
        assert!(
            peak > 2.0 * before && peak - before > 0.005,
            "no rise: {before} to {peak}"
        );
        assert!(
            after - before < 0.25 * (peak - before),
            "no fall: {peak} to {after}"
        );
    }
}
