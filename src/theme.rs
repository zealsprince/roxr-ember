//! The scene's colours: a hue for every jet, from the playing track's cover,
//! from rox's theme, or Ember's own spectrum. Everything here is on the CPU
//! and runs once per change.
//!
//! A look is a row of colours along the spectrum, bottom to top, and a jet
//! takes the one at its place. Only each colour's hue and chroma reach the
//! gas: the draw runs every jet's light from a deep shade to near white by
//! its heat, so a pale or dark cover can't flatten the fire.
//!
//! Ember's own look is a spectrum by frequency, warm for the bass through
//! green to blue and violet for the highs. A cover's look, by default, is
//! the cover as it is: its colours laid along the spectrum each as far as
//! it covers the cover, at its own chroma, a light colour throwing brighter
//! gas than a dark one, its greys as greys. A small vivid accent gets a
//! narrow stretch, never a third of the scene, and a cover with no colour
//! draws in its own greys to white. The Colour Range setting's Wide puts
//! back the look it replaced: the dominant hues pushed vivid, an equal
//! sector each, a grey cover leaning back to the own spectrum and one
//! colour fanned out either side of itself.
//!
//! Colours are linear sRGB throughout, as the shaders want them.

use glam::Vec3;

use crate::mode::Mode;

/// The colours along the spectrum a look holds. A jet at `at` takes stop
/// `at * STOPS`, so twelve keeps nine jets on nine different stops.
pub const STOPS: usize = 12;

/// Ember's own spectrum, red-orange at the bottom through yellow, green,
/// cyan and blue to violet at the top, at an even Oklab lightness and as
/// much chroma as sRGB holds there.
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

/// The other modes' own spectra, as Oklch hues in degrees along the
/// spectrum, each taken at the jets' lightness with as much chroma as sRGB
/// holds there.
///
/// The ribbons go fire to ice the long way round, through red, magenta and
/// violet, never green: the orb's bass ribbons burn and its highs are cold.
const RIBBON_HUES: [f32; STOPS] = [
    70.0, 55.0, 40.0, 25.0, 5.0, 345.0, 325.0, 305.0, 285.0, 265.0, 245.0, 225.0,
];
/// The rings run round the wheel by latitude, not by band: from the south
/// pole to the north, blue, violet, red, orange, gold and green. The bands
/// take turns north and south, so the bass's orange sits by the equator
/// between the next two bands' red and gold, and the rings that pile up
/// edge on at the orb's limb are neighbours on the wheel and sum to a warm
/// colour. Laid fire to ice by band, as the ribbons are, the limb summed to
/// one pink; round the wheel by band, to white.
const RING_HUES: [f32; STOPS] = [
    48.0, 40.0, 18.0, 10.0, 88.0, 80.0, 318.0, 310.0, 158.0, 150.0, 258.0, 250.0,
];
/// The head is fire trailing verdigris: an orange and gold core for the low
/// end, its fringe green through teal to cyan for the highs.
const HEAD_HUES: [f32; STOPS] = [
    50.0, 62.0, 80.0, 95.0, 115.0, 135.0, 150.0, 165.0, 175.0, 185.0, 195.0, 210.0,
];
/// The ink is dyes: vermilion and crimson for the bass, violet and
/// ultramarine in the middle, teal and viridian at the top.
const INK_HUES: [f32; STOPS] = [
    30.0, 20.0, 10.0, 355.0, 330.0, 290.0, 265.0, 250.0, 230.0, 210.0, 190.0, 175.0,
];

/// The loom is neon tubing in every colour, laid across its width from red
/// for the bass round the wheel to magenta for the highs, so the band reads
/// as a spectrum edge to edge.
const LOOM_HUES: [f32; STOPS] = [
    25.0, 50.0, 75.0, 105.0, 140.0, 175.0, 200.0, 230.0, 260.0, 290.0, 320.0, 350.0,
];
/// The circuit is a lit board: red and amber traces for the bass, gold and
/// green through the middle, cyan and electric blue for the highs.
const CIRCUIT_HUES: [f32; STOPS] = [
    30.0, 45.0, 65.0, 85.0, 110.0, 135.0, 150.0, 165.0, 185.0, 200.0, 225.0, 250.0,
];
/// The fibres are copper and silver: warm metal for the bass, cool blue
/// glass for the highs, both pale, see [`FIBRE_CHROMA`].
const FIBRE_HUES: [f32; STOPS] = [
    60.0, 65.0, 70.0, 75.0, 80.0, 90.0, 200.0, 215.0, 230.0, 245.0, 255.0, 265.0,
];
/// The blasts are fire: gold and orange for the bass, red and crimson
/// through the middle, magenta and a hot blue-violet at the top, as burning
/// metals colour a flame.
const BLAST_HUES: [f32; STOPS] = [
    75.0, 62.0, 50.0, 40.0, 30.0, 22.0, 12.0, 0.0, 345.0, 325.0, 295.0, 270.0,
];
/// How much of the chroma sRGB holds the fibres' own colours take. Down,
/// they go to silver and pale gold; at 1, as vivid as the other modes'.
const FIBRE_CHROMA: f32 = 0.6;

/// The ground the ink lies on with no theme to take one from: a deep slate,
/// dark enough that the lit plumes read as smoke, blue enough that it isn't
/// a hole in the window.
const INK_GROUND: Vec3 = Vec3::new(0.006, 0.007, 0.011);

/// The background behind everything, at the top and at the bottom.
const BACK: [Vec3; 2] = [
    Vec3::new(0.0012, 0.0011, 0.0018),
    Vec3::new(0.003, 0.0026, 0.0042),
];

/// The lightness a jet's colour is held at. The draw ramps lightness by
/// heat, so this only sets which chroma a hue can reach.
const JET_LIGHTNESS: f32 = 0.7;

/// The least chroma a jet's colour gets: a muted cover still throws
/// coloured light, at the cover's hue.
const JET_CHROMA: f32 = 0.11;

/// How far a cover's chroma is pushed up on its way to a jet. Covers are
/// printed matter and their colours read dull as light.
const CHROMA_BOOST: f32 = 1.5;

/// Where colours come from: the Colours setting, or `EMBER_COLOURS`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colours {
    /// The cover, then rox's theme, then Ember's own spectrum.
    #[default]
    Cover,
    /// rox's theme alone, then Ember's own.
    Palette,
    /// Ember's own spectrum, whatever plays.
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

    /// What `EMBER_COLOURS=name` names, or the cover. A name Ember doesn't
    /// know is said in the log and the cover used.
    pub fn from_env_value(name: &str) -> Colours {
        Colours::from_name(name.trim()).unwrap_or_else(|| {
            log::info!("EMBER_COLOURS={name} isn't cover, palette or own, using the cover");
            Colours::Cover
        })
    }
}

/// How far the colours range from what they come from: the Colour Range
/// setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColourRange {
    /// The cover's or the theme's own colours, as much of each as there is,
    /// at their own chroma and lightness, and its greys as greys.
    #[default]
    Faithful,
    /// Their hues pushed vivid and spread across the spectrum, a grey cover
    /// in Ember's own, as Ember drew before the setting.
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

/// What the scene lies on: the Ground setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ground {
    /// The theme's own: on a light theme the glowing scenes print on its
    /// colour as pigment, on a dark one they glow in the dark.
    #[default]
    Theme,
    /// The dark whatever the theme, as Ember drew before it followed one.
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

/// What colours a jet's trail: the Trail Colour setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrailColour {
    /// The note sounding in the jet's slice when the gas left, so a melody
    /// draws a trail whose colour changes note by note.
    #[default]
    Note,
    /// The jet's own colour, all along it.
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

/// Everything the draw colours with. Ember's own look is [`Look::DEFAULT`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The jets' colours along the spectrum, bottom first.
    pub jets: [Vec3; STOPS],
    /// How bright the gas each stop throws is against its energy: 1 for
    /// every own look, more for a light colour of a cover and less for a
    /// dark one, so a cover's lightness reaches the scene as well as its hue.
    pub glow: [f32; STOPS],
    /// How far round the hue wheel a note at the edge of a jet's slice turns
    /// its gas's colour, in radians, on top of the walk along the look.
    pub turn: f32,
    /// Whether a note's walk from one of the look's colours to the next
    /// goes straight across in Oklab, through grey where they're far apart,
    /// instead of keeping its chroma round the wheel: a faithful look's, so
    /// a walk from a cover's blue to its orange never passes a pink the
    /// cover doesn't have.
    pub straight: bool,
    pub back: [Vec3; 2],
    /// The paper a glowing scene prints on under a light theme, linear: the
    /// colour around the target, which the post pass lays down as it is.
    pub ground: Vec3,
    /// How far the glowing scene has gone over to print, 0 light on the
    /// dark and 1 pigment on `ground`. The ink is lit smoke on its own
    /// ground either way and never prints.
    pub paper: f32,
    /// How far `back` is the colour round the target, which the panel's
    /// edges have to meet: 1 on a dark theme's ground and the ink's on the
    /// theme's, 0 on Ember's own near-black and the charcoal kept dark. The
    /// post pass leaves that much of the ground out of its vignette.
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

    /// The look for these hues and this theme in the jets. No hues is the
    /// own spectrum; no palette, or a dark one, the built-in background.
    pub fn new(hues: Option<&Hues>, palette: Option<&Palette>) -> Look {
        Look::for_mode(Mode::Jets, hues, palette)
    }

    /// The look for these hues and this theme in `mode`, on the theme's
    /// ground.
    pub fn for_mode(mode: Mode, hues: Option<&Hues>, palette: Option<&Palette>) -> Look {
        Look::on(mode, hues, palette, Ground::Theme)
    }

    /// The look for these hues and this theme in `mode` with the colour
    /// range Wide: its own spectrum with the hues mixed in, on `ground`.
    pub fn on(mode: Mode, hues: Option<&Hues>, palette: Option<&Palette>, ground: Ground) -> Look {
        Look::ranged(mode, hues, palette, ground, ColourRange::Wide)
    }

    /// The look for these hues and this theme in `mode`, on `ground`, with
    /// the hues taken as `range` says: faithful to them, or the own spectrum
    /// with them mixed in. Following a light theme, the glowing modes print
    /// on its colour; kept dark, they keep a charcoal box. The ink lies on
    /// the theme's own colour, pale or dark, unless the ground is kept dark.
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

    /// Ember's own look in `mode`.
    pub fn own(mode: Mode) -> Look {
        let hues = match mode {
            Mode::Jets | Mode::Row | Mode::Vortex => return Look::DEFAULT,
            Mode::Ribbons => RIBBON_HUES,
            Mode::Rings => RING_HUES,
            Mode::Head => HEAD_HUES,
            Mode::Ink => INK_HUES,
            Mode::Loom => LOOM_HUES,
            Mode::Circuit => CIRCUIT_HUES,
            Mode::Fibres => FIBRE_HUES,
            Mode::Blasts => BLAST_HUES,
        };
        let chroma = if mode == Mode::Fibres {
            FIBRE_CHROMA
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

    /// The look's own hues for the draw to keep a mixed colour to, as
    /// `hues` in `draw_common.wgsl`: each stop's hue as a unit direction in
    /// Oklab's a and b, 1 for keeping to them, and 1 for a stop with a hue
    /// of its own. All zero for a look that doesn't keep to its colours,
    /// Ember's own and Wide, whose spectra are every hue already.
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

    /// How bright the gas a jet at `at` along the spectrum throws is, against
    /// its energy, eased between the stops.
    pub fn glow(&self, at: f32) -> f32 {
        let at = if at.is_finite() { at } else { 0.0 };
        let x = (at.clamp(0.0, 1.0) * STOPS as f32 - 0.5).clamp(0.0, (STOPS - 1) as f32);
        let below = x.floor() as usize;
        let above = (below + 1).min(STOPS - 1);
        let t = x - below as f32;
        self.glow[below] * (1.0 - t) + self.glow[above] * t
    }

    /// The colour of a jet at `at` along the spectrum, 0..1.
    pub fn jet(&self, at: f32) -> Vec3 {
        let at = if at.is_finite() {
            at.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.jets[((at * STOPS as f32) as usize).min(STOPS - 1)]
    }

    /// The colour of gas a jet at `at` threw on a note `note` across its
    /// slice, -1 its bottom, 0 its middle and 1 its top: the look walked
    /// `walk` along the spectrum each way, smoothly between its stops, then
    /// turned round the hue wheel by the look's turn each way. So a melody
    /// inside one jet's slice moves through the look's own neighbouring
    /// colours and a little past them, and a note in the middle of the slice
    /// is the jet's colour exactly.
    pub fn note(&self, at: f32, note: f32, walk: f32) -> Vec3 {
        if note == 0.0 || !note.is_finite() {
            return self.jet(at);
        }

        let note = note.clamp(-1.0, 1.0);
        let walked = Lch::of(self.smooth(at + note * walk));
        let h = walked.h + note * self.turn;
        fit(lch_lab(walked.l, walked.c, h))
    }

    /// The look at `at` along the spectrum, eased between the stops instead
    /// of stepping from one to the next.
    fn smooth(&self, at: f32) -> Vec3 {
        let x = (at.clamp(0.0, 1.0) * STOPS as f32 - 0.5).clamp(0.0, (STOPS - 1) as f32);
        let below = x.floor() as usize;
        let above = (below + 1).min(STOPS - 1);
        let t = x - below as f32;
        if self.straight {
            // Two of a cover's colours far apart on the wheel don't blend:
            // the walk takes the nearer, so it never shows a hue between
            // them the cover doesn't hold.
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

    /// The hues laid along the spectrum in sectors, each a vivid colour of
    /// its hue.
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

    /// A look faithful to the parts of `hues`: each laid along the spectrum
    /// as far as it covers the cover, a vivid accent no further than a
    /// stop, at its own chroma lifted a little and with gas as bright as it
    /// is light. The colours run round the hue wheel from one end of the
    /// cover's range to the other, then its greys from dark to light, so a
    /// note's walk along the look never leaves the cover's own colours. A
    /// cover of one colour varies by lightness and chroma along it, a
    /// little in hue, and a cover with none is a grade of its own greys.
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
                // Where along its own run this stop is, -1..1.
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
                    // Greys grade from the darkest the cover holds to its
                    // lightest, keeping whatever faint tint each has.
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

    /// `self` at `t` 0 and `other` at 1. Each colour moves in Oklab with
    /// its colourfulness carried across, so going from orange to blue
    /// doesn't pass through grey.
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

    /// `self`'s jets with the ground, the backdrop and the paper of `self`
    /// at `t` 0 and `other` at 1.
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

/// How much of a faithful look's chroma it takes from the cover's: covers
/// are printed matter and read a little dull as light. Up, every cover
/// glows like neon; at 1, a pastel cover stays exactly as pale.
const FAITHFUL_CHROMA: f32 = 1.25;

/// How bright a faithful look's gas is for a colour as light as the cover's
/// darkest and its lightest, against its energy. A cover's dark colours
/// throw dimmer gas, but never so dim that it stops reading as light. Up on
/// the first, a dark moody cover lights up as a pale one does; down, it
/// sinks into the ground.
const GLOW: (f32, f32) = (0.7, 1.15);

/// How a faithful look's greys grade: the gas's brightness at the darkest
/// and the lightest stop, each lifted by [`GREY_SPAN`] of how light the
/// cover's darkest and lightest grey are; their colours' lightness from the
/// bass to the highs; and the most chroma a grey keeps of its tint. A black
/// and white cover runs from dim smoke at the bass to white at the top.
const GREY_GLOW: (f32, f32) = (0.55, 0.85);
const GREY_SPAN: f32 = 0.3;
const GREY_LIGHTNESS: (f32, f32) = (0.45, 0.8);
const GREY_TINT: f32 = 0.025;

/// How far a colour's run of stops spreads round the wheel either way, in
/// radians, how much its chroma and its gas's brightness vary along it, as
/// shares either way: for a cover of one colour, which has nothing else to
/// tell its bands apart, and for one of several.
const ONE_HUE_SPREAD: ((f32, f32), f32) = ((0.12, 0.25), 0.22);
const MANY_HUE_SPREAD: ((f32, f32), f32) = ((0.04, 0.1), 0.08);

/// A faithful look's turn on a note, in radians: about the width of a
/// colour's own run, so a melody stays in the cover's colours.
const FAITHFUL_TURN: f32 = 0.08;

/// The least of a cover a colour has to cover to be laid along the
/// spectrum, unless it's vivid enough to count as an accent. A speck of a
/// dull colour is part of what it sits on.
const SPECK: f32 = 0.02;

/// The lightness under which a grey beside a cover's colours counts as the
/// ground they sit on, and how much of its area it keeps. Up on the share, a
/// dark sleeve's black takes more of the scene as dark smoke.
const BLACK_GROUND: (f32, f32) = (0.2, 0.15);
const ACCENT_CHROMA: f32 = 0.09;

/// The gas's brightness for a colour of lightness `l`.
fn lit_glow(l: f32) -> f32 {
    GLOW.0 + (GLOW.1 - GLOW.0) * smoothstep((0.15, 0.85), l)
}

/// A cover's parts as its colours, merged where two are one hue and ordered
/// round the wheel from one end of its range to the other, and its greys,
/// merged where two are about as light and ordered dark to light. Specks
/// are left out, a vivid accent kept.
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

    // Beside colours, a near-black is the ground they sit on, not one of
    // them: a neon sign on black drew mostly dark grey smoke.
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

/// How many of the look's stops each part takes, colours then greys: as
/// many as its share of the cover, at least one, by the largest remainder,
/// so a vivid accent covering a twentieth of the cover takes one stop and a
/// field covering half of it six. Past [`STOPS`] parts the smallest go.
fn stops_for(colours: &[Part], greys: &[Part]) -> Vec<usize> {
    let parts: Vec<&Part> = colours.iter().chain(greys).collect();
    let total: f32 = parts.iter().map(|p| p.area).sum::<f32>().max(1e-6);
    let wanted: Vec<f32> = parts
        .iter()
        .map(|p| p.area / total * STOPS as f32)
        .collect();

    let mut runs: Vec<usize> = wanted.iter().map(|w| (w.floor() as usize).max(1)).collect();
    // Too many: the smallest share whose run is over its due gives a stop
    // back, then the smallest of all, until the stops are all spoken for.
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

/// How far round the hue wheel the notes at the ends of a jet's slice turn
/// its gas's colour, in radians, on top of the walk along the look. Up, a
/// melody inside one jet runs through more of the wheel and strays from the
/// look's own colours; down, only the walk along the look shows.
const NOTE_TURN: f32 = 0.6;

/// A jet's colour at hue `c`: held at one lightness, with its chroma pushed
/// up to read as light but kept inside sRGB.
fn vivid(c: Lch) -> Vec3 {
    let most = max_chroma(JET_LIGHTNESS, c.h);
    let chroma = (c.c * CHROMA_BOOST).max(JET_CHROMA).min(most);
    lch_to_rgb(JET_LIGHTNESS, chroma, c.h)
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
    /// The solid colour round the target, when rox says there is one.
    pub stage: Option<Vec3>,
}

impl Palette {
    /// What the target sits on: the stage rox names, or the window's
    /// background when it names none.
    pub fn around(&self) -> Vec3 {
        self.stage.unwrap_or(self.background)
    }

    /// Whether a glowing scene prints on what it sits on: a light theme,
    /// and a light colour round the target to print on. Pigment on a dark
    /// ground is all but invisible, so a dark ground glows whatever `dark`
    /// says. rox under song theming has sent a light cover's `dark: false`
    /// with the dark theme's `stage: #121212`, the colour it painted round
    /// the panel, and printed there the scene was gone.
    pub fn prints(&self) -> bool {
        !self.dark && Lch::of(self.around()).l >= PAPER_LIGHTNESS
    }
}

/// The lightest a ground may be and still count as dark, in Oklab lightness,
/// for [`Palette::prints`]: about #6a6a6a, between rox's dark grounds, near
/// 0.2, and its light ones, past 0.9.
const PAPER_LIGHTNESS: f32 = 0.55;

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

/// The scene's background under a light theme. Light needs the dark: drawn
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
    let into = Vec3::from_array(out.to_array().map(|c| inverse_film(c, EXPOSURE * 0.95)));
    [into * 0.8, into]
}

/// The glowing scenes' ground under a dark theme: the colour round the
/// target, so the panel sits flush with the panels beside it instead of a
/// black hole in the window, held dark enough that the gas keeps its blacks.
/// A ground past [`DARK_GROUND`] in lightness or [`DARK_CHROMA`] in chroma is
/// brought down to them in its own hue. Even top to bottom and left out of
/// the vignette, so the panel's edges meet the window: darker at the top and
/// vignetted, its edges came out at #0d0d0d in a #121212 window, measured in
/// rox.
fn dark_ground(around: Vec3) -> [Vec3; 2] {
    let lch = Lch::of(around);
    let out = lch_to_rgb(lch.l.min(DARK_GROUND), lch.c.min(DARK_CHROMA), lch.h);
    let into = Vec3::from_array(out.to_array().map(|c| inverse_film(c, EXPOSURE)));
    [into, into]
}

/// The lightest and most colourful a dark theme's ground may come out, in
/// Oklab lightness and chroma: about #222 grey, or a navy like #1c2440. Up,
/// a mid-dark theme's ground comes through as it is and the faint gas sinks
/// into it; down, every dark theme lies on near-black. rox's dark panels
/// sit round 0.2 to 0.23; a cover's song theming reaches 0.4 in a wine.
const DARK_GROUND: f32 = 0.25;
const DARK_CHROMA: f32 = 0.06;

/// The ink's ground for what the target sits on: the colour that comes out
/// of the post pass as that colour, so the panel sits in the window as part
/// of it. Even, and left out of the vignette, as [`dark_ground`] is.
fn ink_ground(background: Vec3) -> [Vec3; 2] {
    let into = Vec3::from_array(
        background
            .to_array()
            .map(|c| inverse_film(c.clamp(0.0, 0.92), EXPOSURE)),
    );
    [into, into]
}

/// The lightness the light theme's backdrop comes out at, in Oklab: about
/// sRGB #262626.
const LIGHT_BACKDROP: f32 = 0.25;

/// The post pass's exposure, which `render.rs` hands the post pass and the
/// light theme's backdrop has to undo.
pub const EXPOSURE: f32 = 0.9;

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

/// The theme's hues: its accent and highlight, and the cover's colours
/// when song theming gives it them.
///
/// A theme has no areas, so its parts weigh by what they are: the cover's
/// two colours under song theming the most, the accent next, the mark over
/// it least.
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

/// Hues with no colour to take, which leave a Wide look in the own spectrum.
const GREY: Hues = Hues {
    colours: [Part::NONE.colour; MAX_HUES],
    count: 0,
    strength: 0.0,
    parts: [Part::NONE; CLUSTERS],
    parted: 0,
    taken: false,
};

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
        lab_to_lch(oklab(rgb))
    }
}

/// The most colours a set of hues holds.
pub const MAX_HUES: usize = 6;

/// What a cover or a theme gives the look: up to [`MAX_HUES`] colours in
/// order round the hue wheel, and how far the look should go towards them,
/// 0 for a grey cover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hues {
    pub colours: [Lch; MAX_HUES],
    pub count: usize,
    pub strength: f32,
    /// The colours the cover is made of, greys too, each with how much of
    /// the cover it takes, 0..1, heaviest first: what a faithful look lays
    /// along the spectrum.
    pub parts: [Part; CLUSTERS],
    pub parted: usize,
    /// Whether the Wide look found colour enough to take at all. A cover it
    /// didn't leaves the Cover setting to the theme there, as it always did.
    pub taken: bool,
}

/// One colour of a cover and how much of it it covers.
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

    /// The parts the cover is made of.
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

/// The chroma at which a colour starts to count as coloured, and where it
/// counts in full. Under the first it gives no hue.
const CHROMA: (f32, f32) = (0.035, 0.09);

/// Two hues closer than this are one colour, in radians.
const SAME_HUE: f32 = 0.35;

/// A set of hues spanning less than this is one colour, fanned out to
/// `FAN` either side so its jets stay told apart. In radians.
const ONE_COLOUR: f32 = 0.5;
const FAN: f32 = 0.3;

/// The clusters the cover is reduced to.
const CLUSTERS: usize = 8;

/// The cover's hues from its 256 by 256 RGBA pixels, or `None` when nearly
/// all of it is transparent or black.
///
/// The pixels are reduced to a few dominant colours by a weighted k-means
/// in Oklab, with each pixel weighted up by its chroma, so a red logo on a
/// grey sleeve still counts for more than its share of the area, and down
/// when it's near black, where noise is all the colour there is.
pub fn cover_hues(rgba: &[u8]) -> Option<Hues> {
    let parts = parts_of(rgba)?;
    Some(wide_hues(rgba).unwrap_or(GREY).with_parts(&parts))
}

/// The hues the Wide look takes from a cover: its dominant colours by a
/// k-means weighted by chroma. `None` when it holds next to no light colour.
fn wide_hues(rgba: &[u8]) -> Option<Hues> {
    let samples = samples(rgba);
    let total: f32 = samples.iter().map(|s| s.1).sum();
    if samples.len() < 64 || total < 16.0 {
        return None;
    }

    // A cluster under a thirtieth of the weight is a detail, not a colour
    // of the cover.
    let clusters = kmeans(&samples, CLUSTERS);
    let colours: Vec<Lch> = clusters
        .iter()
        .filter(|(_, weight)| weight / total >= 0.033)
        .map(|&(lab, _)| lab_to_lch(lab))
        .collect();

    // A grey cover still answers, with no strength, so the look stays
    // Ember's own.
    let vivid = colours.iter().map(|c| c.c).fold(0.0, f32::max);
    hues_of(colours).or(Some(Hues {
        strength: smoothstep(CHROMA, vivid),
        taken: true,
        ..GREY
    }))
}

/// The colours a cover is made of, by how much of it each covers: a
/// k-means over every opaque pixel weighted by area alone, so a field of
/// grey counts as much as a field of red. A near-black pixel weighs a
/// little less, since a dark ground is what a cover's colours sit on rather
/// than one of them. `None` when nearly all of it is transparent.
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

/// How many colours a cover is reduced to for a faithful look. Its seeding
/// takes each farthest colour in turn, so a small accent unlike the rest
/// gets a centre of its own.
const PARTS: usize = 8;

/// Hues from colours, heaviest first: the coloured ones, one per hue, in
/// order round the wheel starting after its widest gap, so the sectors run
/// from one end of the cover's range to the other. `None` when none has
/// colour.
fn hues_of(colours: Vec<Lch>) -> Option<Hues> {
    let mut kept: Vec<Lch> = Vec::new();
    for c in colours.into_iter().filter(|c| c.c >= CHROMA.0) {
        if kept.len() < MAX_HUES && kept.iter().all(|k| hue_distance(k.h, c.h) > SAME_HUE) {
            kept.push(c);
        }
    }
    let first = *kept.first()?;
    let strength = smoothstep(CHROMA, kept.iter().map(|c| c.c).fold(0.0, f32::max));

    // One colour fans out either side of itself.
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

// ── Colour space ──

fn mix_colour(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    // At either end, or between one colour and itself, the colour as it is:
    // the trip through Oklab would move it by a rounding.
    if t <= 0.0 || a == b {
        return a;
    }
    if t >= 1.0 {
        return b;
    }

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

/// How far apart two hues are the short way round, in radians.
fn hue_distance(a: f32, b: f32) -> f32 {
    let delta = (b - a + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
    delta.abs()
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

/// How long a change of ground takes, in seconds: about rox's own fade
/// between themes, which sends its palette once, as it will be when the fade
/// lands, so Ember runs its own fade beside rox's. Up, the panel lags the
/// window round it; down, it snaps between dark and light.
pub const GROUND_EASE: f32 = 0.35;

/// The look the scene shows, easing towards the newest one it was given:
/// its colours over [`EASE`], its ground over [`GROUND_EASE`].
#[derive(Clone, Debug)]
pub struct Theme {
    colours: Colours,
    range: ColourRange,
    ground: Ground,
    mode: Mode,
    from: Look,
    to: Look,
    /// Seconds into the colours' ease, [`EASE`] once it's done.
    at: f32,
    /// Where the ground's ease started, and seconds into it.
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

    /// What the scene lies on changed: the new ground eases in as a new
    /// theme's does.
    pub fn set_ground(&mut self, ground: Ground) {
        self.ground = ground;
        self.retarget();
    }

    /// How far the colours range changed: the new look eases in over the
    /// look's usual second.
    pub fn set_range(&mut self, range: ColourRange) {
        self.range = range;
        self.retarget();
    }

    /// Where the colours come from changed: the new ones ease in over the
    /// look's usual second, as a new cover's do.
    pub fn set_colours(&mut self, colours: Colours) {
        self.colours = colours;
        self.retarget();
    }

    /// The mode changed: its own spectrum and ground ease in over the
    /// look's usual second.
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.retarget();
    }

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

    /// What the hues come from, by the setting.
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
        // The ground is the theme's whatever the hues come from: Ember's own
        // colours are its jets', not the window they sit in.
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

        // A change mid-ease starts from wherever the scene is now, each half
        // on its own clock.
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

            // Paper that isn't showing has no colour to ease from, and paper
            // going away keeps its colour while it fades.
            if now.paper <= 0.0 {
                self.ground_from.ground = target.ground;
            }
            if target.paper <= 0.0 {
                target.ground = now.ground;
            }
        }
        self.to = target;
    }

    /// The look now, with each ease's curve applied.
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

    /// Moves the eases on by `dt` seconds and returns the look.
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

        // Each stop turns the same way round the wheel as the one before.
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

        // One colour fans out, so the first and last jets differ in hue.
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
        assert_eq!(hues.count, 2, "{hues:?}");

        // Half the jets one colour and half the other, each half together.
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

        // With no cover, the cover setting falls back to the palette.
        themes[0].cover(None);
        themes[0].step(EASE);
        assert!(themes[0].now().jets.iter().all(|&c| green(c)));

        // A change of source while running eases to the new one.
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

        // A deep navy comes out as itself, so the panel sits flush.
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

        // A bright wine from a cover is held down to the cap, in its hue.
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

        // The stage when rox names one, the window's background when not,
        // and the dark backdrop kept for the crossfade's dark half.
        for mode in Mode::ALL.into_iter().filter(|&m| m != Mode::Ink) {
            let look = Look::for_mode(mode, None, Some(&palette));
            assert_eq!(look.paper, 1.0, "{mode:?}");
            assert_eq!(look.ground, palette.stage.unwrap(), "{mode:?}");
            assert_eq!(look.back, Look::own(mode).back, "{mode:?}");
        }
        palette.stage = None;
        assert_eq!(Look::new(None, Some(&palette)).ground, palette.background);

        // The ink never prints: it's lit smoke on the theme's own colour.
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

        // Going light, the paper comes up in its own colour from the start,
        // never through a colour it had before.
        theme.palette(Some(light));
        let start = theme.step(1.0 / 60.0);
        assert!(start.paper > 0.0 && start.paper < 0.1, "{}", start.paper);
        assert_eq!(start.ground, light.background);
        let half = theme.step(GROUND_EASE / 2.0 - 1.0 / 60.0);
        assert!((half.paper - 0.5).abs() < 0.05, "{}", half.paper);
        assert_eq!(theme.step(GROUND_EASE).paper, 1.0);
        assert_eq!(theme.now().jets, Look::DEFAULT.jets);

        // Kept dark, the same light theme fades back off the paper.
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
            // Vivid, and each stop a colour of its own.
            for pair in look.jets.windows(2) {
                assert!(Lch::of(pair[0]).c > 0.1, "{pair:?}");
                assert!(hue_distance(hue(pair[0]), hue(pair[1])) > 0.1, "{pair:?}");
            }
        }

        // The ribbons and the rings burn at the bottom and run cold at the
        // top.
        for mode in [Mode::Ribbons, Mode::Rings] {
            let look = Look::own(mode);
            assert!(look.jet(0.05).x > look.jet(0.05).z, "{mode:?}");
            assert!(look.jet(0.95).z > look.jet(0.95).x, "{mode:?}");
        }
    }

    #[test]
    fn a_light_theme_on_a_dark_stage_glows_instead_of_printing() {
        // A light cover's song theme says light while the panel sits on the
        // dark theme's stage: pigment there would be all but invisible.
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

        // On a light stage, or with none and a light window, it prints.
        palette.stage = Some(hex("#ededed").unwrap());
        assert!(palette.prints());
        palette.stage = None;
        assert!(palette.prints());
        assert_eq!(Look::for_mode(Mode::Jets, None, Some(&palette)).paper, 1.0);
    }

    #[test]
    fn a_dark_themes_ground_comes_out_as_the_window_everywhere() {
        // The post pass keeps a flush ground out of its vignette, so what
        // the film curve makes of it is the window's colour at the top and
        // the bottom alike, and at the edges.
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

        // Ember's own near-black and the ground kept dark aren't the window's,
        // and keep the vignette.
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

        // What the post pass makes of the ground is the theme's background,
        // whichever colours the ink takes.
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

        // A dark theme's ground is dark, and with no theme it's the slate.
        palette.background = hex("#121212").unwrap();
        palette.dark = true;
        let look = Look::for_mode(Mode::Ink, None, Some(&palette));
        assert!(look.back[1].max_element() < 0.02, "{look:?}");
        assert_eq!(Look::for_mode(Mode::Ink, None, None).back[1], INK_GROUND);

        // Kept dark, the ink lies on its own slate whatever the theme.
        palette.background = hex("#ece8e0").unwrap();
        palette.dark = false;
        let look = Look::on(Mode::Ink, None, Some(&palette), Ground::Dark);
        assert_eq!(look.back[1], INK_GROUND);
    }

    /// A 256 square cover painted by `paint` from x and y, 0..1.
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

    /// Every colour the look's gas can take: each stop, and the notes at
    /// either edge of every jet's slice and between.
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

    /// The owner's ivy: teal leaves on deep purple, a thin gold ring.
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

        // Red, pink and magenta sit from about 330 to 40 degrees in Oklch;
        // the cover's purple sits near 305, its teal near 185.
        for c in gas(&look).into_iter().filter(|c| c.c > 0.03) {
            let degrees = c.h.to_degrees().rem_euclid(360.0);
            assert!(
                !(degrees > 330.0 || degrees < 40.0),
                "a red at {degrees:.0}: {c:?}"
            );
        }

        // The ring covers a few percent of the cover and takes one stop.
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

        // The purple, the most of the cover, takes the most of the spectrum.
        let purple = look
            .jets
            .iter()
            .filter(|&&c| hue_distance(hue(c), 305f32.to_radians()) < 0.4)
            .count();
        assert!(purple >= STOPS / 2, "{purple} purple stops");
    }

    #[test]
    fn a_black_and_white_cover_draws_in_its_greys_and_no_hue() {
        // A white sleeve with a black ring and black type, and the two
        // plain ones.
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

            // Brightness does the work hue did: the highs brighter than the
            // bass, step by step.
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
        // Blue on one half, orange on the other: nothing green or purple
        // between them.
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
        // Thin magenta and cyan lines on a black sleeve.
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
