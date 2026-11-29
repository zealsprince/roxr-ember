//! The draw: the particles added up into a density image, a blurred copy
//! of it for the veil, a light volume, the volume march into an HDR image
//! with the particles' light resolved from their density, a bloom chain and
//! the post pass into the rgba8 image the readback maps. Everything but the
//! particles is compute, each step in a pass of its own, since wgpu puts no
//! barrier between dispatches in one pass. The particles are lines in a
//! render pass, blended additively into the density image.
//!
//! The sphere at the centre is dark. The jets light it at their vents and
//! light the smoke near their roots, each in its own colour, and the gas
//! glows by its heat in the colour its jet gave it.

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

/// The light volume's cells a side: half the grid's.
const LIGHT_N: u32 = N / 2;

/// The bloom chain's levels, the first at half the output's size.
const BLOOM_LEVELS: usize = 5;

/// The HDR image and the bloom chain.
const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The main loop steps at 60 Hz and draws once a step.
const FRAME: f32 = 1.0 / 60.0;

/// How much of a pulse's flash is left after each frame.
const FLASH_DECAY: f32 = 0.8;

/// One grid cell, in units of the cube's side.
const CELL: f32 = 1.0 / N as f32;

/// The march's step: a cell and a half. The trilinear lookup already blurs
/// over a cell, and each ray's random start hides the steps as grain. Down
/// to one cell costs a third more on the march for no detail an eye finds.
const STEP: f32 = 1.5 * CELL;

// The look. Each says what an eye sees change when it moves.

/// How bright gas glows per unit of heat. Up, the volume's haze brightens
/// against the particles' strands; down, it sinks behind them.
const EMISSION: f32 = 3.0;
/// What a pulse's flash adds to `EMISSION` for its few frames.
const FLASH_EMISSION: f32 = 3.0;
/// How steeply brightness follows heat. Higher, only the jets' hot cores
/// show and their trails go dark early; lower, the trails glow evenly.
const EMISSION_EXPONENT: f32 = 2.0;
/// Heat to a place on the ramp. Up, more of a jet climbs to its full hue
/// and towards white; down, it stays deep.
const RAMP_SCALE: f32 = 0.9;
/// How much light glowing gas throws on the smoke round it.
const FIRE_LIGHT: f32 = 0.6;
/// How brightly the vents light the smoke round them.
const VENT_LIGHT: f32 = 0.5;
/// How bright a vent shines on the sphere. Up, the roots blaze; down, the
/// sphere stays a dark body with the jets alone bright.
const VENT_GLOW: f32 = 2.2;
/// How much light smoke scatters rather than absorbs.
const ALBEDO: f32 = 0.6;
/// How quickly smoke blocks light, per unit of density. Low: the volume is
/// a thin veil under the strands rather than fog over them.
const EXTINCTION: f32 = 9.0;
/// A particle's weight in the density image at 1080 lines, scaled with the
/// image's height so the count per pixel is the same at any size. Up, it's
/// as if there were more of them: strands brighten and more of them pass
/// the knees towards white; down, the thin ones sink into the dark.
const PARTICLE_WEIGHT: f32 = 0.05;
/// How bright a unit of particle density shines. Up, every strand
/// brightens and the faint veils between folds come up out of the dark;
/// down, only the folds and the roots show.
const DENSITY_GLOW: f32 = 2.6;
/// The density past which strands burn towards white, and how fast. Down,
/// whole jets wash out pale; up, only the root and the densest crossings
/// go white and the body keeps its colour.
const WHITE_FROM: f32 = 1.2;
const WHITE_GAIN: f32 = 1.2;
/// How bright the veil, the blurred density, is added back. Up, a soft
/// glow fills the gaps between strands; down, the gaps go black.
const VEIL: f32 = 0.3;
/// How long a streak is, in seconds of the particle's motion. Up, fast
/// particles at the root draw long rays; down, everything is short dashes.
const STREAK: f32 = 0.012;
/// The place on the ramp a particle's colour is taken at. Up, paler and
/// brighter; down, deeper and darker. White comes from density instead.
const PARTICLE_RAMP: f32 = 0.9;
/// Where the draw's fade towards the cube's faces starts and where it's
/// full, in sides by the mode's norm. Down, the gas and the strands die out
/// closer in; up, they run towards the frame's edges.
const FADE: (f32, f32) = (0.37, 0.485);
/// Where bloom starts, in HDR brightness, and how soft the start is. Down,
/// more of the picture glows; up, only the roots do.
const BLOOM_THRESHOLD: f32 = 0.9;
const BLOOM_KNEE: f32 = 0.5;
/// How much bloom is added, at rest and on a pulse's flash. Up, a halo
/// round every jet; too far and the picture goes misty.
const BLOOM: f32 = 0.06;
const FLASH_BLOOM: f32 = 0.06;
/// How hard a full blast flashes against a kick's flash elsewhere. The flash
/// fades by `FLASH_DECAY` a frame, so it's gone in a fifth of a second. Up,
/// a blast whites out the frame for its moment; down, it's a kick's flash.
const BLAST_FLASH: f32 = 3.0;

// Lit smoke, the ink's. Each says what an eye sees change.

/// How quickly ink blocks light, per unit of density. Up, the plumes go
/// solid and their shadows black; down, they're a tinted fog you see the
/// ground through.
const INK_EXTINCTION: f32 = 110.0;
/// The key light's strength and the ambient's. Up on the key, the lit side
/// of each plume brightens against its shadow; up on the ambient, the
/// shadows open up and the plume flattens.
const INK_KEY: f32 = 2.2;
const INK_AMBIENT: f32 = 0.07;
/// The ink's lightness before it's lit, in Oklab. Down, the dye is deep
/// and reads as ink on a pale ground; up, it's pale smoke that needs a dark
/// one.
const INK_LIGHTNESS: f32 = 0.5;
/// How fast the particles cover what's behind them, per unit of their
/// density. Up, the plumes' edges go crisp and solid; down, the grid's soft
/// volume shows through and the edges blur.
const INK_COVER: f32 = 0.6;
/// How much more light a plume sends on when it's between the eye and the
/// light, 0..1. Up, plumes against the light get bright rims; zero, the
/// light scatters evenly.
const INK_FORWARD: f32 = 0.35;
/// Where the key light comes from, in the camera's frame: x to the right,
/// y up, z towards the eye. From the upper left and a little in front, so
/// each plume's left face is lit and its right side and folds fall into
/// its own shadow.
const INK_LIGHT: [f32; 3] = [-0.8, 0.55, 0.3];

// The print, how a glowing scene lies on a light theme's ground. The light
// the scene would give on the dark is turned to pigment: its hue absorbs the
// rest of the spectrum from the ground, its brightness sets how much, and the
// hottest of it, which burns white on the dark, burns dark on paper. Each
// says what an eye sees change.

/// How much a spark weighs in the density image. A particle of gas is far
/// too faint to see alone and the resolve sinks a thin scatter of them into
/// the dark; a spark is drawn to show alone, a line a pixel wide at any
/// size, so its weight is past that knee and doesn't follow the image's
/// height. Up, each spark is a bright stroke and a shower blazes white;
/// down, they sink into the gas.
const SPARK_WEIGHT: f32 = 0.7;
/// How long a spark's streak is against a particle's at the same speed. Up,
/// sparks draw long thin rays; down, dashes. At 8 they ran a tenth of the
/// cube's side and read as scratches.
const SPARK_STREAK: f32 = 2.5;
/// The place on the ramp a spark's colour is taken at: a little up from its
/// jet's colour, so it reads hot but keeps its hue instead of white.
const SPARK_RAMP: f32 = 1.0;
/// How much brighter a kick's wave makes the gas it passes, at full strength
/// and the middle of Beat Pulse. Up, a ring of light runs down every trail
/// on a kick; zero, the wave only shoves.
const WAVE_GLOW: f32 = 0.9;

/// How hard the jets' hole bends light: the deflection, in radians, of a
/// ray grazing a point a side from its centre, so a ray grazing the hole's
/// rim bends by this over its radius. Up, the gas behind the hole wraps
/// round its rim in a wider ring and the far side shows through it; down,
/// the hole is a plain dark disc.
const LENS: f32 = 0.05;
/// How bright the gas spiralling down the hole's throat glows, in the colours
/// of the jets round it. Up, the void fills with dim curling arms falling
/// in; zero, it's black.
const THROAT: f32 = 0.1;
/// How bright the photon ring round the hole burns, in its jets' colours,
/// and how much a kick and the level lift it. Up, a hard bright circle
/// marks the rim; down, the rim is drawn by the bent gas alone.
const PHOTON_RING: f32 = 0.5;
const PHOTON_KICK: f32 = 1.5;
/// How much a mote weighs in the density image, a speck alone, and how much
/// of its brightness the highs lift. Up on the weight, the dust is a haze;
/// up on the twinkle, the highs make it sparkle.
const MOTE_WEIGHT: f32 = 0.12;
const MOTE_TWINKLE: f32 = 2.0;
/// How far round a hovering pointer the particles light up, as a share of
/// the picture's height. The glow's strength is the particles' shader's.
const HOVER_REACH: f32 = 0.07;
/// How long a mote's streak is, in seconds of its motion. Up, the dust draws
/// lines and round the hole they read as hair; down, specks.
const MOTE_STREAK: f32 = 0.004;
/// How near the eye the gas fades out, from gone to full, in sides: far
/// enough that a jet aimed at the camera doesn't smear the frame with the
/// grid's cells, which close up are wider than a hand.
const NEAR: (f32, f32) = (0.4, 0.62);
/// How far from the eye inside the volume a pixel's width is measured, for
/// the shortest streak, in sides: about where the near traces lie.
const INSIDE_PIXEL_AT: f32 = 0.5;
/// How far apart the copies of the circuit's field lie, in sides: the
/// volume's own side halved, `circuit.rs`'s `FOLD`.
const CIRCUIT_REPEAT: f32 = crate::circuit::FOLD;

// Depth of field. Each says what an eye sees change.

/// The blur radius of the three out-of-focus layers, as shares of the
/// picture's height, so a scene blurs alike at any size. A particle between
/// two radii is shared between their layers. Up on the last, the farthest
/// and nearest particles melt into wider, fainter discs; down, the blur
/// stops sooner and the depths flatten.
const DOF_LAYERS: [f32; 3] = [0.004, 0.011, 0.026];
/// The blur under which a particle stays wholly sharp, in pixels. Up, a
/// thicker slab round the focus is untouched; down, even a particle a hair
/// off it softens.
const DOF_SHARP: f32 = 0.7;
/// How many working texels a layer's radius may span before the layer is
/// worked at half the size again. Up, rounder discs at more cost; down, the
/// blur turns to a plain smear.
const DOF_TEXELS: f32 = 2.5;
/// The picture height past which depth of field draws lean, in lines: the
/// sharp particles take their own knee rather than reading every layer's
/// at each pixel, and the veil comes from the sharp ones alone. At 2160
/// lines that's about 0.4 ms of the draw back, and the difference shows
/// only where a faint strand passes from sharp to blurred.
const DOF_LEAN: u32 = 1600;
/// How long the focus takes to follow what it's on, to 1/e in seconds. Up,
/// a head racing off leaves the focus behind it for a moment; down, the
/// focus snaps after every turn.
const FOCUS_EASE: f32 = 0.6;
/// How long the blur takes to come in or go out, when the setting changes
/// or a scene with it hands to one without, to 1/e in seconds.
const APERTURE_EASE: f32 = 0.5;
/// How much the level opens the aperture either side of its middle. Up, a
/// loud passage visibly deepens the blur round the focus; zero, it holds.
const DOF_BREATHE: f32 = 0.2;
/// The nearest the focus comes to the eye, in sides, so a subject passing
/// through the camera doesn't blur the whole frame.
const FOCUS_NEAREST: f32 = 0.05;

// A change of scene. The gas and the particles carry over and the camera
// glides, which hands most scenes to the next well. A camera that ends up
// close in or inside the field lands in the old scene's gas, though, and a
// cut into the field shows its first second of tracks still being laid.
// Each says what an eye sees change.

/// Into or out of the field: the picture cuts to dark on the change and
/// comes up over this many seconds while the new scene lays its first
/// lines. Up, a slow fade from black; down, the half-laid field shows.
const CHANGE_DIP: f32 = 1.0;
/// To a camera close in or inside the field: the gas eases in over this
/// many seconds, and gas near the lens with it, so the old scene's smoke
/// round the lens never fogs the frame; and the old scene's particles fade
/// out over the second.
const CHANGE_HAZE: f32 = 4.0;
const CHANGE_OLD: f32 = 0.8;

// The backdrop. Text sits over it at partial opacity, so the scene there is
// dimmer and softer: fainter strands over a fuller veil, fewer white-hot
// cores, little bloom and a flash a third as strong. The ground is left
// exactly as it is, so the window round the panels still matches it. Each
// is a multiple of the panel's look; 1 everywhere is the panel's.

/// Multiples of the look, see above.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Calm {
    /// The particles' weight: down, the strands fade towards the veil.
    particles: f32,
    /// The veil, the blurred density: up, a soft glow takes the strands'
    /// place, which reads under text where fine strands flicker.
    veil: f32,
    /// How fast dense strands burn white.
    white: f32,
    /// The gas's own glow, and the bloom.
    emission: f32,
    bloom: f32,
    /// A pulse's flash, everywhere it shows.
    flash: f32,
    /// The jets' photon ring.
    ring: f32,
    /// The motes' weight and how much the highs make them twinkle.
    motes: f32,
    twinkle: f32,
    /// The highs' shimmer and a line's bright tip.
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

/// How a particle's hot root is found: by the sphere's skin, by the
/// nearest jet, fading in from the nearest jet, or not at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Roots {
    Sphere = 0,
    Jets = 1,
    Open = 2,
    None = 3,
}

/// How a mode draws, on top of the shared look above.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Style {
    /// How bright the sphere burns itself. 0 is the jets' dark sphere.
    orb: f32,
    /// Lit smoke in place of glowing gas.
    lit: bool,
    roots: Roots,
    /// How bright the head's core burns. 0 for no core.
    core: f32,
    /// How much of the light round it the smoke scatters, as a multiple of
    /// the shared albedo. Down, smoke is dark and only shows against what
    /// glows behind it.
    albedo: f32,
    /// Multiples of the particles' weight, the gas's emission, the veil
    /// and the bloom, and the vignette itself.
    particles: f32,
    emission: f32,
    veil: f32,
    bloom: f32,
    vignette: f32,
    /// A multiple of how fast dense strands burn towards white.
    white: f32,
    /// The brightest the particles' light gets however densely they lie, in
    /// units of their density, or 0 for no limit.
    shoulder: f32,
    /// The density below which particles fade faster than their count, or
    /// 0 for the march's own.
    knee: f32,
    /// The place on the ramp the particles' colour is taken at, as a
    /// multiple of the shared one.
    ramp: f32,
    /// A multiple of the orb's hot heart, which goes half towards white.
    heart: f32,
    /// A mote's weight and its streak, in seconds of its motion: specks
    /// for dust, or streaks for debris whose fall should read as motion.
    motes: (f32, f32),
    /// How hard the sphere bends the light passing it, as the deflection
    /// it gives a ray grazing a point a side from its centre, in radians;
    /// 0 for none. Bending light, the sphere is a hole: it draws as a void
    /// with what's behind it smeared round its rim.
    lens: f32,
    /// On paper: how hard the light's hue soaks out the rest of the ground's
    /// colour; how much every bit of light darkens it whatever its hue; how
    /// dark what burns white on the dark goes; how dark the sphere's body
    /// prints, 0 for not at all; and a multiple of the bloom, which on
    /// paper is the pigment bleeding into it.
    print: Print,
    /// Seen from inside a volume that repeats: how far apart the copies
    /// lie, in sides, each particle drawn at its copy nearest the eye, 0 for
    /// none; and how far the eye sees, in sides, past which everything has
    /// faded out, 0 for no limit.
    repeat: f32,
    sight: f32,
    /// How near the eye the gas fades out, from gone to full, in sides.
    near: (f32, f32),
    /// Where the fade towards the faces starts and where it's full, in
    /// sides by the mode's norm.
    fade: (f32, f32),
    /// How much the highs make the particles shimmer, 0 for not at all.
    shimmer: f32,
    /// How much brighter the newest particles are, and for how long, in
    /// seconds: the bright tip of a line still being laid.
    tip: (f32, f32),
    /// Where the depth of field focuses and how strongly, or none for a
    /// scene drawn sharp throughout.
    depth: Option<Depth>,
}

/// A scene's depth of field.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Depth {
    subject: Subject,
    /// A particle's blur as a share of the picture's height for each unit
    /// of |1 - focus / depth|: a particle twice as far as the focus blurs by
    /// half this, one at half the distance by all of it.
    aperture: f32,
}

/// What the focus sits on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Subject {
    /// The orb, the head or the loom the sim centres on.
    Body,
    /// The jets, by how loud each is: where the music is happening.
    Jets,
    /// This far ahead of the eye, in sides.
    Ahead(f32),
}

/// How a glowing scene prints on a light ground. See [`Style::print`].
#[derive(Clone, Copy, Debug, PartialEq)]
struct Print {
    ink: f32,
    grey: f32,
    core: f32,
    body: f32,
    bleed: f32,
}

impl Print {
    /// The jets', which the others start from. A dense saturated print with
    /// dark cores where the roots burn white, and the dark sphere a ball of
    /// ink in the ground's own deepest shade, so it keeps its darkness.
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
            motes: (MOTE_WEIGHT, MOTE_STREAK),
            lens: 0.0,
            print: Print::SHARED,
            repeat: 0.0,
            sight: 0.0,
            near: NEAR,
            fade: FADE,
            shimmer: 0.0,
            tip: (0.0, 0.1),
            depth: None,
        };

        match mode {
            // The sphere is a hole: it bends what's behind it round its rim
            // and draws as a void. On paper it's the ground deepened in its
            // own hue towards the middle, ringed by the pigment its photon
            // ring prints, never a black disc punched in the page.
            Mode::Jets => Style {
                lens: LENS,
                print: Print {
                    body: 0.85,
                    ..Print::SHARED
                },
                ..shared
            },
            // A row of columns of matter, each lit by the heat it left its
            // source with.
            Mode::Row => Style {
                // The columns stand on the floor at full light, as the meter's
                // bars did: matter is born there, so nothing hides its start.
                roots: Roots::None,
                // The sources never stop smoking, so the gas's own glow and the
                // veil would fill the frame with a coloured fog; dimmed, the
                // smoke reads as strands, dark but where a hit lit it. Up,
                // the frame fogs over; down, the smoke is strands alone.
                emission: 0.7,
                veil: 0.8,
                // Lighter particles: the smoke is the gas's own soft sheets
                // with the particles drawing their folds, where at full
                // weight the particles' grain was the smoke.
                particles: 0.8,
                // A lower knee, so the dark smoke off a quiet bar still shows
                // its strands instead of sinking whole into the dark.
                knee: 0.3,
                ..shared
            },
            // The debris streaks as it spirals in, so the whirl reads even
            // where the arms have thinned out.
            Mode::Vortex => Style {
                roots: Roots::Open,
                motes: (2.5 * MOTE_WEIGHT, 6.0 * MOTE_STREAK),
                ..shared
            },
            // Cords of light: each head a white-hot tip, the cord behind it
            // in its colour, heavy enough that one cord on its own reads as
            // a line. The shoulder keeps crossing cords in their own colours
            // instead of burning white where they cross.
            Mode::Ribbons => Style {
                roots: Roots::Jets,
                // The focus on the loudest heads, the cords off it softening
                // into the dark. Up, only the cords at the focus keep their
                // strands; down, the frame flattens to one plane.
                depth: Some(Depth {
                    subject: Subject::Jets,
                    aperture: 0.025,
                }),
                particles: 0.6,
                shoulder: 0.9,
                white: 0.5,
                bloom: 1.0,
                // On paper, strokes of dye with the heads' tips the deepest.
                print: Print {
                    ink: 2.3,
                    bleed: 0.4,
                    ..Print::SHARED
                },
                ..shared
            },
            // Coils of every band lie edge on at the orb's limb, and summed
            // as the jets are drawn they burned to one white ring there.
            Mode::Rings => Style {
                // A dim glass the ribbons are seen across. Up, the strands
                // in front of it vanish into its face.
                orb: 0.3,
                // Its heart dims with it, so it doesn't burn white through
                // the glass.
                heart: 0.3,
                // No white-hot roots: the coils wind over them, so a white
                // root whitened the whole limb.
                roots: Roots::None,
                // Heavy, so a strand that has peeled off still shows. The
                // shoulder caps how bright piled coils get, so they keep
                // their hue; up, the limb burns pale again. The knee sinks
                // the thin scatter between strands into the dark; down, it
                // reads as haze.
                particles: 1.6,
                shoulder: 0.35,
                knee: 2.0,
                // Up, the densest crossings go pale; down, never.
                white: 0.1,
                // Low on the ramp, so each band is a deep dye; up, the
                // coils go pastel and run together.
                ramp: 0.75,
                // The shared bloom: more turned the limb into a halo.
                // On paper, softer pigment, so the coils edge on at the
                // limb print as deep bands rather than one black ring.
                print: Print {
                    ink: 2.2,
                    core: 1.0,
                    // The dim glass prints smoky, half inked, so the rings
                    // read wound round a body and not a hole in the paper.
                    body: 0.55,
                    ..Print::SHARED
                },
                ..shared
            },
            // The head is a point of light dragging its strands: the core
            // burns, and the trail's particles weigh more since there's one
            // trail to fill instead of a sphere of jets.
            Mode::Head => Style {
                roots: Roots::Jets,
                core: 1.0,
                // The focus on the head, the trail going soft as it falls
                // away. Up, the trail melts to a glow behind a sharp head.
                depth: Some(Depth {
                    subject: Subject::Body,
                    aperture: 0.03,
                }),
                particles: 1.4,
                emission: 1.2,
                bloom: 1.4,
                // On paper the core is a drop of ink with its colour round
                // it, and the trail a brush stroke dragged behind.
                print: Print {
                    bleed: 0.45,
                    ..Print::SHARED
                },
                ..shared
            },
            // Neon tubing: each strand's end white-hot, the strands heavy
            // enough that one alone reads as a line, the shoulder keeping
            // the band's colours told apart where its folds pile up, and the
            // knee sinking the faint scatter between them.
            Mode::Loom => Style {
                roots: Roots::Jets,
                // The focus on the lead, the loom's far folds and anything
                // that swings past the lens softening. The camera is close,
                // so the loom's own depth is shallow; down, it's all sharp.
                depth: Some(Depth {
                    subject: Subject::Body,
                    aperture: 0.04,
                }),
                // The camera sits close round the loom, inside the shared
                // near fade, which hid the glow round its lead.
                near: (0.05, 0.15),
                particles: 2.2,
                shoulder: 1.0,
                knee: 1.0,
                white: 0.35,
                bloom: 1.2,
                // On paper, ruled lines of dye, the lead's end the deepest.
                print: Print {
                    ink: 2.4,
                    bleed: 0.35,
                    ..Print::SHARED
                },
                ..shared
            },
            // Thin bright traces in the dark, seen from among them: the
            // field round the eye repeats, the far traces fade into it, and
            // a trace still being laid burns at its head. On paper, fine
            // ruled lines.
            Mode::Circuit => Style {
                roots: Roots::None,
                // A slab of the field a short way ahead of the glide is
                // sharp, the tracks passing under the eye and the far ones
                // blurring. Up on the distance, the sharp slab moves off
                // into the far tracks; up on the aperture, it thins.
                depth: Some(Depth {
                    subject: Subject::Ahead(0.1),
                    aperture: 0.022,
                }),
                // The cube's traces folded into a repeat half its side, so
                // the field is eight times as dense as the heads alone lay
                // it; the eye sees just short of where a copy would show.
                repeat: CIRCUIT_REPEAT,
                sight: 0.48 * CIRCUIT_REPEAT,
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
            // Fine strings: high contrast and little bloom, so a fibre stays
            // a line and doesn't melt into a glow; the knee sinks the loose
            // scatter so only threads show, and the highs make them glint
            // along their length.
            Mode::Fibres => Style {
                roots: Roots::None,
                // The focus on the middle of the strings, those nearer and
                // further softening, as a macro lens sees thread.
                depth: Some(Depth {
                    subject: Subject::Ahead(0.6),
                    aperture: 0.04,
                }),
                particles: 1.1,
                knee: 1.2,
                shoulder: 1.2,
                white: 0.6,
                bloom: 0.45,
                veil: 0.5,
                vignette: 0.3,
                shimmer: 0.3,
                print: Print {
                    ink: 2.2,
                    bleed: 0.25,
                    ..Print::SHARED
                },
                ..shared
            },
            // No glow at all: the ground may be pale, and bloom on a pale
            // ground is a fog. A lighter vignette, so it stays a ground.
            Mode::Ink => Style {
                lit: true,
                roots: Roots::None,
                particles: 0.8,
                bloom: 0.0,
                vignette: 0.15,
                // The plumes have the volume nearly to its faces.
                fade: (0.42, 0.49),
                ..shared
            },
            // Fire: the gas's own glow is the fireball, so it burns hotter
            // than any other scene's and blooms, and the jets' roots burn
            // white as they leave the blast's heart.
            Mode::Blasts => Style {
                roots: Roots::Jets,
                // Smoke is soot: it scatters little and shows dark against
                // the fire behind it.
                albedo: 0.25,
                emission: 1.8,
                bloom: 1.0,
                white: 1.3,
                // The fire is the gas's own glow; the particles only draw the
                // fireball's torn skin and the jets' tongues over it. Heavier,
                // they read as tissue.
                particles: 0.45,
                veil: 0.3,
                print: Print {
                    bleed: 0.5,
                    ..Print::SHARED
                },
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
            // A render target too, for the particles' density.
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

/// The jets the draw shows until it's told others: the jets mode's, at
/// rest, in the own spectrum.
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

/// The compute pipelines and the particles' render pipeline. They don't
/// depend on the output's size, so a resize keeps them.
struct Pipelines {
    light: wgpu::ComputePipeline,
    /// The light volume's pass for lit smoke: shadows towards the key light
    /// in place of the jets' coloured light.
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
    /// With depth of field: the particles, sparks and motes into the four
    /// layers at once, each layer's resolve and blur, near, mid and far,
    /// and the veil's first step over every layer.
    particles_layered: wgpu::RenderPipeline,
    sparks_layered: wgpu::RenderPipeline,
    motes_layered: wgpu::RenderPipeline,
    resolve: wgpu::ComputePipeline,
    shrink: [wgpu::ComputePipeline; 2],
    blur: [wgpu::ComputePipeline; 3],
    veil_sum: wgpu::ComputePipeline,
}

/// The images depth of field draws through, at the output's size, and the
/// groups that name them. Made the first time a scene draws with it, and
/// kept from then on at whatever size the draw takes.
struct Layers {
    /// The near, mid and far layers' density at the output's size; the
    /// sharp layer is the plain draw's density image.
    density: [Image; 3],
    /// Each layer's light at the near layer's working size; the middle and
    /// far layers' taken down to their own; and each blurred at its own.
    fine: [Image; 3],
    coarse: [Image; 2],
    blurred: [Image; 3],
    /// Each layer's working size: how many pixels a side to a texel.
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
        // The near layer blurs from its light as resolved; the others from
        // theirs taken down.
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

/// How many pixels a side each depth-of-field layer is worked at per texel
/// in a picture `height` pixels tall: the largest power of two that keeps
/// the layer's radius at least [`DOF_TEXELS`] texels, and never the whole
/// size, since a disc a few pixels wide shows no shape to lose.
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

/// A bind group for group 0 of `pipeline`, with each resource at the
/// binding it names: the depth of field's passes share one source, each
/// pass binding only its own.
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

/// Everything the draw keeps at the output's size: the images each pass
/// writes and the bind groups that name them. None of it carries anything
/// from one frame to the next, the density starting from clear and every
/// other image written whole, so a resize swaps all of it for a new set and
/// the next frame draws as if it had always been that size.
struct Targets {
    output: Output,
    hdr: Image,
    down: Vec<Image>,
    up: Vec<Image>,
    /// The particles' density at the output's size, its half and quarter,
    /// and the quarter blurred across and then down, which is the veil.
    density: Image,
    density_half: Image,
    density_quarter: Image,
    veil_across: Image,
    veil: Image,

    /// The bloom chain and post pass bind only images made here, so their
    /// groups are made with them.
    prefilter_group: wgpu::BindGroup,
    down_groups: Vec<wgpu::BindGroup>,
    up_groups: Vec<wgpu::BindGroup>,
    post_group: wgpu::BindGroup,
    veil_groups: [wgpu::BindGroup; 4],
    /// The post pass writing into an image lent from outside, rox's GPU
    /// texture, in place of `output`.
    lent_group: Option<wgpu::BindGroup>,
    /// Depth of field's images, once a scene has drawn with it.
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
        // up[i] is down[i] with everything smaller added, so the smallest
        // level has none.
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
        // The density goes down by the bloom's own unweighted downsample,
        // then is blurred across and down at a quarter of the size.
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

        // The post pass reads the HDR image and the bloom's top level and
        // writes the output, or the lent image when there is one. It writes
        // only the output's size, so a lent image larger than that has its
        // top-left corner drawn and the rest left alone.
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
    params: wgpu::Buffer,
    filtered: wgpu::Sampler,
    pipes: Pipelines,
    _light_texture: wgpu::Texture,
    light: wgpu::TextureView,
    targets: Targets,
    /// The image lent from outside, kept so a resize can bind it again.
    lent: Option<wgpu::TextureView>,

    /// GPU timestamps at the first pass's start and the last pass's end,
    /// when the device has them.
    timer: Option<Timer>,

    /// What `set_emitters` last gave.
    emitters: Vec<Emitter>,
    radius: f32,
    fade: f32,
    style: Style,
    focus: Option<Focus>,
    look: Look,
    /// Whether the draw is held, and the uniform it holds once it has one.
    holding: bool,
    held: Option<Params>,
    frame: u32,
    clock: f32,
    flash: f32,
    level: f32,
    /// The kicks travelling down the trails, as the sim gives them, where
    /// its ring of particles stands, and how many steps it runs.
    waves: [[f32; 4]; 2],
    ring: u32,
    lifetime: u32,
    /// Whether any spark may be in flight to draw.
    sparks: bool,
    /// Whether the scene has motes to draw.
    motes: bool,
    /// The pointer's hand, for the glow round a hovering pointer.
    touch: crate::hand::Touch,
    /// How the scene's matter keeps its birth heat and its bands' hits, as
    /// [`crate::sim::Sim::glow`] gives them, and whether the sim holds its
    /// particles through a pause, when their age no longer says when they
    /// were laid.
    burn: Option<(crate::glow::Glow, Vec<[f32; 4]>)>,
    resting: bool,
    /// A blast's flash, the strength of the blasts set off this step.
    blast: f32,

    /// The Depth of Field setting's strength, 0 for off; the focus's
    /// distance along the line of sight, eased after what it's on; and the
    /// aperture as it eases in and out.
    depth: f32,
    focus_depth: f32,
    aperture: f32,
    /// A one-pixel image the march binds in place of depth of field's when
    /// it's off.
    blank: Image,
    /// The scene drawn, and the change into it while it eases.
    mode: Mode,
    change: Option<Change>,
    /// The look's multiples: the panel's, or the backdrop's calmer one.
    calm: Calm,
}

/// A change of scene while the draw eases through it: seconds since, and
/// how long the dip to dark, the gas's return and the old particles' fade
/// each take, 0 for none.
#[derive(Clone, Copy, Debug)]
struct Change {
    since: f32,
    dip: f32,
    haze: f32,
    old: f32,
    /// How near the eye the last scene let gas show, which the new
    /// scene's eases to as the gas comes back.
    near: (f32, f32),
}

impl Change {
    /// How far through a part taking `seconds` the change is, eased, 1 for
    /// a part it doesn't have.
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
        // The grid's cell size goes in as a constant, so the shaders follow N.
        let common = format!(
            "const CELL: f32 = {CELL:?};\n{}",
            include_str!("shaders/draw_common.wgsl")
        );
        let shader = |pass: &str| format!("{common}\n{pass}");
        let light_source = shader(include_str!("shaders/draw_light.wgsl"));
        let march_source = shader(include_str!("shaders/draw_march.wgsl"));
        let bloom_source = shader(include_str!("shaders/draw_bloom.wgsl"));
        let post_source = shader(include_str!("shaders/draw_post.wgsl"));
        let dof_source = shader(include_str!("shaders/draw_dof.wgsl"));
        // The veil needs nothing in common, not even the uniform.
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
            depth: 0.0,
            focus_depth: 0.0,
            aperture: 0.0,
            blank: Image::new(gpu, "draw blank", 1, 1),
            mode: Mode::Jets,
            change: None,
            calm: Calm::PANEL,
        }
    }

    /// Draws the backdrop's calmer look, or the panel's, from the next
    /// frame on.
    pub fn set_calm(&mut self, on: bool) {
        self.calm = if on { Calm::BACKDROP } else { Calm::PANEL };
    }

    /// The size the draw writes, width then height.
    pub fn size(&self) -> (u32, u32) {
        (self.targets.output.width, self.targets.output.height)
    }

    /// Draws at `width` by `height` from the next frame on. The images at
    /// the old size go and a set at the new one takes their place; the
    /// pipelines, the light volume and everything the draw has eased stay,
    /// so the frame after a resize carries on from the one before it. The
    /// same size again changes nothing.
    pub fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if self.size() == (width, height) {
            return;
        }

        // The old images go before the new ones are made, so the new ones
        // can take their memory instead of adding to it. A one-pixel set
        // stands in meanwhile. The renderer waits for every frame, so the
        // poll finds the old set unused and frees it there and then.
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

        // A held draw keeps its uniform, which names the old size.
        if let Some(held) = &mut self.held {
            held.size = [width, height];
        }
    }

    /// The jets the vents and their light are drawn from. Holds until the
    /// next call; past [`MAX_EMITTERS`] they're dropped.
    pub fn set_emitters(&mut self, emitters: &[Emitter]) {
        self.emitters.clear();
        self.emitters
            .extend(emitters.iter().take(MAX_EMITTERS).copied());
    }

    /// Draws the mode's scene: its sphere, if it has one, and the shape
    /// everything fades out on.
    pub fn set_mode(&mut self, mode: Mode) {
        // Before the first frame there's nothing to change from.
        if mode != self.mode && self.frame > 0 {
            let (from, to) = (self.mode.view(), mode.view());
            let inside = from == View::Inside || to == View::Inside;
            let close = matches!(to, View::Inside | View::Around);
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

    /// The orb or the head the scene centres on, for the modes that have
    /// one. Holds until the next call.
    pub fn set_focus(&mut self, focus: Option<Focus>) {
        self.focus = focus;
    }

    /// Everything the draw takes from the sim's last step: its jets, what
    /// it centres on, the kicks travelling down its trails and whether it
    /// has sparks in flight.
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
    }

    /// The kicks travelling down the trails as [`crate::sim::Sim::waves`]
    /// gives them, where the sim's ring of particles stands this step, and
    /// how many steps a particle lives, so the draw can tell each particle's
    /// age and light the ones a wave is passing.
    pub fn set_waves(&mut self, waves: [[f32; 4]; 2], ring: u32, lifetime: u32) {
        self.waves = waves;
        self.ring = ring;
        self.lifetime = lifetime.max(1);
    }

    /// Whether any spark may be in flight, so the draw adds them or skips
    /// their pass.
    pub fn set_sparks(&mut self, flying: bool) {
        self.sparks = flying;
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
    /// storage view at least the output's size: the draw fills its
    /// top-left corner at the output's size, whatever that is after a
    /// resize.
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

    /// How strongly the scenes that have depth of field blur what's off
    /// their focus, from the Depth of Field setting: 0 for off, 1 as each
    /// scene is tuned. The blur eases to it over half a second.
    pub fn set_depth(&mut self, strength: f32) {
        self.depth = if strength.is_finite() {
            strength.max(0.0)
        } else {
            0.0
        };
    }

    /// Whether this frame draws with depth of field: the scene has it, the
    /// setting is on or still easing out, and the images are made.
    fn layered(&self) -> bool {
        self.aperture > 0.0 && self.targets.layers.is_some()
    }

    /// Makes depth of field's images, the first time a frame needs them.
    /// The rest of the set is made again with them, as a resize does.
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

    /// Draws the frame and submits it with its copy into the readback
    /// buffer, which it returns. The buffer is ready once the GPU is done.
    pub fn draw(&mut self, fields: &Fields, drive: &Drive, camera: &Camera) -> &wgpu::Buffer {
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.record(&mut encoder, fields, drive, camera);
        self.targets.output.copy(&mut encoder);
        self.gpu.queue.submit([encoder.finish()]);

        &self.targets.output.buffer
    }

    /// The final rgba8 image, sRGB-encoded, which a window can show in
    /// place of reading it back.
    pub fn image(&self) -> &wgpu::TextureView {
        &self.targets.output.view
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
        if params.dof[3] > 0.0 {
            self.make_layers();
        }
        let params = self.with_scales(params);
        self.gpu
            .queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));

        // The smoke's front volume swaps every step, so these two groups
        // are made each frame.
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
        // Without depth of field the march reads blank images in its place.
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
                    ],
                })
        });

        let post = match &self.targets.lent_group {
            Some(group) if lent => group,
            _ => &self.targets.post_group,
        };
        // The particles go first: the veil and the march read their density.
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

    /// The light volume's pass for the mode's style.
    fn light(&self) -> &wgpu::ComputePipeline {
        if self.style.lit {
            &self.pipes.shadow
        } else {
            &self.pipes.light
        }
    }

    /// The particles as lines, two vertices each, added into the density
    /// image from clear. The draw's first pass, so its start is the draw's.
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
        // With depth of field each particle goes into the sharp image and
        // the three blurred layers at once, by its share of each.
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

    /// The last frame's draw on the GPU in milliseconds, from the first
    /// pass's start to the last pass's end. Waits for the GPU. `None` when
    /// the device has no timestamp queries.
    pub fn timing(&self) -> Option<f64> {
        self.timings().map(|(draw, _)| draw)
    }

    /// The last frame's whole draw and its particle pass alone, in
    /// milliseconds. Waits for the GPU.
    pub fn timings(&self) -> Option<(f64, f64)> {
        let timer = self.timer.as_ref()?;
        let bytes = crate::sim::map(&self.gpu, &timer.read)?;
        let ticks: Vec<u64> = bytemuck::pod_collect_to_vec(&bytes);
        let period = f64::from(self.gpu.queue.get_timestamp_period());
        let ms = |a: u64, b: u64| b.saturating_sub(a) as f64 * period / 1e6;
        Some((ms(ticks[0], ticks[1]), ms(ticks[0], ticks[2])))
    }

    /// The compute passes in order: the veil, light, march, the bloom chain
    /// down and up, post.
    fn steps<'a>(
        &'a self,
        light_group: &'a wgpu::BindGroup,
        march_group: &'a wgpu::BindGroup,
        post_group: &'a wgpu::BindGroup,
        layered: bool,
    ) -> Vec<Step<'a>> {
        let light = LIGHT_N.div_ceil(4);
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

        // With depth of field the veil starts from every layer's density,
        // and each blurred layer is resolved and spread before the march
        // adds it.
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

        // Smallest first: each level up adds the one below it.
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

    /// Moves the draw's own state on by a frame and turns the drive into
    /// the passes' uniform.
    fn advance(&mut self, drive: &Drive, camera: &Camera) -> Params {
        self.frame = self.frame.wrapping_add(1);
        self.clock += FRAME;

        // A pulse flashes at once and fades over a few frames. The level
        // rises fast and falls slower.
        // In Blasts only a blast flashes, and harder, its bloom a short flare
        // at the instant it goes off; the scene's kicks set nothing off on
        // their own.
        let pulse = if self.mode == Mode::Blasts {
            (self.blast * BLAST_FLASH).clamp(0.0, BLAST_FLASH)
        } else {
            drive.pulse.clamp(0.0, 1.0)
        };
        self.flash = (self.flash * FLASH_DECAY).max(pulse);
        let level = drive.level.clamp(0.0, 1.0);
        let follow = if level > self.level { 0.5 } else { 0.08 };
        self.level += (level - self.level) * follow;
        let calm = self.calm;
        let flash = self.flash * calm.flash;
        let high = drive.high.clamp(0.0, 1.0);

        // The phase turns the sphere's threads, and the clock keeps them
        // moving slowly when nothing plays.
        let spin = drive.phase * 0.6 + self.clock * 0.12;

        let mut emitters = [[0.0; 4]; MAX_EMITTERS];
        let mut colours = [[0.0; 4]; MAX_EMITTERS];
        for (i, emitter) in self.emitters.iter().enumerate() {
            emitters[i] = emitter.origin.extend(emitter.energy.min(2.0)).to_array();
            colours[i] = emitter.colour.extend(0.0).to_array();
        }

        // The streaks fill in the same at any size: a line's pixels grow
        // with the height and the lines per pixel fall with its square.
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

        // The key light turns with the camera, so the plumes are always lit
        // from the same side of the picture.
        let forward = (camera.target - camera.eye).normalize_or(Vec3::NEG_Z);
        let right = forward.cross(camera.up).normalize_or(Vec3::X);
        let up = right.cross(forward);
        let key = (right * INK_LIGHT[0] + up * INK_LIGHT[1] - forward * INK_LIGHT[2]).normalize();

        let extinction = if style.lit {
            INK_EXTINCTION
        } else {
            EXTINCTION
        };

        // Depth of field: the aperture eases in and out with the setting
        // and the scene, and the focus eases after what the scene is about,
        // carrying on from the last scene's across a change.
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
            let goal = self.subject_depth(depth.subject, camera, forward);
            if self.focus_depth <= 0.0 {
                self.focus_depth = goal;
            }
            self.focus_depth += (goal - self.focus_depth) * ease(FOCUS_EASE);
        }
        let breath = 1.0 + DOF_BREATHE * (self.level - 0.5);

        // A change of scene easing through: the dip, the gas, and the old
        // particles' fade, as [seconds since, seconds to fade over].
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
            sphere: [0.06 + 0.08 * high, 0.08 + 0.2 * flash, 0.02, STEP],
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
            // The ink is lit smoke on its own ground and never prints.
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
                SPARK_WEIGHT * style.particles,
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
                0.0,
            ],
            hand: [
                self.touch.screen[0],
                self.touch.screen[1],
                self.touch.hover,
                HOVER_REACH,
            ],
            space: [style.repeat, style.sight, near.0, near.1],
            // A held particle's age goes round with the ring, so a line's
            // burning tip would flash along every old trace in a pause.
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
                Some((glow, _)) => [glow.chroma, glow.ramp, 0.0, 0.0],
                None => [0.0; 4],
            },
            hits: match &self.burn {
                Some((_, hits)) => {
                    std::array::from_fn(|i| hits.get(i).copied().unwrap_or([0.0; 4]))
                }
                None => [[0.0; 4]; MAX_EMITTERS * crate::glow::HITS],
            },
            hues: self.look.hues(),
        }
    }

    /// `params` with each depth-of-field layer's working size, or with the
    /// depth of field off where its images aren't made.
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

    /// How far along the line of sight the scene's subject lies, in sides.
    fn subject_depth(&self, subject: Subject, camera: &Camera, forward: Vec3) -> f32 {
        let point = match subject {
            Subject::Body => self.focus.map_or(camera.target, |focus| focus.centre),
            // Weighted by the square of each jet's energy, so the loud ones
            // pull the focus and a hush leaves it where the quiet ones are.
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

/// The particles' pipeline: lines from a storage buffer, no vertex buffers,
/// added into the HDR image.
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

/// The particles' pipeline for depth of field: the same lines, added into
/// the sharp image and the three blurred layers at once.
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

/// The draw's timestamps: its start, which is the particle pass's, its
/// end, and the particle pass's end.
const QUERIES: u32 = 3;

/// The draw's timestamps and the buffers they're read back through.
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

    /// A shell of smoke round the sphere, hot and orange on one side.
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
        // One draw switched through every mode, each with its own look and
        // what it centres on, as a mode changed while Ember runs would be.
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let fields = Fields::new(&gpu);
        known_field(&gpu, &fields);
        let (width, height) = (320, 180);
        let mut render = Render::new(&gpu, width, height);
        let mut camera = Camera::new(width as f32 / height as f32);

        for mode in Mode::ALL {
            render.set_mode(mode);
            // How a change eases the gas and the light in is its own test.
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
            // The circuit draws its field from its particles alone, and seen
            // from inside it a known field of gas round the middle is mostly
            // past how far its eye sees.
            if mode != Mode::Circuit {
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
        // The same draws with the setting off and on, switched through every
        // scene: a scene without depth of field writes the same pixels, and
        // one with it still draws lit and opaque, resized partway.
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

        // A second on the light is back; four on the gas too, and the
        // change is over.
        let mut last = first;
        for _ in 0..60 {
            last = render.advance(&drive, &camera);
        }
        assert!((last.post[0] - EXPOSURE).abs() < 1e-4);
        for _ in 0..200 {
            last = render.advance(&drive, &camera);
        }
        assert!(render.change.is_none() && last.change[1] == 0.0);

        // A change between two outside views leaves the light alone.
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

        // A width whose rows pad in the readback, then back to the first.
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
