//! The scene's colours, taken from the playing track's cover and from rox's
//! theme. Everything here is on the CPU and runs once per change.
//!
//! The built-in look is orange fire on near-black. Every colour of a themed
//! look is a colour of the built-in one with its hue turned to one from the
//! cover, keeping its lightness and how much of the available colour at
//! that lightness it uses. So the fire still runs from a deep shade at its
//! base to near-white at its hottest, whatever the cover, and a bright or
//! pale cover can't lift the base of the flame: the lightness profile isn't
//! the cover's to change.
//!
//! The cover gives four hues. The ramp's base takes the main one, its middle
//! the most saturated, its top the lightest, and the sphere's threads the
//! same family leaning lighter. The lamp takes the lightest, and the smoke's
//! cool tint the cover's second colour, or the main one's complement when
//! there isn't a second. A cover with little colour in it, grey or near
//! black, gives a weak theme that leans back to the built-in look instead
//! of drawing grey fire.
//!
//! Colours are linear sRGB throughout, as the shaders want them.

use glam::Vec3;

/// The fire ramp's stops in the built-in look, coolest first, after black.
/// `draw_common.wgsl` reads them in this order.
const FIRE: [Vec3; 5] = [
    Vec3::new(0.5, 0.03, 0.006),
    Vec3::new(1.0, 0.16, 0.015),
    Vec3::new(1.0, 0.4, 0.04),
    Vec3::new(1.0, 0.66, 0.16),
    Vec3::new(1.0, 0.88, 0.6),
];
/// The sphere's own ramp for its threads and rim, warmer and whiter than
/// the flames', so the sphere reads as gold beside orange fire.
const GLOW: [Vec3; 5] = [
    Vec3::new(0.42, 0.025, 0.008),
    Vec3::new(1.0, 0.2, 0.03),
    Vec3::new(1.0, 0.52, 0.12),
    Vec3::new(1.0, 0.82, 0.5),
    Vec3::new(1.0, 0.95, 0.86),
];
const LAMP: Vec3 = Vec3::new(1.0, 0.5, 0.2);
const LAMP_FLASH: Vec3 = Vec3::new(1.0, 0.56, 0.28);
/// The faint light from above, which tints smoke away from the fire.
const SKY: Vec3 = Vec3::new(0.3, 0.42, 0.75);
/// What the low band pulls the fire towards, and the high band its top.
const CRIMSON: Vec3 = Vec3::new(1.0, 0.78, 0.7);
const COOL: Vec3 = Vec3::new(0.92, 1.0, 1.18);
/// The background behind everything, at the top and at the bottom.
const BACK: [Vec3; 2] = [
    Vec3::new(0.0015, 0.0012, 0.0024),
    Vec3::new(0.0045, 0.003, 0.006),
];

/// Everything the draw colours with. The built-in look is [`Look::DEFAULT`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub fire: [Vec3; 5],
    pub glow: [Vec3; 5],
    pub lamp: Vec3,
    pub lamp_flash: Vec3,
    pub sky: Vec3,
    pub crimson: Vec3,
    pub cool: Vec3,
    pub back: [Vec3; 2],
}

impl Look {
    pub const DEFAULT: Look = Look {
        fire: FIRE,
        glow: GLOW,
        lamp: LAMP,
        lamp_flash: LAMP_FLASH,
        sky: SKY,
        crimson: CRIMSON,
        cool: COOL,
        back: BACK,
    };

    /// The look for these hues and this theme. No hues is the built-in
    /// look's colours; no palette its background.
    pub fn new(hues: Option<&Hues>, palette: Option<&Palette>) -> Look {
        let mut look = match hues {
            Some(hues) => Look::DEFAULT.mix(&Look::from_hues(hues), hues.strength),
            None => Look::DEFAULT,
        };

        if let Some(palette) = palette.filter(|p| !p.dark) {
            look.back = light_backdrop(palette);
        } else if let Some(hues) = hues {
            // The background takes the main hue too, at its own faint
            // lightness, so a blue fire doesn't sit in a purple dark.
            let turned = BACK.map(|c| turn(c, hues.main.h, 1.0));
            look.back = [0, 1].map(|i| BACK[i].lerp(turned[i], hues.strength));
        }
        look
    }

    fn from_hues(hues: &Hues) -> Look {
        let main = hues.main.h;
        let vivid = hues.vivid.h;
        let light = hues.light.h;

        // Base to top: the main hue, the most saturated one, then lighter.
        // Fire climbs towards yellow as it heats, red to orange to yellow,
        // and a ramp that only whitens at one hue reads as pink or pastel
        // rather than flame. So each stop above the base turns as far
        // towards yellow as the built-in ramp turns from its own base, and
        // part of the way to the cover's lightest colour.
        let climb = |ramp: &[Vec3; 5], i: usize, from: f32| {
            let turned = (Lch::of(ramp[i]).h - Lch::of(ramp[0]).h).abs();
            let warmer = toward(from, YELLOW, turned);

            // A lightest colour far round the wheel isn't mixed in: the way
            // between pink and blue runs through green, which is neither.
            // The smoke gets that colour instead.
            if hue_distance(warmer, light) < NEAR_HUE {
                mix_hue(warmer, light, 0.5 * i as f32 / 4.0)
            } else {
                warmer
            }
        };
        let fire_hues = [
            main,
            vivid,
            climb(&FIRE, 2, vivid),
            climb(&FIRE, 3, vivid),
            climb(&FIRE, 4, vivid),
        ];
        let glow_hues = [
            mix_hue(main, vivid, 0.5),
            climb(&GLOW, 1, vivid),
            climb(&GLOW, 2, vivid),
            climb(&GLOW, 3, vivid),
            climb(&GLOW, 4, vivid),
        ];

        // A hue whose most saturated colour is darker than orange's, blue
        // above all, would wash out at orange's lightness, so the ramp's
        // base sinks with it. The top stays near white either way.
        let depth = [1.0, 0.7, 0.4, 0.15, 0.0];
        let ramp = |stops: [Vec3; 5], hues: [f32; 5]| {
            std::array::from_fn(|i| turn(stops[i], hues[i], depth[i]))
        };

        let sky = match hues.second {
            Some(second) => second.h,
            None => main + std::f32::consts::PI,
        };

        Look {
            fire: ramp(FIRE, fire_hues),
            glow: ramp(GLOW, glow_hues),
            lamp: turn(LAMP, light, 0.3),
            lamp_flash: turn(LAMP_FLASH, light, 0.3),
            sky: mute(turn(SKY, sky, 0.0), 0.8),
            crimson: turn(CRIMSON, main, 0.0),
            cool: turn(COOL, sky, 0.0),
            back: BACK,
        }
    }

    /// `self` at `t` 0 and `other` at 1. Each colour moves in Oklab with
    /// its colourfulness carried across, so going from orange to blue
    /// doesn't pass through grey.
    pub fn mix(&self, other: &Look, t: f32) -> Look {
        let t = t.clamp(0.0, 1.0);
        let m = |a: Vec3, b: Vec3| mix_colour(a, b, t);

        Look {
            fire: std::array::from_fn(|i| m(self.fire[i], other.fire[i])),
            glow: std::array::from_fn(|i| m(self.glow[i], other.glow[i])),
            lamp: m(self.lamp, other.lamp),
            lamp_flash: m(self.lamp_flash, other.lamp_flash),
            sky: m(self.sky, other.sky),
            crimson: m(self.crimson, other.crimson),
            cool: m(self.cool, other.cool),
            back: [
                m(self.back[0], other.back[0]),
                m(self.back[1], other.back[1]),
            ],
        }
    }
}

// ── rox's theme ──

/// The theme's colours from a `palette` line, linear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub background: Vec3,
    pub text: Vec3,
    pub accent: Vec3,
    pub highlight: Vec3,
    pub dark: bool,
    pub art_primary: Option<Vec3>,
    pub art_secondary: Option<Vec3>,
}

/// `#rrggbb` as linear sRGB.
pub fn hex(text: &str) -> Option<Vec3> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }

    let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some(Vec3::new(
        to_linear(channel(0)?),
        to_linear(channel(2)?),
        to_linear(channel(4)?),
    ))
}

pub fn to_linear(byte: u8) -> f32 {
    let c = f32::from(byte) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// The scene's background under a light theme. Flame needs the dark: drawn
/// over a light ground its glow is lost, so the box stays dark. It's lifted
/// from near-black to a charcoal in the hue of the theme's text, so it sits
/// in a light window as a deliberate panel rather than a hole. On a dark
/// theme the built-in near-black already does that.
fn light_backdrop(palette: &Palette) -> [Vec3; 2] {
    let ink = Lch::of(palette.text);
    let out = lch_to_rgb(LIGHT_BACKDROP, ink.c.min(0.02), ink.h);

    // The post pass's exposure, vignette and film curve darken the
    // background on the way out, so this is the colour that comes out as
    // the charcoal near the image's edges.
    let into = Vec3::from_array(out.to_array().map(|c| inverse_film(c, 0.9 * 0.95)));
    [into * 0.8, into]
}

/// The lightness the light theme's backdrop comes out at, in Oklab: about
/// sRGB #262626.
const LIGHT_BACKDROP: f32 = 0.25;

/// The value the post pass turns into `out`, linear, given the exposure and
/// vignette it's scaled by first. The film curve is Narkowicz's ACES fit,
/// the same as `draw_post.wgsl`.
fn inverse_film(out: f32, scale: f32) -> f32 {
    let aces = |x: f32| ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0);
    let target = out.clamp(0.0, 0.99);

    let (mut low, mut high) = (0.0f32, 16.0f32);
    for _ in 0..40 {
        let mid = 0.5 * (low + high);
        if aces(mid) < target {
            low = mid;
        } else {
            high = mid;
        }
    }
    0.5 * (low + high) / scale
}

// ── The cover's hues ──

/// A colour as lightness, chroma and hue in radians, in Oklch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
}

impl Lch {
    fn of(rgb: Vec3) -> Lch {
        let lab = oklab(rgb);
        Lch {
            l: lab.x,
            c: lab.y.hypot(lab.z),
            h: lab.z.atan2(lab.y),
        }
    }
}

/// What a cover gives the look: its main colour, its most saturated and
/// lightest, a second one at a clearly different hue if it has one, and how
/// far the look should go towards them, 0 for a grey cover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hues {
    pub main: Lch,
    pub vivid: Lch,
    pub light: Lch,
    pub second: Option<Lch>,
    pub strength: f32,
}

/// The chroma at which a cover starts to count as coloured, and where it
/// counts in full. Under the first the look stays built in.
const CHROMA: (f32, f32) = (0.035, 0.09);

/// A hue that counts as a different colour from another, in radians.
const OTHER_HUE: f32 = 0.7;

/// The furthest a hue is from another and still mixes with it, in radians.
const NEAR_HUE: f32 = 1.2;

/// The clusters the cover is reduced to.
const CLUSTERS: usize = 5;

/// The cover's hues from its 256 by 256 RGBA pixels, or `None` when nearly
/// all of it is transparent or black.
///
/// The pixels are reduced to a few dominant colours by a weighted k-means
/// in Oklab, with each pixel weighted up by its chroma, so a red logo on a
/// grey sleeve still counts for more than its share of the area, and down
/// when it's near black, where noise is all the colour there is.
pub fn cover_hues(rgba: &[u8]) -> Option<Hues> {
    let samples = samples(rgba);
    let total: f32 = samples.iter().map(|s| s.1).sum();
    if samples.len() < 64 || total < 16.0 {
        return None;
    }

    let clusters = kmeans(&samples, CLUSTERS);
    let lch: Vec<(Lch, f32)> = clusters
        .iter()
        .map(|&(lab, weight)| (lab_to_lch(lab), weight / total))
        .collect();

    // A cluster under a twentieth of the weight is a detail, not a colour
    // of the cover, so it can't lead.
    let leading: Vec<&(Lch, f32)> = lch.iter().filter(|(_, share)| *share >= 0.05).collect();
    let main = leading
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(c, _)| *c)?;
    let vivid = leading
        .iter()
        .max_by(|a, b| (a.0.c * a.1.sqrt()).total_cmp(&(b.0.c * b.1.sqrt())))
        .map(|(c, _)| *c)?;

    // The lightest that still has a hue to give. A white one has none, and
    // the ramp's top is near white anyway, so it takes the vivid hue.
    let light = leading
        .iter()
        .filter(|(c, _)| c.c >= CHROMA.0)
        .max_by(|a, b| a.0.l.total_cmp(&b.0.l))
        .map_or(vivid, |(c, _)| *c);

    let second = leading
        .iter()
        .filter(|(c, _)| c.c >= CHROMA.0 && hue_distance(c.h, main.h) > OTHER_HUE)
        .max_by(|a, b| (a.1 * a.0.c).total_cmp(&(b.1 * b.0.c)))
        .map(|(c, _)| *c);

    Some(Hues {
        main: if main.c >= CHROMA.0 { main } else { vivid },
        vivid,
        light,
        second,
        strength: smoothstep(CHROMA, vivid.c),
    })
}

/// Hues from two named colours, the way rox's palette gives a cover's:
/// `primary` and, when there is one, `secondary`.
pub fn colour_hues(primary: Vec3, secondary: Option<Vec3>) -> Hues {
    let main = Lch::of(primary);
    let second = secondary
        .map(Lch::of)
        .filter(|c| c.c >= CHROMA.0 && hue_distance(c.h, main.h) > OTHER_HUE);
    let light = secondary
        .map(Lch::of)
        .filter(|c| c.c >= CHROMA.0 && c.l > main.l)
        .unwrap_or(main);

    Hues {
        main,
        vivid: main,
        light,
        second,
        strength: smoothstep(CHROMA, main.c),
    }
}

/// Each opaque pixel of every other row and column as Oklab with its weight.
fn samples(rgba: &[u8]) -> Vec<(Vec3, f32)> {
    let side = (rgba.len() / 4).isqrt();
    let mut samples = Vec::with_capacity(side * side / 4);

    for y in (0..side).step_by(2) {
        for x in (0..side).step_by(2) {
            let at = (y * side + x) * 4;
            let [r, g, b, a] = [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]];
            if a < 128 {
                continue;
            }

            let lab = oklab(Vec3::new(to_linear(r), to_linear(g), to_linear(b)));
            let chroma = lab.y.hypot(lab.z);
            let lit = smoothstep((0.12, 0.3), lab.x);
            let weight = lit * (0.15 + 6.0 * chroma) * f32::from(a) / 255.0;
            if weight > 0.0 {
                samples.push((lab, weight));
            }
        }
    }
    samples
}

/// Weighted k-means, seeded from the weighted mean and then each farthest
/// point in turn, so a run is the same every time. Returns each centre and
/// the weight it gathered, heaviest first.
fn kmeans(samples: &[(Vec3, f32)], k: usize) -> Vec<(Vec3, f32)> {
    let total: f32 = samples.iter().map(|s| s.1).sum();
    let mean = samples.iter().map(|(lab, w)| *lab * *w).sum::<Vec3>() / total;

    let mut centres = vec![mean];
    while centres.len() < k {
        let farthest = samples
            .iter()
            .map(|(lab, w)| {
                let near = centres
                    .iter()
                    .map(|c| lab.distance_squared(*c))
                    .fold(f32::MAX, f32::min);
                (near * w.sqrt(), *lab)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        match farthest {
            Some((distance, lab)) if distance > 1e-6 => centres.push(lab),
            _ => break,
        }
    }

    let mut weights = vec![0.0; centres.len()];
    for _ in 0..10 {
        let mut sums = vec![Vec3::ZERO; centres.len()];
        weights.fill(0.0);

        for (lab, w) in samples {
            let nearest = (0..centres.len())
                .min_by(|&a, &b| {
                    lab.distance_squared(centres[a])
                        .total_cmp(&lab.distance_squared(centres[b]))
                })
                .unwrap_or(0);
            sums[nearest] += *lab * *w;
            weights[nearest] += w;
        }

        for ((centre, sum), weight) in centres.iter_mut().zip(&sums).zip(&weights) {
            if *weight > 0.0 {
                *centre = *sum / *weight;
            }
        }
    }

    let mut clusters: Vec<(Vec3, f32)> = centres.into_iter().zip(weights).collect();
    clusters.sort_by(|a, b| b.1.total_cmp(&a.1));
    clusters
}

// ── Turning colours ──

/// `rgb` with its hue turned to `hue`, keeping its lightness and the share
/// of the most chroma its lightness allows at its own hue. `depth` sinks
/// the lightness by up to the ratio of the two hues' most saturated
/// lightnesses, for a hue like blue whose full colour is darker.
fn turn(rgb: Vec3, hue: f32, depth: f32) -> Vec3 {
    let from = Lch::of(rgb);
    let share = (from.c / max_chroma(from.l, from.h).max(1e-5)).min(1.0);

    let cusp = |h: f32| cusp_lightness(h);
    let sink = 1.0 + (cusp(hue) / cusp(from.h) - 1.0).min(0.0) * depth;
    let l = from.l * sink;

    lch_to_rgb(l, share * max_chroma(l, hue), hue)
}

/// `rgb` with a share of its chroma.
fn mute(rgb: Vec3, share: f32) -> Vec3 {
    let lab = oklab(rgb);
    from_oklab(Vec3::new(lab.x, lab.y * share, lab.z * share)).max(Vec3::ZERO)
}

fn mix_colour(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    let (la, lb) = (oklab(a), oklab(b));
    let mut lab = la.lerp(lb, t);

    // The straight line between two hues cuts through grey, so the mix
    // keeps the chroma the ends have between them.
    let chroma = la.y.hypot(la.z) + (lb.y.hypot(lb.z) - la.y.hypot(la.z)) * t;
    let now = lab.y.hypot(lab.z);
    if now > 1e-4 {
        lab.y *= chroma / now;
        lab.z *= chroma / now;
    }
    fit(lab)
}

/// Oklch's hue of sRGB yellow, where the most saturated colour is lightest.
const YELLOW: f32 = 1.9158;

/// `from` turned towards `to` the short way round, by at most `by`.
fn toward(from: f32, to: f32, by: f32) -> f32 {
    let delta = mix_hue(from, to, 1.0) - from;
    from + delta.clamp(-by, by)
}

/// The hue `t` of the way from `a` to `b`, the short way round.
fn mix_hue(a: f32, b: f32, t: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let delta = (b - a + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI;
    a + delta * t
}

fn hue_distance(a: f32, b: f32) -> f32 {
    (mix_hue(a, b, 1.0) - a).abs()
}

/// The most chroma a colour of lightness `l` and hue `h` can have inside
/// sRGB's range.
fn max_chroma(l: f32, h: f32) -> f32 {
    let (mut low, mut high) = (0.0f32, 0.5f32);
    for _ in 0..24 {
        let mid = 0.5 * (low + high);
        if in_gamut(lch_lab(l, mid, h)) {
            low = mid;
        } else {
            high = mid;
        }
    }
    low
}

/// The lightness at which hue `h` reaches its most chroma.
fn cusp_lightness(h: f32) -> f32 {
    (1..64)
        .map(|i| i as f32 / 64.0)
        .max_by(|&a, &b| max_chroma(a, h).total_cmp(&max_chroma(b, h)))
        .unwrap_or(0.6)
}

fn lch_lab(l: f32, c: f32, h: f32) -> Vec3 {
    Vec3::new(l, c * h.cos(), c * h.sin())
}

fn lab_to_lch(lab: Vec3) -> Lch {
    Lch {
        l: lab.x,
        c: lab.y.hypot(lab.z),
        h: lab.z.atan2(lab.y),
    }
}

fn lch_to_rgb(l: f32, c: f32, h: f32) -> Vec3 {
    fit(lch_lab(l, c, h))
}

fn in_gamut(lab: Vec3) -> bool {
    let rgb = from_oklab(lab);
    rgb.min_element() >= -1e-4 && rgb.max_element() <= 1.0 + 1e-4
}

/// An Oklab colour brought into sRGB's range by cutting its chroma.
fn fit(lab: Vec3) -> Vec3 {
    if in_gamut(lab) {
        return from_oklab(lab).clamp(Vec3::ZERO, Vec3::ONE);
    }

    let (mut low, mut high) = (0.0f32, 1.0f32);
    for _ in 0..20 {
        let mid = 0.5 * (low + high);
        if in_gamut(Vec3::new(lab.x, lab.y * mid, lab.z * mid)) {
            low = mid;
        } else {
            high = mid;
        }
    }
    from_oklab(Vec3::new(lab.x, lab.y * low, lab.z * low)).clamp(Vec3::ZERO, Vec3::ONE)
}

/// Björn Ottosson's Oklab, from linear sRGB.
pub fn oklab(rgb: Vec3) -> Vec3 {
    let l = 0.412_221_46 * rgb.x + 0.536_332_55 * rgb.y + 0.051_445_995 * rgb.z;
    let m = 0.211_903_5 * rgb.x + 0.680_699_5 * rgb.y + 0.107_396_96 * rgb.z;
    let s = 0.088_302_46 * rgb.x + 0.281_718_85 * rgb.y + 0.629_978_7 * rgb.z;
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());

    Vec3::new(
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

/// Oklab back to linear sRGB, unclamped.
pub fn from_oklab(lab: Vec3) -> Vec3 {
    let l = lab.x + 0.396_337_78 * lab.y + 0.215_803_76 * lab.z;
    let m = lab.x - 0.105_561_346 * lab.y - 0.063_854_17 * lab.z;
    let s = lab.x - 0.089_484_18 * lab.y - 1.291_485_5 * lab.z;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);

    Vec3::new(
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    )
}

fn smoothstep((from, to): (f32, f32), x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ── Easing between looks ──

/// How long a change of look takes, in seconds.
pub const EASE: f32 = 1.0;

/// The look the scene shows, easing towards the newest one it was given.
#[derive(Clone, Debug)]
pub struct Theme {
    from: Look,
    to: Look,
    /// Seconds into the ease, [`EASE`] once it's done.
    at: f32,
    palette: Option<Palette>,
    cover: Option<Hues>,
}

impl Default for Theme {
    fn default() -> Theme {
        Theme {
            from: Look::DEFAULT,
            to: Look::DEFAULT,
            at: EASE,
            palette: None,
            cover: None,
        }
    }
}

impl Theme {
    /// rox's theme changed.
    pub fn palette(&mut self, palette: Option<Palette>) {
        self.palette = palette;
        self.retarget();
    }

    /// The playing track's cover changed: its hues, or `None` for no cover.
    pub fn cover(&mut self, hues: Option<Hues>) {
        self.cover = hues;
        self.retarget();
    }

    /// What the hues come from: the cover, then the theme's cover colours
    /// when song theming has them, then its accent.
    fn hues(&self) -> Option<Hues> {
        if self.cover.is_some() {
            return self.cover;
        }

        let palette = self.palette.as_ref()?;
        Some(match palette.art_primary {
            Some(primary) => colour_hues(primary, palette.art_secondary),
            None => colour_hues(palette.accent, Some(palette.highlight)),
        })
    }

    fn retarget(&mut self) {
        let target = Look::new(self.hues().as_ref(), self.palette.as_ref());
        if target == self.to {
            return;
        }

        // A change mid-ease starts from wherever the scene is now.
        self.from = self.now();
        self.to = target;
        self.at = 0.0;
    }

    /// The look now, with the ease's curve applied.
    pub fn now(&self) -> Look {
        if self.at >= EASE {
            return self.to;
        }

        let t = (self.at / EASE).clamp(0.0, 1.0);
        self.from.mix(&self.to, t * t * (3.0 - 2.0 * t))
    }

    /// Moves the ease on by `dt` seconds and returns the look.
    pub fn step(&mut self, dt: f32) -> Look {
        self.at = (self.at + dt).min(EASE);
        self.now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(rgba: [u8; 4]) -> Vec<u8> {
        rgba.repeat(256 * 256)
    }

    fn luminance(c: Vec3) -> f32 {
        c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
    }

    #[test]
    fn oklab_goes_there_and_back() {
        for rgb in [
            Vec3::new(1.0, 0.16, 0.015),
            Vec3::new(0.05, 0.2, 0.9),
            Vec3::splat(0.5),
        ] {
            let back = from_oklab(oklab(rgb));
            assert!(
                (back - rgb).abs().max_element() < 1e-4,
                "{rgb} came back {back}"
            );
        }
    }

    #[test]
    fn turning_a_colour_to_its_own_hue_keeps_it() {
        for stop in FIRE {
            let same = turn(stop, Lch::of(stop).h, 1.0);
            assert!(
                (same - stop).abs().max_element() < 0.01,
                "{stop} became {same}"
            );
        }
    }

    #[test]
    fn a_blue_cover_makes_blue_fire_that_still_runs_dark_to_light() {
        let hues = cover_hues(&solid([30, 70, 220, 255])).unwrap();
        assert!(hues.strength > 0.99, "{hues:?}");

        let look = Look::new(Some(&hues), None);
        let first = look.fire[1];
        assert!(first.z > first.x && first.z > first.y, "{first}");

        // Every stop is brighter than the one before, and the base is
        // darker than the built-in base: blue's full colour is darker.
        for pair in look.fire.windows(2) {
            assert!(luminance(pair[1]) > luminance(pair[0]), "{:?}", look.fire);
        }
        assert!(luminance(look.fire[0]) <= luminance(FIRE[0]) + 1e-3);
        assert!(luminance(look.fire[4]) > 0.6, "the top isn't near white");
    }

    #[test]
    fn a_grey_cover_keeps_the_built_in_look() {
        for grey in [
            [128, 128, 128, 255],
            [12, 12, 14, 255],
            [240, 240, 238, 255],
        ] {
            let look = Look::new(cover_hues(&solid(grey)).as_ref(), None);
            for (a, b) in look.fire.iter().zip(FIRE) {
                assert!(
                    (*a - b).abs().max_element() < 0.02,
                    "{grey:?}: {a} against {b}"
                );
            }
        }
    }

    #[test]
    fn a_transparent_cover_gives_nothing() {
        assert_eq!(cover_hues(&solid([200, 30, 30, 0])), None);
    }

    #[test]
    fn a_very_bright_cover_keeps_a_dark_base() {
        let look = Look::new(cover_hues(&solid([255, 235, 120, 255])).as_ref(), None);
        assert!(
            luminance(look.fire[0]) <= luminance(FIRE[0]) * 1.2,
            "{}",
            look.fire[0]
        );
    }

    #[test]
    fn a_two_colour_cover_gives_the_second_to_the_smoke() {
        // Mostly deep red with a teal band.
        let mut pixels = Vec::with_capacity(256 * 256 * 4);
        for y in 0..256 {
            for _ in 0..256 {
                pixels.extend_from_slice(if y < 180 {
                    &[180, 20, 30, 255]
                } else {
                    &[20, 160, 150, 255]
                });
            }
        }

        let hues = cover_hues(&pixels).unwrap();
        let second = hues.second.expect("no second colour");
        assert!(hue_distance(second.h, hues.main.h) > 1.5, "{hues:?}");

        let sky = Look::new(Some(&hues), None).sky;
        assert!(sky.y > sky.x && sky.z > sky.x, "the smoke's tint {sky}");
    }

    #[test]
    fn a_light_theme_keeps_a_dark_box_and_a_dark_one_the_built_in_dark() {
        let mut palette = Palette {
            background: hex("#f4f4f4").unwrap(),
            text: hex("#202020").unwrap(),
            accent: hex("#ffb300").unwrap(),
            highlight: hex("#facc15").unwrap(),
            dark: false,
            art_primary: None,
            art_secondary: None,
        };
        let back = Look::new(None, Some(&palette)).back[1].x;

        let aces = |x: f32| (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
        let out = oklab(Vec3::splat(aces(back * 0.9 * 0.95))).x;
        assert!((out - LIGHT_BACKDROP).abs() < 0.01, "{out}");

        palette.dark = true;
        assert_eq!(Look::new(None, Some(&palette)).back, BACK);
    }

    #[test]
    fn a_change_of_look_eases_over_a_second() {
        let mut theme = Theme::default();
        theme.cover(cover_hues(&solid([30, 70, 220, 255])));
        let blue = Look::new(theme.cover.as_ref(), None);

        let start = theme.step(1.0 / 60.0);
        assert!((start.fire[2] - FIRE[2]).abs().max_element() < 0.02);

        let half = theme.step(0.5);
        assert!(half != blue && half != Look::DEFAULT);

        let done = theme.step(0.6);
        assert_eq!(done, blue);
    }
}
