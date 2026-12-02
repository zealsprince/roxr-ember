use glam::Vec3;

use crate::mode::Mode;

pub const STOPS: usize = 12;

const SPECTRUM: [Vec3; STOPS] = [
    Vec3::new(1.0, 0.128, 0.095),
    Vec3::new(0.873, 0.19, 0.0),
    Vec3::new(0.624, 0.284, 0.0),
    Vec3::new(0.428, 0.359, 0.0),
    Vec3::new(0.196, 0.449, 0.0),
    Vec3::new(0.0, 0.508, 0.14),
    Vec3::new(0.0, 0.478, 0.352),
    Vec3::new(0.0, 0.452, 0.531),
    Vec3::new(0.0, 0.419, 0.768),
    Vec3::new(0.084, 0.352, 1.0),
    Vec3::new(0.263, 0.28, 1.0),
    Vec3::new(0.5, 0.187, 1.0),
];

const RIBBON_HUES: [f32; STOPS] = [
    70.0, 55.0, 40.0, 25.0, 5.0, 345.0, 325.0, 305.0, 285.0, 265.0, 245.0, 225.0,
];

const RING_HUES: [f32; STOPS] = [
    48.0, 40.0, 18.0, 10.0, 88.0, 80.0, 318.0, 310.0, 158.0, 150.0, 258.0, 250.0,
];

const HEAD_HUES: [f32; STOPS] = [
    50.0, 62.0, 80.0, 95.0, 115.0, 135.0, 150.0, 165.0, 175.0, 185.0, 195.0, 210.0,
];

const INK_HUES: [f32; STOPS] = [
    30.0, 20.0, 10.0, 355.0, 330.0, 290.0, 265.0, 250.0, 230.0, 210.0, 190.0, 175.0,
];

const CIRCUIT_HUES: [f32; STOPS] = [
    30.0, 45.0, 65.0, 85.0, 110.0, 135.0, 150.0, 165.0, 185.0, 200.0, 225.0, 250.0,
];

const FISSION_HUES: [f32; STOPS] = [
    20.0, 8.0, 355.0, 340.0, 322.0, 302.0, 282.0, 258.0, 232.0, 208.0, 190.0, 175.0,
];

const FISSION_CHROMA: f32 = 0.75;

const INK_GROUND: Vec3 = Vec3::new(0.006, 0.007, 0.011);

const BACK: [Vec3; 2] = [
    Vec3::new(0.0012, 0.0011, 0.0018),
    Vec3::new(0.003, 0.0026, 0.0042),
];

const JET_LIGHTNESS: f32 = 0.7;

const JET_CHROMA: f32 = 0.11;

const CHROMA_BOOST: f32 = 1.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colours {
    #[default]
    Cover,
    Palette,
    Own,
}

impl Colours {
    pub fn name(self) -> &'static str {
        match self {
            Colours::Cover => "cover",
            Colours::Palette => "palette",
            Colours::Own => "own",
        }
    }

    pub fn from_name(name: &str) -> Option<Colours> {
        [Colours::Cover, Colours::Palette, Colours::Own]
            .into_iter()
            .find(|c| c.name() == name)
    }

    pub fn from_env_value(name: &str) -> Colours {
        Colours::from_name(name.trim()).unwrap_or_else(|| {
            log::info!("EMBER_COLOURS={name} isn't cover, palette or own, using the cover");
            Colours::Cover
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColourRange {
    #[default]
    Faithful,
    Wide,
}

impl ColourRange {
    pub fn name(self) -> &'static str {
        match self {
            ColourRange::Faithful => "faithful",
            ColourRange::Wide => "wide",
        }
    }

    pub fn from_name(name: &str) -> Option<ColourRange> {
        [ColourRange::Faithful, ColourRange::Wide]
            .into_iter()
            .find(|r| r.name() == name)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ground {
    #[default]
    Theme,
    Dark,
}

impl Ground {
    pub fn name(self) -> &'static str {
        match self {
            Ground::Theme => "theme",
            Ground::Dark => "dark",
        }
    }

    pub fn from_name(name: &str) -> Option<Ground> {
        [Ground::Theme, Ground::Dark]
            .into_iter()
            .find(|g| g.name() == name)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrailColour {
    #[default]
    Note,
    Band,
}

impl TrailColour {
    pub fn name(self) -> &'static str {
        match self {
            TrailColour::Note => "note",
            TrailColour::Band => "band",
        }
    }

    pub fn from_name(name: &str) -> Option<TrailColour> {
        [TrailColour::Note, TrailColour::Band]
            .into_iter()
            .find(|t| t.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub jets: [Vec3; STOPS],
    pub glow: [f32; STOPS],
    pub turn: f32,
    pub straight: bool,
    pub back: [Vec3; 2],
    pub ground: Vec3,
    pub paper: f32,
    pub flush: f32,
}

impl Look {
    pub const DEFAULT: Look = Look {
        jets: SPECTRUM,
        glow: [1.0; STOPS],
        turn: NOTE_TURN,
        straight: false,
        back: BACK,
        ground: Vec3::ONE,
        paper: 0.0,
        flush: 0.0,
    };

    pub fn new(hues: Option<&Hues>, palette: Option<&Palette>) -> Look {
        Look::for_mode(Mode::Jets, hues, palette)
    }

    pub fn for_mode(mode: Mode, hues: Option<&Hues>, palette: Option<&Palette>) -> Look {
        Look::on(mode, hues, palette, Ground::Theme)
    }

    pub fn on(mode: Mode, hues: Option<&Hues>, palette: Option<&Palette>, ground: Ground) -> Look {
        Look::ranged(mode, hues, palette, ground, ColourRange::Wide)
    }

    pub fn ranged(
        mode: Mode,
        hues: Option<&Hues>,
        palette: Option<&Palette>,
        ground: Ground,
        range: ColourRange,
    ) -> Look {
        let own = Look::own(mode);
        let mut look = match (hues, range) {
            (Some(hues), ColourRange::Faithful) => Look {
                back: own.back,
                ..Look::faithful(hues)
            },
            (Some(hues), ColourRange::Wide) => own.mix(&Look::from_hues(hues), hues.strength),
            (None, _) => own,
        };

        match (mode, palette, ground) {
            (Mode::Ink, Some(palette), Ground::Theme) => {
                look.back = ink_ground(palette.around());
                look.flush = 1.0;
            }
            (Mode::Ink, _, _) => {}
            (_, Some(palette), Ground::Theme) if palette.prints() => {
                look.ground = palette.around();
                look.paper = 1.0;
            }
            (_, Some(palette), Ground::Theme) => {
                look.back = dark_ground(palette.around());
                look.flush = 1.0;
            }
            (_, Some(palette), Ground::Dark) if !palette.dark => {
                look.back = light_backdrop(palette)
            }
            _ => {}
        }
        look
    }

    pub fn own(mode: Mode) -> Look {
        let hues = match mode {
            Mode::Jets | Mode::Row | Mode::Vortex => return Look::DEFAULT,
            Mode::Ribbons => RIBBON_HUES,
            Mode::Rings => RING_HUES,
            Mode::Head => HEAD_HUES,
            Mode::Ink => INK_HUES,
            Mode::Circuit => CIRCUIT_HUES,
            Mode::Fission | Mode::Tendrils | Mode::Storm => FISSION_HUES,
            Mode::Reef => CIRCUIT_HUES,
            Mode::Swarm => RIBBON_HUES,
            Mode::Mandala => RING_HUES,
        };
        let chroma = if matches!(mode, Mode::Fission | Mode::Tendrils | Mode::Storm) {
            FISSION_CHROMA
        } else {
            1.0
        };
        let jets = hues.map(|degrees| {
            let h = degrees.to_radians();
            lch_to_rgb(JET_LIGHTNESS, chroma * max_chroma(JET_LIGHTNESS, h), h)
        });
        let back = match mode {
            Mode::Ink => [INK_GROUND * 0.8, INK_GROUND],
            _ => BACK,
        };

        Look {
            jets,
            back,
            ..Look::DEFAULT
        }
    }

    pub fn hues(&self) -> [[f32; 4]; STOPS] {
        if !self.straight {
            return [[0.0; 4]; STOPS];
        }
        self.jets.map(|rgb| {
            let lab = oklab(rgb);
            let ab = glam::Vec2::new(lab.y, lab.z);
            let chroma = ab.length();
            let way = ab / chroma.max(1e-6);
            [way.x, way.y, 1.0, if chroma > CHROMA.0 { 1.0 } else { 0.0 }]
        })
    }

    pub fn glow(&self, at: f32) -> f32 {
        let at = if at.is_finite() { at } else { 0.0 };
        let x = (at.clamp(0.0, 1.0) * STOPS as f32 - 0.5).clamp(0.0, (STOPS - 1) as f32);
        let below = x.floor() as usize;
        let above = (below + 1).min(STOPS - 1);
        let t = x - below as f32;
        self.glow[below] * (1.0 - t) + self.glow[above] * t
    }

    pub fn jet(&self, at: f32) -> Vec3 {
        let at = if at.is_finite() {
            at.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.jets[((at * STOPS as f32) as usize).min(STOPS - 1)]
    }

    pub fn note(&self, at: f32, note: f32, walk: f32) -> Vec3 {
        if note == 0.0 || !note.is_finite() {
            return self.jet(at);
        }

        let note = note.clamp(-1.0, 1.0);
        let walked = Lch::of(self.smooth(at + note * walk));
        let h = walked.h + note * self.turn;
        fit(lch_lab(walked.l, walked.c, h))
    }

    fn smooth(&self, at: f32) -> Vec3 {
        let x = (at.clamp(0.0, 1.0) * STOPS as f32 - 0.5).clamp(0.0, (STOPS - 1) as f32);
        let below = x.floor() as usize;
        let above = (below + 1).min(STOPS - 1);
        let t = x - below as f32;
        if self.straight {
            let (a, b) = (Lch::of(self.jets[below]), Lch::of(self.jets[above]));
            if a.c > CHROMA.0 && b.c > CHROMA.0 && hue_distance(a.h, b.h) > 2.0 * SAME_HUE {
                return if t < 0.5 {
                    self.jets[below]
                } else {
                    self.jets[above]
                };
            }
            return fit(oklab(self.jets[below]).lerp(oklab(self.jets[above]), t));
        }
        mix_colour(self.jets[below], self.jets[above], t)
    }

    fn from_hues(hues: &Hues) -> Look {
        let colours = &hues.colours[..hues.count.max(1)];
        let jets = std::array::from_fn(|i| {
            let c = colours[(i * colours.len() / STOPS).min(colours.len() - 1)];
            vivid(c)
        });

        Look {
            jets,
            ..Look::DEFAULT
        }
    }

    fn faithful(hues: &Hues) -> Look {
        let (colours, greys) = sorted_parts(hues.parts());
        if colours.is_empty() && greys.is_empty() {
            return Look::DEFAULT;
        }

        let runs = stops_for(&colours, &greys);
        let one_hue = colours.len() == 1;
        let (lightest, darkest) = greys.iter().fold((0.0f32, 1.0f32), |(hi, lo), p| {
            (hi.max(p.colour.l), lo.min(p.colour.l))
        });
        let grey_glow = (
            GREY_GLOW.0 + GREY_SPAN * darkest,
            GREY_GLOW.1 + GREY_SPAN * lightest,
        );
        let grey_stops: usize = runs[colours.len()..].iter().sum();

        let mut jets = [Vec3::ZERO; STOPS];
        let mut glow = [1.0; STOPS];
        let mut stop = 0;
        let mut grey_stop = 0;
        for (k, part) in colours.iter().chain(&greys).enumerate() {
            let run = runs[k];
            for j in 0..run {
                let t = if run > 1 {
                    2.0 * j as f32 / (run - 1) as f32 - 1.0
                } else {
                    0.0
                };
                let c = part.colour;

                if k < colours.len() {
                    let (spread, lift) = if one_hue {
                        ONE_HUE_SPREAD
                    } else {
                        MANY_HUE_SPREAD
                    };
                    let h = c.h + spread.0 * t;
                    let most = max_chroma(JET_LIGHTNESS, h);
                    let chroma = (c.c * FAITHFUL_CHROMA * (1.0 + spread.1 * t)).min(most);
                    jets[stop] = lch_to_rgb(JET_LIGHTNESS, chroma, h);
                    glow[stop] = lit_glow(c.l) * (1.0 + lift * t);
                } else {
                    let rank = if grey_stops > 1 {
                        grey_stop as f32 / (grey_stops - 1) as f32
                    } else {
                        0.5
                    };
                    let lightness = GREY_LIGHTNESS.0 + (GREY_LIGHTNESS.1 - GREY_LIGHTNESS.0) * rank;
                    jets[stop] = lch_to_rgb(lightness, c.c.min(GREY_TINT), c.h);
                    glow[stop] = grey_glow.0 + (grey_glow.1 - grey_glow.0) * rank;
                    grey_stop += 1;
                }
                stop += 1;
            }
        }

        Look {
            jets,
            glow,
            turn: FAITHFUL_TURN,
            straight: true,
            ..Look::DEFAULT
        }
    }

    pub fn mix(&self, other: &Look, t: f32) -> Look {
        let t = t.clamp(0.0, 1.0);
        let m = |a: Vec3, b: Vec3| mix_colour(a, b, t);

        Look {
            jets: std::array::from_fn(|i| m(self.jets[i], other.jets[i])),
            glow: std::array::from_fn(|i| self.glow[i] + (other.glow[i] - self.glow[i]) * t),
            turn: self.turn + (other.turn - self.turn) * t,
            straight: if t < 0.5 {
                self.straight
            } else {
                other.straight
            },
            ..self.mix_ground(other, t)
        }
    }

    fn mix_ground(&self, other: &Look, t: f32) -> Look {
        let t = t.clamp(0.0, 1.0);
        let m = |a: Vec3, b: Vec3| mix_colour(a, b, t);

        Look {
            jets: self.jets,
            glow: self.glow,
            turn: self.turn,
            straight: self.straight,
            back: [
                m(self.back[0], other.back[0]),
                m(self.back[1], other.back[1]),
            ],
            ground: m(self.ground, other.ground),
            paper: self.paper + (other.paper - self.paper) * t,
            flush: self.flush + (other.flush - self.flush) * t,
        }
    }
}

const FAITHFUL_CHROMA: f32 = 1.25;

const GLOW: (f32, f32) = (0.7, 1.15);

const GREY_GLOW: (f32, f32) = (0.55, 0.85);
const GREY_SPAN: f32 = 0.3;
const GREY_LIGHTNESS: (f32, f32) = (0.45, 0.8);
const GREY_TINT: f32 = 0.025;

const ONE_HUE_SPREAD: ((f32, f32), f32) = ((0.12, 0.25), 0.22);
const MANY_HUE_SPREAD: ((f32, f32), f32) = ((0.04, 0.1), 0.08);

const FAITHFUL_TURN: f32 = 0.08;

const SPECK: f32 = 0.02;

const BLACK_GROUND: (f32, f32) = (0.2, 0.15);
const ACCENT_CHROMA: f32 = 0.09;

fn lit_glow(l: f32) -> f32 {
    GLOW.0 + (GLOW.1 - GLOW.0) * smoothstep((0.15, 0.85), l)
}

fn sorted_parts(parts: &[Part]) -> (Vec<Part>, Vec<Part>) {
    let merge = |into: &mut Vec<Part>, part: Part, same: &dyn Fn(&Lch, &Lch) -> bool| {
        if let Some(near) = into.iter_mut().find(|p| same(&p.colour, &part.colour)) {
            let total = near.area + part.area;
            let lab = (lch_lab(near.colour.l, near.colour.c, near.colour.h) * near.area
                + lch_lab(part.colour.l, part.colour.c, part.colour.h) * part.area)
                / total.max(1e-6);
            *near = Part {
                colour: lab_to_lch(lab),
                area: total,
            };
        } else {
            into.push(part);
        }
    };

    let mut colours = Vec::new();
    let mut greys = Vec::new();
    for &part in parts {
        if part.colour.c >= CHROMA.0 {
            merge(&mut colours, part, &|a, b| {
                hue_distance(a.h, b.h) < SAME_HUE
            });
        } else {
            merge(&mut greys, part, &|a, b| (a.l - b.l).abs() < 0.12);
        }
    }
    colours.retain(|p| p.area >= SPECK || p.colour.c >= ACCENT_CHROMA);
    greys.retain(|p| p.area >= SPECK);

    if !colours.is_empty() {
        for grey in greys.iter_mut().filter(|p| p.colour.l < BLACK_GROUND.0) {
            grey.area *= BLACK_GROUND.1;
        }
    }

    colours.sort_by(|a, b| {
        a.colour
            .h
            .rem_euclid(TAU)
            .total_cmp(&b.colour.h.rem_euclid(TAU))
    });
    if colours.len() > 1 {
        let gap = (0..colours.len())
            .max_by(|&a, &b| {
                let after = |i: usize| {
                    (colours[(i + 1) % colours.len()].colour.h - colours[i].colour.h)
                        .rem_euclid(TAU)
                };
                after(a).total_cmp(&after(b))
            })
            .unwrap_or(0);
        let len = colours.len();
        colours.rotate_left((gap + 1) % len);
    }
    greys.sort_by(|a, b| a.colour.l.total_cmp(&b.colour.l));
    (colours, greys)
}

fn stops_for(colours: &[Part], greys: &[Part]) -> Vec<usize> {
    let parts: Vec<&Part> = colours.iter().chain(greys).collect();
    let total: f32 = parts.iter().map(|p| p.area).sum::<f32>().max(1e-6);
    let wanted: Vec<f32> = parts
        .iter()
        .map(|p| p.area / total * STOPS as f32)
        .collect();

    let mut runs: Vec<usize> = wanted.iter().map(|w| (w.floor() as usize).max(1)).collect();

    while runs.iter().sum::<usize>() > STOPS {
        let over = (0..runs.len())
            .filter(|&i| runs[i] > 1)
            .min_by(|&a, &b| (wanted[a] - runs[a] as f32).total_cmp(&(wanted[b] - runs[b] as f32)));
        match over {
            Some(i) => runs[i] -= 1,
            None => {
                let smallest = (0..runs.len())
                    .filter(|&i| runs[i] > 0)
                    .min_by(|&a, &b| wanted[a].total_cmp(&wanted[b]))
                    .unwrap_or(0);
                runs[smallest] = 0;
            }
        }
    }
    while runs.iter().sum::<usize>() < STOPS {
        let short = (0..runs.len())
            .max_by(|&a, &b| (wanted[a] - runs[a] as f32).total_cmp(&(wanted[b] - runs[b] as f32)))
            .unwrap_or(0);
        runs[short] += 1;
    }
    runs
}

const NOTE_TURN: f32 = 0.6;

fn vivid(c: Lch) -> Vec3 {
    let most = max_chroma(JET_LIGHTNESS, c.h);
    let chroma = (c.c * CHROMA_BOOST).max(JET_CHROMA).min(most);
    lch_to_rgb(JET_LIGHTNESS, chroma, c.h)
}

// ── rox's theme ──

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub background: Vec3,
    pub text: Vec3,
    pub accent: Vec3,
    pub highlight: Vec3,
    pub dark: bool,
    pub art_primary: Option<Vec3>,
    pub art_secondary: Option<Vec3>,
    pub stage: Option<Vec3>,
}

impl Palette {
    pub fn around(&self) -> Vec3 {
        self.stage.unwrap_or(self.background)
    }

    pub fn prints(&self) -> bool {
        !self.dark && Lch::of(self.around()).l >= PAPER_LIGHTNESS
    }
}

const PAPER_LIGHTNESS: f32 = 0.55;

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

fn light_backdrop(palette: &Palette) -> [Vec3; 2] {
    let ink = Lch::of(palette.text);
    let out = lch_to_rgb(LIGHT_BACKDROP, ink.c.min(0.02), ink.h);

    let into = Vec3::from_array(out.to_array().map(|c| inverse_film(c, EXPOSURE * 0.95)));
    [into * 0.8, into]
}

/// Flat and outside the vignette: with either, the panel's edges measured #0d0d0d in a #121212 window.
fn dark_ground(around: Vec3) -> [Vec3; 2] {
    let lch = Lch::of(around);
    let out = lch_to_rgb(lch.l.min(DARK_GROUND), lch.c.min(DARK_CHROMA), lch.h);
    let into = Vec3::from_array(out.to_array().map(|c| inverse_film(c, EXPOSURE)));
    [into, into]
}

const DARK_GROUND: f32 = 0.25;
const DARK_CHROMA: f32 = 0.06;

fn ink_ground(background: Vec3) -> [Vec3; 2] {
    let into = Vec3::from_array(
        background
            .to_array()
            .map(|c| inverse_film(c.clamp(0.0, 0.92), EXPOSURE)),
    );
    [into, into]
}

const LIGHT_BACKDROP: f32 = 0.25;

/// The post pass's exposure, which the light theme's backdrop has to undo.
pub const EXPOSURE: f32 = 0.9;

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

pub fn palette_hues(palette: &Palette) -> Option<Hues> {
    let weighed: Vec<(Lch, f32)> = [
        (palette.art_primary, 0.35),
        (palette.art_secondary, 0.25),
        (Some(palette.accent), 0.25),
        (Some(palette.highlight), 0.15),
    ]
    .into_iter()
    .filter_map(|(colour, weight)| Some((Lch::of(colour?), weight)))
    .collect();
    let total: f32 = weighed.iter().map(|w| w.1).sum();
    let parts: Vec<Part> = weighed
        .iter()
        .map(|&(colour, weight)| Part {
            colour,
            area: weight / total,
        })
        .collect();

    let colours = weighed.into_iter().map(|w| w.0).collect();
    Some(hues_of(colours).unwrap_or(GREY).with_parts(&parts))
}

const GREY: Hues = Hues {
    colours: [Part::NONE.colour; MAX_HUES],
    count: 0,
    strength: 0.0,
    parts: [Part::NONE; CLUSTERS],
    parted: 0,
    taken: false,
};

// ── The cover's hues ──

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lch {
    pub l: f32,
    pub c: f32,
    pub h: f32,
}

impl Lch {
    fn of(rgb: Vec3) -> Lch {
        lab_to_lch(oklab(rgb))
    }
}

pub const MAX_HUES: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hues {
    pub colours: [Lch; MAX_HUES],
    pub count: usize,
    pub strength: f32,
    pub parts: [Part; CLUSTERS],
    pub parted: usize,
    pub taken: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub colour: Lch,
    pub area: f32,
}

impl Part {
    const NONE: Part = Part {
        colour: Lch {
            l: 0.5,
            c: 0.0,
            h: 0.0,
        },
        area: 0.0,
    };
}

impl Hues {
    pub fn iter(&self) -> impl Iterator<Item = &Lch> {
        self.colours[..self.count].iter()
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts[..self.parted]
    }

    fn with_parts(mut self, parts: &[Part]) -> Hues {
        let n = parts.len().min(CLUSTERS);
        self.parts = [Part::NONE; CLUSTERS];
        self.parts[..n].copy_from_slice(&parts[..n]);
        self.parted = n;
        self
    }
}

const CHROMA: (f32, f32) = (0.035, 0.09);

const SAME_HUE: f32 = 0.35;

const ONE_COLOUR: f32 = 0.5;
const FAN: f32 = 0.3;

const CLUSTERS: usize = 8;

pub fn cover_hues(rgba: &[u8]) -> Option<Hues> {
    let parts = parts_of(rgba)?;
    Some(wide_hues(rgba).unwrap_or(GREY).with_parts(&parts))
}

fn wide_hues(rgba: &[u8]) -> Option<Hues> {
    let samples = samples(rgba);
    let total: f32 = samples.iter().map(|s| s.1).sum();
    if samples.len() < 64 || total < 16.0 {
        return None;
    }

    let clusters = kmeans(&samples, CLUSTERS);
    let colours: Vec<Lch> = clusters
        .iter()
        .filter(|(_, weight)| weight / total >= 0.033)
        .map(|&(lab, _)| lab_to_lch(lab))
        .collect();

    let vivid = colours.iter().map(|c| c.c).fold(0.0, f32::max);
    hues_of(colours).or(Some(Hues {
        strength: smoothstep(CHROMA, vivid),
        taken: true,
        ..GREY
    }))
}

fn parts_of(rgba: &[u8]) -> Option<Vec<Part>> {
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
            let weight = 0.4 + 0.6 * smoothstep((0.08, 0.3), lab.x);
            samples.push((lab, weight));
        }
    }
    if samples.len() < 64 {
        return None;
    }

    let total: f32 = samples.iter().map(|s| s.1).sum();
    let parts = kmeans(&samples, PARTS)
        .into_iter()
        .map(|(lab, weight)| Part {
            colour: lab_to_lch(lab),
            area: weight / total,
        })
        .collect();
    Some(parts)
}

const PARTS: usize = 8;

fn hues_of(colours: Vec<Lch>) -> Option<Hues> {
    let mut kept: Vec<Lch> = Vec::new();
    for c in colours.into_iter().filter(|c| c.c >= CHROMA.0) {
        if kept.len() < MAX_HUES && kept.iter().all(|k| hue_distance(k.h, c.h) > SAME_HUE) {
            kept.push(c);
        }
    }
    let first = *kept.first()?;
    let strength = smoothstep(CHROMA, kept.iter().map(|c| c.c).fold(0.0, f32::max));

    let span = kept
        .iter()
        .map(|c| hue_distance(c.h, first.h))
        .fold(0.0, f32::max);
    if span < ONE_COLOUR {
        kept = vec![
            Lch {
                h: first.h - FAN,
                ..first
            },
            first,
            Lch {
                h: first.h + FAN,
                ..first
            },
        ];
    }

    kept.sort_by(|a, b| a.h.rem_euclid(TAU).total_cmp(&b.h.rem_euclid(TAU)));
    let gap = (0..kept.len())
        .max_by(|&a, &b| {
            let after = |i: usize| (kept[(i + 1) % kept.len()].h - kept[i].h).rem_euclid(TAU);
            after(a).total_cmp(&after(b))
        })
        .unwrap_or(0);
    let len = kept.len();
    kept.rotate_left((gap + 1) % len);

    let mut colours = [first; MAX_HUES];
    colours[..kept.len()].copy_from_slice(&kept);
    Some(Hues {
        colours,
        count: kept.len(),
        strength,
        taken: true,
        ..GREY
    })
}

const TAU: f32 = std::f32::consts::TAU;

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

// ── Colour space ──

fn mix_colour(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    if t <= 0.0 || a == b {
        return a;
    }
    if t >= 1.0 {
        return b;
    }

    let (la, lb) = (oklab(a), oklab(b));
    let mut lab = la.lerp(lb, t);

    let chroma = la.y.hypot(la.z) + (lb.y.hypot(lb.z) - la.y.hypot(la.z)) * t;
    let now = lab.y.hypot(lab.z);
    if now > 1e-4 {
        lab.y *= chroma / now;
        lab.z *= chroma / now;
    }
    fit(lab)
}

fn hue_distance(a: f32, b: f32) -> f32 {
    let delta = (b - a + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
    delta.abs()
}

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

pub const EASE: f32 = 1.0;

pub const GROUND_EASE: f32 = 0.35;

#[derive(Clone, Debug)]
pub struct Theme {
    colours: Colours,
    range: ColourRange,
    ground: Ground,
    mode: Mode,
    from: Look,
    to: Look,
    at: f32,
    ground_from: Look,
    ground_at: f32,
    palette: Option<Palette>,
    cover: Option<Hues>,
}

impl Default for Theme {
    fn default() -> Theme {
        Theme::new(Colours::default())
    }
}

impl Theme {
    pub fn new(colours: Colours) -> Theme {
        Theme {
            colours,
            range: ColourRange::default(),
            ground: Ground::default(),
            mode: Mode::default(),
            from: Look::DEFAULT,
            to: Look::DEFAULT,
            at: EASE,
            ground_from: Look::DEFAULT,
            ground_at: GROUND_EASE,
            palette: None,
            cover: None,
        }
    }

    pub fn set_ground(&mut self, ground: Ground) {
        self.ground = ground;
        self.retarget();
    }

    pub fn set_range(&mut self, range: ColourRange) {
        self.range = range;
        self.retarget();
    }

    pub fn set_colours(&mut self, colours: Colours) {
        self.colours = colours;
        self.retarget();
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.retarget();
    }

    pub fn palette(&mut self, palette: Option<Palette>) {
        self.palette = palette;
        self.retarget();
    }

    pub fn cover(&mut self, hues: Option<Hues>) {
        self.cover = hues;
        self.retarget();
    }

    fn hues(&self) -> Option<Hues> {
        let palette = || self.palette.as_ref().and_then(palette_hues);
        match self.colours {
            Colours::Own => None,
            Colours::Palette => palette(),
            Colours::Cover => match self.range {
                ColourRange::Faithful => self.cover.or_else(palette),
                ColourRange::Wide => self.cover.filter(|h| h.taken).or_else(palette),
            },
        }
    }

    fn retarget(&mut self) {
        let hues = self.hues();
        let mut target = Look::ranged(self.mode, hues.as_ref(), None, self.ground, self.range);

        if let Some(palette) = &self.palette {
            let grounded = Look::on(self.mode, None, Some(palette), self.ground);
            target.back = grounded.back;
            target.ground = grounded.ground;
            target.paper = grounded.paper;
            target.flush = grounded.flush;
        }
        if target == self.to {
            return;
        }

        let now = self.now();
        if (target.jets, target.glow, target.turn, target.straight)
            != (self.to.jets, self.to.glow, self.to.turn, self.to.straight)
        {
            self.from = now;
            self.at = 0.0;
        }
        if (target.back, target.ground, target.paper, target.flush)
            != (self.to.back, self.to.ground, self.to.paper, self.to.flush)
        {
            self.ground_from = now;
            self.ground_at = 0.0;

            if now.paper <= 0.0 {
                self.ground_from.ground = target.ground;
            }
            if target.paper <= 0.0 {
                target.ground = now.ground;
            }
        }
        self.to = target;
    }

    pub fn now(&self) -> Look {
        let curve = |t: f32| {
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };

        let colours = if self.at >= EASE {
            self.to
        } else {
            self.from.mix(&self.to, curve(self.at / EASE))
        };
        let ground = if self.ground_at >= GROUND_EASE {
            self.to
        } else {
            self.ground_from
                .mix_ground(&self.to, curve(self.ground_at / GROUND_EASE))
        };

        Look {
            jets: colours.jets,
            glow: colours.glow,
            turn: colours.turn,
            straight: colours.straight,
            ..ground
        }
    }

    pub fn step(&mut self, dt: f32) -> Look {
        self.at = (self.at + dt).min(EASE);
        self.ground_at = (self.ground_at + dt).min(GROUND_EASE);
        self.now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(rgba: [u8; 4]) -> Vec<u8> {
        rgba.repeat(256 * 256)
    }

    fn hue(c: Vec3) -> f32 {
        Lch::of(c).h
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
    fn the_own_spectrum_runs_warm_to_violet() {
        let look = Look::DEFAULT;
        let low = look.jet(0.05);
        let high = look.jet(0.95);
        assert!(low.x > low.z, "the bass isn't warm: {low}");
        assert!(
            high.z > high.x && high.z > high.y,
            "the highs aren't blue: {high}"
        );

        for pair in look.jets.windows(2) {
            let turn = (hue(pair[1]) - hue(pair[0])).rem_euclid(TAU);
            assert!(turn > 0.1 && turn < 1.0, "{pair:?}");
        }
    }

    #[test]
    fn a_blue_cover_makes_blue_jets_still_told_apart() {
        let hues = cover_hues(&solid([30, 70, 220, 255])).unwrap();
        assert!(hues.strength > 0.99, "{hues:?}");

        let look = Look::new(Some(&hues), None);
        for jet in look.jets {
            assert!(jet.z > jet.x && jet.z > jet.y, "{jet}");
        }

        let spread = hue_distance(hue(look.jet(0.0)), hue(look.jet(1.0)));
        assert!(spread > 0.3, "{spread}");
    }

    #[test]
    fn a_grey_cover_keeps_the_own_spectrum() {
        for grey in [
            [128, 128, 128, 255],
            [12, 12, 14, 255],
            [240, 240, 238, 255],
        ] {
            let look = Look::new(cover_hues(&solid(grey)).as_ref(), None);
            for (a, b) in look.jets.iter().zip(SPECTRUM) {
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
    fn a_two_colour_cover_lays_both_along_the_spectrum() {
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
        assert_eq!(hues.count, 2, "{hues:?}");

        let look = Look::new(Some(&hues), None);
        let red = |c: Vec3| c.x > c.y && c.x > c.z;
        let reds: Vec<bool> = look.jets.iter().map(|&c| red(c)).collect();
        assert_eq!(reds.iter().filter(|&&r| r).count(), STOPS / 2, "{reds:?}");
        assert_eq!(
            reds.windows(2).filter(|w| w[0] != w[1]).count(),
            1,
            "{reds:?}"
        );
    }

    #[test]
    fn the_setting_picks_the_source() {
        let palette = Palette {
            background: hex("#121212").unwrap(),
            text: hex("#c0c0c0").unwrap(),
            accent: hex("#20c040").unwrap(),
            highlight: hex("#30d050").unwrap(),
            dark: true,
            art_primary: None,
            art_secondary: None,
            stage: None,
        };
        let blue = cover_hues(&solid([30, 70, 220, 255]));
        let green = |c: Vec3| c.y > c.x && c.y > c.z;
        let blue_jet = |c: Vec3| c.z > c.x && c.z > c.y;

        let mut themes = [Colours::Cover, Colours::Palette, Colours::Own].map(Theme::new);
        for theme in &mut themes {
            theme.palette(Some(palette));
            theme.cover(blue);
            theme.step(EASE);
        }

        assert!(themes[0].now().jets.iter().all(|&c| blue_jet(c)));
        assert!(themes[1].now().jets.iter().all(|&c| green(c)));
        assert_eq!(themes[2].now().jets, Look::DEFAULT.jets);

        themes[0].cover(None);
        themes[0].step(EASE);
        assert!(themes[0].now().jets.iter().all(|&c| green(c)));

        themes[2].set_colours(Colours::Cover);
        themes[2].step(EASE);
        assert!(themes[2].now().jets.iter().all(|&c| blue_jet(c)));
    }

    #[test]
    fn kept_dark_a_light_theme_keeps_a_dark_box_and_a_dark_one_the_built_in_dark() {
        let mut palette = Palette {
            background: hex("#f4f4f4").unwrap(),
            text: hex("#202020").unwrap(),
            accent: hex("#ffb300").unwrap(),
            highlight: hex("#facc15").unwrap(),
            dark: false,
            art_primary: None,
            art_secondary: None,
            stage: None,
        };
        let kept = Look::on(Mode::Jets, None, Some(&palette), Ground::Dark);
        assert_eq!(kept.paper, 0.0);

        let aces = |x: f32| (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
        let out = oklab(Vec3::splat(aces(kept.back[1].x * EXPOSURE * 0.95))).x;
        assert!((out - LIGHT_BACKDROP).abs() < 0.01, "{out}");

        palette.dark = true;
        let look = Look::on(Mode::Jets, None, Some(&palette), Ground::Dark);
        assert_eq!((look.back, look.paper), (BACK, 0.0));
    }

    #[test]
    fn a_dark_theme_lends_its_colour_to_the_ground_held_dark() {
        let out = |back: Vec3| {
            let aces = |x: f32| (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
            Lch::of(Vec3::from_array(
                back.to_array().map(|c| aces(c * EXPOSURE)),
            ))
        };

        let navy = hex("#141a33").unwrap();
        let mut palette = Palette {
            background: navy,
            text: hex("#c0c8e0").unwrap(),
            accent: hex("#4060c0").unwrap(),
            highlight: hex("#8090e0").unwrap(),
            dark: true,
            art_primary: None,
            art_secondary: None,
            stage: None,
        };
        let look = Look::on(Mode::Jets, None, Some(&palette), Ground::Theme);
        let (want, got) = (Lch::of(navy), out(look.back[1]));
        assert!((got.l - want.l).abs() < 0.01, "{got:?} against {want:?}");
        assert!(
            hue_distance(got.h, want.h) < 0.05,
            "{got:?} against {want:?}"
        );
        assert_eq!(look.paper, 0.0);

        palette.background = hex("#7a2040").unwrap();
        let look = Look::on(Mode::Jets, None, Some(&palette), Ground::Theme);
        let got = out(look.back[1]);
        assert!(
            got.l <= DARK_GROUND + 0.01 && got.c <= DARK_CHROMA + 0.01,
            "{got:?}"
        );
        assert!(
            hue_distance(got.h, Lch::of(palette.background).h) < 0.1,
            "{got:?}"
        );
    }

    #[test]
    fn a_light_theme_prints_every_glowing_scene_on_its_stage() {
        let mut palette = Palette {
            background: hex("#f6dfe3").unwrap(),
            text: hex("#301018").unwrap(),
            accent: hex("#d8344a").unwrap(),
            highlight: hex("#f08a9a").unwrap(),
            dark: false,
            art_primary: None,
            art_secondary: None,
            stage: Some(hex("#fae8ea").unwrap()),
        };

        for mode in Mode::ALL.into_iter().filter(|&m| m != Mode::Ink) {
            let look = Look::for_mode(mode, None, Some(&palette));
            assert_eq!(look.paper, 1.0, "{mode:?}");
            assert_eq!(look.ground, palette.stage.unwrap(), "{mode:?}");
            assert_eq!(look.back, Look::own(mode).back, "{mode:?}");
        }
        palette.stage = None;
        assert_eq!(Look::new(None, Some(&palette)).ground, palette.background);

        assert_eq!(Look::for_mode(Mode::Ink, None, Some(&palette)).paper, 0.0);
    }

    #[test]
    fn a_change_of_ground_eases_over_rox_s_fade_and_keeps_its_colours() {
        let light = Palette {
            background: hex("#f4ecdc").unwrap(),
            text: hex("#202020").unwrap(),
            accent: hex("#b5652b").unwrap(),
            highlight: hex("#d9a35c").unwrap(),
            dark: false,
            art_primary: None,
            art_secondary: None,
            stage: None,
        };
        let dark = Palette {
            background: hex("#121212").unwrap(),
            dark: true,
            ..light
        };

        let mut theme = Theme::new(Colours::Own);
        theme.palette(Some(dark));
        theme.step(EASE);
        assert_eq!(theme.now().paper, 0.0);

        theme.palette(Some(light));
        let start = theme.step(1.0 / 60.0);
        assert!(start.paper > 0.0 && start.paper < 0.1, "{}", start.paper);
        assert_eq!(start.ground, light.background);
        let half = theme.step(GROUND_EASE / 2.0 - 1.0 / 60.0);
        assert!((half.paper - 0.5).abs() < 0.05, "{}", half.paper);
        assert_eq!(theme.step(GROUND_EASE).paper, 1.0);
        assert_eq!(theme.now().jets, Look::DEFAULT.jets);

        theme.set_ground(Ground::Dark);
        assert_eq!(theme.step(GROUND_EASE).paper, 0.0);
    }

    #[test]
    fn a_note_walks_its_jets_colour_and_the_middle_is_the_jet() {
        let look = Look::DEFAULT;
        for at in [0.05, 0.5, 0.95] {
            assert_eq!(look.note(at, 0.0, 0.2), look.jet(at));

            let below = look.note(at, -1.0, 0.2);
            let above = look.note(at, 1.0, 0.2);
            assert!(hue_distance(hue(below), hue(above)) > 0.5, "{at}");
            for c in [below, above] {
                assert!(c.min_element() >= 0.0 && c.max_element() <= 1.0, "{c}");
            }
        }
    }

    #[test]
    fn each_new_mode_has_hues_of_its_own() {
        assert_eq!(Look::own(Mode::Jets), Look::DEFAULT);
        assert_eq!(Look::own(Mode::Row), Look::DEFAULT);

        let looks = [Mode::Ribbons, Mode::Rings, Mode::Head, Mode::Ink].map(Look::own);
        for (i, look) in looks.iter().enumerate() {
            assert_ne!(look.jets, SPECTRUM);
            for other in &looks[i + 1..] {
                assert_ne!(look.jets, other.jets);
            }

            for pair in look.jets.windows(2) {
                assert!(Lch::of(pair[0]).c > 0.1, "{pair:?}");
                assert!(hue_distance(hue(pair[0]), hue(pair[1])) > 0.1, "{pair:?}");
            }
        }

        for mode in [Mode::Ribbons, Mode::Rings] {
            let look = Look::own(mode);
            assert!(look.jet(0.05).x > look.jet(0.05).z, "{mode:?}");
            assert!(look.jet(0.95).z > look.jet(0.95).x, "{mode:?}");
        }
    }

    #[test]
    fn a_light_theme_on_a_dark_stage_glows_instead_of_printing() {
        let mut palette = Palette {
            background: hex("#fce7ec").unwrap(),
            text: hex("#202020").unwrap(),
            accent: hex("#c56382").unwrap(),
            highlight: hex("#e090a0").unwrap(),
            dark: false,
            art_primary: None,
            art_secondary: None,
            stage: Some(hex("#121212").unwrap()),
        };
        assert!(!palette.prints());
        let look = Look::for_mode(Mode::Jets, None, Some(&palette));
        assert_eq!((look.paper, look.flush), (0.0, 1.0));

        palette.stage = Some(hex("#ededed").unwrap());
        assert!(palette.prints());
        palette.stage = None;
        assert!(palette.prints());
        assert_eq!(Look::for_mode(Mode::Jets, None, Some(&palette)).paper, 1.0);
    }

    #[test]
    fn a_dark_themes_ground_comes_out_as_the_window_everywhere() {
        let aces = |x: f32| (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
        let palette = Palette {
            background: hex("#121212").unwrap(),
            text: hex("#c0c0c0").unwrap(),
            accent: hex("#ffb300").unwrap(),
            highlight: hex("#facc15").unwrap(),
            dark: true,
            art_primary: None,
            art_secondary: None,
            stage: Some(hex("#121212").unwrap()),
        };
        for mode in [Mode::Jets, Mode::Rings, Mode::Ink] {
            let look = Look::for_mode(mode, None, Some(&palette));
            assert_eq!(look.flush, 1.0, "{mode:?}");
            for back in look.back {
                let out = aces(back.x * EXPOSURE);
                assert!((out - palette.background.x).abs() < 1e-3, "{mode:?}: {out}");
            }
        }

        assert_eq!(Look::for_mode(Mode::Jets, None, None).flush, 0.0);
        assert_eq!(
            Look::on(Mode::Jets, None, Some(&palette), Ground::Dark).flush,
            0.0
        );
    }

    #[test]
    fn the_ink_lies_on_the_themes_own_ground() {
        let mut palette = Palette {
            background: hex("#ece8e0").unwrap(),
            text: hex("#202020").unwrap(),
            accent: hex("#2050c0").unwrap(),
            highlight: hex("#c03050").unwrap(),
            dark: false,
            art_primary: None,
            art_secondary: None,
            stage: None,
        };

        let aces = |x: f32| (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
        for colours in [Colours::Palette, Colours::Own] {
            let mut theme = Theme::new(colours);
            theme.set_mode(Mode::Ink);
            theme.palette(Some(palette));
            theme.step(EASE);
            let ground = theme.now().back[1];
            let out = aces(ground.x * EXPOSURE);
            assert!(
                (out - palette.background.x).abs() < 0.01,
                "{colours:?}: {out}"
            );
        }

        palette.background = hex("#121212").unwrap();
        palette.dark = true;
        let look = Look::for_mode(Mode::Ink, None, Some(&palette));
        assert!(look.back[1].max_element() < 0.02, "{look:?}");
        assert_eq!(Look::for_mode(Mode::Ink, None, None).back[1], INK_GROUND);

        palette.background = hex("#ece8e0").unwrap();
        palette.dark = false;
        let look = Look::on(Mode::Ink, None, Some(&palette), Ground::Dark);
        assert_eq!(look.back[1], INK_GROUND);
    }

    fn painted(paint: impl Fn(f32, f32) -> [u8; 3]) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(256 * 256 * 4);
        for y in 0..256 {
            for x in 0..256 {
                let [r, g, b] = paint((x as f32 + 0.5) / 256.0, (y as f32 + 0.5) / 256.0);
                pixels.extend_from_slice(&[r, g, b, 255]);
            }
        }
        pixels
    }

    fn faithful(pixels: &[u8]) -> Look {
        Look::ranged(
            Mode::Jets,
            cover_hues(pixels).as_ref(),
            None,
            Ground::Theme,
            ColourRange::Faithful,
        )
    }

    fn gas(look: &Look) -> Vec<Lch> {
        let mut all = Vec::new();
        for k in 0..=48 {
            let at = k as f32 / 48.0;
            for note in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                all.push(Lch::of(look.note(at, note, 2.0 / 9.0)));
            }
        }
        all
    }

    fn ivy(x: f32, y: f32) -> [u8; 3] {
        let ring = (x - 0.5).hypot(y - 0.5);
        if (0.3..0.312).contains(&ring) {
            [214, 168, 70]
        } else if ((x * 9.0).sin() * (y * 7.0).cos()).abs() > 0.7 {
            [24, 122, 112]
        } else {
            [44, 16, 66]
        }
    }

    #[test]
    fn a_purple_and_teal_cover_draws_no_red_and_its_gold_ring_stays_an_accent() {
        let pixels = painted(ivy);
        let look = faithful(&pixels);

        for c in gas(&look).into_iter().filter(|c| c.c > 0.03) {
            let degrees = c.h.to_degrees().rem_euclid(360.0);
            assert!(
                !(degrees > 330.0 || degrees < 40.0),
                "a red at {degrees:.0}: {c:?}"
            );
        }

        let hues = cover_hues(&pixels).unwrap();
        let gold = hues
            .parts()
            .iter()
            .filter(|p| hue_distance(p.colour.h, 1.45) < 0.3 && p.colour.c > 0.08)
            .map(|p| p.area)
            .sum::<f32>();
        let golden = look
            .jets
            .iter()
            .filter(|&&c| hue_distance(hue(c), 1.45) < 0.3)
            .count();
        assert!(gold < 0.08, "the ring covers {gold}");
        assert!(golden >= 1, "the accent shows");
        let share = golden as f32 / STOPS as f32;
        assert!(
            share <= (1.0 / STOPS as f32).max(1.5 * gold) + 1e-6,
            "{golden} stops for {gold}"
        );

        let purple = look
            .jets
            .iter()
            .filter(|&&c| hue_distance(hue(c), 305f32.to_radians()) < 0.4)
            .count();
        assert!(purple >= STOPS / 2, "{purple} purple stops");
    }

    #[test]
    fn a_black_and_white_cover_draws_in_its_greys_and_no_hue() {
        let bw = painted(|x, y| {
            let ring = (x - 0.5).hypot(y - 0.42);
            if (0.12..0.24).contains(&ring) || (y > 0.8 && y < 0.82 && x > 0.2 && x < 0.7) {
                [8, 8, 8]
            } else {
                [246, 246, 246]
            }
        });
        for pixels in [bw, solid([0, 0, 0, 255]), solid([255, 255, 255, 255])] {
            let look = faithful(&pixels);
            for c in gas(&look) {
                assert!(c.c < 0.03, "{c:?}");
            }

            for pair in look.glow.windows(2) {
                assert!(pair[1] >= pair[0], "{:?}", look.glow);
            }
            assert!(
                look.glow[STOPS - 1] - look.glow[0] > 0.25,
                "{:?}",
                look.glow
            );
        }
    }

    #[test]
    fn one_hue_varies_by_lightness_and_chroma_and_stays_its_hue() {
        let pixels = painted(|x, _| {
            let k = (x * 6.0).floor();
            [
                (18.0 + 30.0 * k) as u8,
                (40.0 + 30.0 * k) as u8,
                (90.0 + 25.0 * k) as u8,
            ]
        });
        let look = faithful(&pixels);
        let middle = hue(look.jet(0.5));
        for c in gas(&look) {
            assert!(hue_distance(c.h, middle) < 0.35, "{c:?} against {middle}");
        }

        let chroma: Vec<f32> = look.jets.iter().map(|&c| Lch::of(c).c).collect();
        let spread = |v: &[f32]| {
            v.iter().copied().fold(f32::MIN, f32::max) - v.iter().copied().fold(f32::MAX, f32::min)
        };
        assert!(spread(&look.glow) > 0.15, "{:?}", look.glow);
        assert!(spread(&chroma) > 0.01, "{chroma:?}");
    }

    #[test]
    fn two_opposite_hues_keep_to_themselves() {
        let pixels = painted(|x, _| {
            if x < 0.5 {
                [20, 60, 160]
            } else {
                [230, 110, 20]
            }
        });
        let look = faithful(&pixels);
        let (blue, orange) = (
            hue(Vec3::new(0.007, 0.045, 0.35)),
            hue(Vec3::new(0.79, 0.16, 0.007)),
        );
        for c in gas(&look).into_iter().filter(|c| c.c > 0.03) {
            let near = hue_distance(c.h, blue).min(hue_distance(c.h, orange));
            assert!(near < 0.5, "{c:?}");
        }
    }

    #[test]
    fn a_muted_cover_draws_muted_and_a_dark_one_dimmer_but_still_lit() {
        let pastel = faithful(&painted(|x, _| {
            if x < 0.5 {
                [248, 222, 228]
            } else {
                [206, 238, 220]
            }
        }));
        let neon = faithful(&painted(|x, _| {
            if x < 0.5 {
                [255, 30, 200]
            } else {
                [20, 240, 255]
            }
        }));
        let moody = faithful(&painted(
            |x, _| if x < 0.6 { [30, 52, 34] } else { [52, 38, 26] },
        ));
        let mean = |f: &dyn Fn(usize) -> f32| (0..STOPS).map(f).sum::<f32>() / STOPS as f32;

        let chroma = |look: &Look| mean(&|i| Lch::of(look.jets[i]).c);
        assert!(
            chroma(&pastel) < 0.5 * chroma(&neon),
            "{} against {}",
            chroma(&pastel),
            chroma(&neon)
        );

        let glow = |look: &Look| mean(&|i| look.glow[i]);
        assert!(
            glow(&moody) < glow(&pastel),
            "{} against {}",
            glow(&moody),
            glow(&pastel)
        );
        assert!(glow(&moody) >= GLOW.0, "{}", glow(&moody));
    }

    #[test]
    fn neon_on_black_stays_neon() {
        let pixels = painted(|x, y| match ((y - 0.3 * x) * 12.0).rem_euclid(1.0) {
            v if v < 0.08 => [255, 30, 200],
            v if (0.5..0.58).contains(&v) => [20, 240, 255],
            _ => [6, 4, 12],
        });
        let look = faithful(&pixels);
        let coloured = look.jets.iter().filter(|&&c| Lch::of(c).c > 0.05).count();
        assert!(coloured * 3 >= STOPS * 2, "{coloured} coloured stops");
    }

    #[test]
    fn a_skin_photo_keeps_its_warm_tones_and_its_greys() {
        let pixels = painted(|x, y| {
            let face = ((x - 0.5) / 0.2).powi(2) + ((y - 0.48) / 0.27).powi(2);
            if face < 1.0 {
                [224, 172, 140]
            } else {
                [124, 120, 116]
            }
        });
        let look = faithful(&pixels);
        let warm = look.jets.iter().filter(|&&c| Lch::of(c).c > 0.03).count();
        let grey = STOPS - warm;
        assert!(warm >= 2 && grey >= 4, "{warm} warm, {grey} grey");
        for c in gas(&look).into_iter().filter(|c| c.c > 0.03) {
            let degrees = c.h.to_degrees().rem_euclid(360.0);
            assert!((20.0..90.0).contains(&degrees), "skin went to {degrees:.0}");
        }
    }

    #[test]
    fn wide_puts_back_the_look_before_faithful() {
        let pixels = painted(ivy);
        let hues = cover_hues(&pixels);
        let wide = Look::ranged(
            Mode::Jets,
            hues.as_ref(),
            None,
            Ground::Theme,
            ColourRange::Wide,
        );
        assert_eq!(wide, Look::new(hues.as_ref(), None));
        assert_eq!(wide.glow, [1.0; STOPS]);
        assert_eq!(wide.turn, NOTE_TURN);
    }

    #[test]
    fn a_change_of_look_eases_over_a_second() {
        let mut theme = Theme::default();
        theme.cover(cover_hues(&solid([30, 70, 220, 255])));
        let blue = Look::ranged(
            Mode::Jets,
            theme.cover.as_ref(),
            None,
            Ground::Theme,
            ColourRange::Faithful,
        );

        let start = theme.step(1.0 / 60.0);
        assert!((start.jets[0] - SPECTRUM[0]).abs().max_element() < 0.02);

        let half = theme.step(0.5);
        assert!(half != blue && half != Look::DEFAULT);

        let done = theme.step(0.6);
        assert_eq!(done, blue);
    }
}
