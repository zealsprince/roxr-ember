//! The settings a user picks for Ember on each render target, as
//! `renderer.json` declares them under `capabilities.renderer.settings`. rox
//! sends every one in `hello` and again, the whole set, on a `settings` line
//! whenever the user moves one, and each applies on the next step.
//!
//! `EMBER_MODE` and `EMBER_COLOURS` stay as a developer's overrides: set,
//! they win over what the target says, since reaching Ember at all takes
//! listing them in rox's `ROX_PLUGIN_ENV` on purpose.

use std::collections::HashSet;

use crate::drive::Drive;
use crate::mode::Mode;
use crate::sim::Sim;
use crate::theme::{ColourRange, Colours, Ground, Theme, TrailColour};
use crate::wire::Values;

/// Where Calm to Wild sits unless the target says otherwise: the scene as
/// Ember draws it with no setting at all.
pub const WILD: f32 = 50.0;

/// Where Trail Length and Beat Pulse sit unless the target says otherwise:
/// the trails as Ember drew them before either setting, and the pulse as
/// designed.
pub const TRAILS: f32 = 50.0;
pub const PULSE: f32 = 50.0;
/// Sparks' middle, where a full kick throws as many as Ember is tuned for,
/// and where it starts: under the middle, since a shower on every kick wears
/// on a busy track.
pub const SPARKS: f32 = 50.0;
pub const SPARKS_DEFAULT: f32 = 30.0;

/// Time Follows Music's default: the music clearly holds the clock, a lull
/// hanging nearly still and each hit stepping the picture on, while a
/// little of the clock always runs so a sparse passage never stops dead.
pub const MUSIC_CLOCK: f32 = 90.0;
/// Emitter Drift's default, a slight wander, and the value it's measured
/// against: at this much the sim's roots wander as far as it's tuned for.
pub const EMITTER_DRIFT: f32 = 20.0;

/// How out of focus the scenes that have depth of field draw what's off
/// their focus: the Depth of Field setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DepthOfField {
    /// Sharp throughout, as Ember drew before it had any.
    Off,
    /// Each scene's own blur, as it's tuned.
    #[default]
    Soft,
    /// Deeper: the near and far melt into wide discs and only a slab round
    /// the focus stays sharp.
    Strong,
}

impl DepthOfField {
    pub const ALL: [DepthOfField; 3] =
        [DepthOfField::Off, DepthOfField::Soft, DepthOfField::Strong];

    pub fn name(self) -> &'static str {
        match self {
            DepthOfField::Off => "off",
            DepthOfField::Soft => "soft",
            DepthOfField::Strong => "strong",
        }
    }

    pub fn from_name(name: &str) -> Option<DepthOfField> {
        DepthOfField::ALL.into_iter().find(|d| d.name() == name)
    }

    /// The aperture against each scene's own, 0 for none. Strong opens it
    /// by this much: up, the far particles of a scene go to discs too faint
    /// to read; down, it's hard to tell from Soft.
    pub fn strength(self) -> f32 {
        match self {
            DepthOfField::Off => 0.0,
            DepthOfField::Soft => 1.0,
            DepthOfField::Strong => 1.8,
        }
    }
}

/// The Scene setting's value for letting Ember pick.
pub const AUTO: &str = "auto";

/// What the target picked, with the defaults the manifest declares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Whether Ember picks the scene itself as the music goes, the Scene
    /// setting's Auto. Off, it draws `mode`, which is also the scene Auto
    /// starts on.
    pub auto: bool,
    pub mode: Mode,
    pub colours: Colours,
    /// How far the colours range from what they come from.
    pub range: ColourRange,
    /// What the scene lies on: the theme's ground, or the dark.
    pub ground: Ground,
    /// Calm to Wild, 0 to 100: how hard the music moves the scene, and how
    /// loud it has to be to open it fully.
    pub wild: f32,
    /// Time Follows Music, 0 to 100: how much the music holds the
    /// simulation's clock, from always flowing at 0 to moving only on the
    /// music at 100.
    pub music_clock: f32,
    /// What colours a jet's trail along its length.
    pub trail: TrailColour,
    /// Trail Length, 0 to 100.
    pub trails: f32,
    /// Beat Pulse, 0 to 100.
    pub pulse: f32,
    /// Sparks, 0 to 100: how many a hit throws, none at 0.
    pub sparks: f32,
    /// Emitter Drift, 0 to 100: how far the jets' roots wander, none at 0.
    pub emitter_drift: f32,
    /// Whether the camera moves on its own between drags.
    pub drift: bool,
    pub depth: DepthOfField,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            auto: true,
            mode: Mode::Jets,
            colours: Colours::Cover,
            range: ColourRange::Faithful,
            ground: Ground::Theme,
            wild: WILD,
            music_clock: MUSIC_CLOCK,
            trail: TrailColour::Note,
            trails: TRAILS,
            pulse: PULSE,
            sparks: SPARKS_DEFAULT,
            emitter_drift: EMITTER_DRIFT,
            drift: true,
            depth: DepthOfField::Soft,
        }
    }
}

impl Settings {
    /// How hard the music moves the scene: 1 at the middle of Calm to
    /// Wild, halving towards Calm and doubling towards Wild.
    pub fn response(&self) -> f32 {
        2f32.powf((self.wild.clamp(0.0, 100.0) - WILD) / WILD)
    }

    /// How loud the music has to be for the scene to open fully, 0 to 100,
    /// 50 at a mastered track's loudness: Calm to Wild again. Towards Wild
    /// a quiet master opens the scene too, as Wild lifts a quiet passage;
    /// towards Calm only loud music does. Sensitivity was a setting of its
    /// own, but it moved the same thing a person reaches for Calm to Wild
    /// for, and two sliders for one wish were one too many.
    pub fn sensitivity(&self) -> f32 {
        self.wild.clamp(0.0, 100.0)
    }

    /// How long the trails last against how Ember drew them before the
    /// setting: 1 at the middle of Trail Length, halving towards Short and
    /// doubling towards Long. The gas and the particles fade at its inverse.
    pub fn persistence(&self) -> f32 {
        2f32.powf((self.trails.clamp(0.0, 100.0) - TRAILS) / TRAILS)
    }

    /// How hard a hit pulses through the gas already in flight and the
    /// volume breathes with the music, 0 for neither, 1 at the middle of
    /// Beat Pulse and 2 at its top.
    pub fn beat(&self) -> f32 {
        self.pulse.clamp(0.0, 100.0) / PULSE
    }

    /// Puts the settings that need no rebuilding onto the scene's parts,
    /// from the next step on: the ground eases over the theme's fade, and
    /// the rest change what the gas does from here while what's already in
    /// flight carries on as it left.
    pub fn steer(&self, sim: &mut Sim, theme: &mut Theme) {
        theme.set_ground(self.ground);
        theme.set_range(self.range);
        sim.set_music_clock(self.music_clock.clamp(0.0, 100.0) / 100.0);
        sim.set_emitter_drift(self.emitter_drift.clamp(0.0, 100.0) / EMITTER_DRIFT);
        sim.set_trail_colour(self.trail);
        sim.set_persistence(self.persistence());
        sim.set_beat(self.beat());
        sim.set_sparks(self.sparks.clamp(0.0, 100.0) / SPARKS);
    }

    /// One line for the log saying every setting.
    pub fn describe(&self) -> String {
        format!(
            "mode {}, colours from {} {}, ground {}, calm to wild {:.0}, time follows music {:.0}, trail colour by {}, trail length {:.0}, beat pulse {:.0}, sparks {:.0}, emitter drift {:.0}, camera drift {}, depth of field {}",
            if self.auto { "auto" } else { self.mode.name() },
            self.colours.name(),
            self.range.name(),
            self.ground.name(),
            self.wild,
            self.music_clock,
            self.trail.name(),
            self.trails,
            self.pulse,
            self.sparks,
            self.emitter_drift,
            if self.drift { "on" } else { "off" },
            self.depth.name()
        )
    }
}

/// The settings as they stand, the overrides from the environment, and the
/// keys and values already said in the log, so each is said once.
#[derive(Debug, Default)]
pub struct Chosen {
    picked: Settings,
    mode: Option<Mode>,
    colours: Option<Colours>,
    said: HashSet<String>,
}

impl Chosen {
    /// The defaults, under whatever `EMBER_MODE` and `EMBER_COLOURS` say.
    pub fn from_env() -> Chosen {
        let read = |name: &str| std::env::var(name).ok();
        Chosen::with_overrides(
            read("EMBER_MODE").map(|name| Mode::from_env_value(&name)),
            read("EMBER_COLOURS").map(|name| Colours::from_env_value(&name)),
        )
    }

    pub fn with_overrides(mode: Option<Mode>, colours: Option<Colours>) -> Chosen {
        Chosen {
            mode,
            colours,
            ..Chosen::default()
        }
    }

    /// What the scene draws with: the target's settings, the mode and the
    /// colours replaced by an override where one is set. An override pins
    /// its scene, Auto or not.
    pub fn now(&self) -> Settings {
        Settings {
            auto: self.picked.auto && self.mode.is_none(),
            mode: self.mode.unwrap_or(self.picked.mode),
            colours: self.colours.unwrap_or(self.picked.colours),
            ..self.picked
        }
    }

    /// Takes in a set of settings from rox: hello's, or a `settings` line,
    /// which is always the whole set. A key Ember doesn't declare and a
    /// value it can't take are each said in the log once and left alone,
    /// and the setting keeps what it had.
    pub fn take(&mut self, values: &Values) {
        for (key, value) in values {
            let taken = match key.as_str() {
                // Auto leaves the scene it last pinned where it was, as the
                // one it starts on.
                "mode" => match value.as_str() {
                    Some(AUTO) => {
                        self.picked.auto = true;
                        Some(())
                    }
                    other => other.and_then(Mode::from_name).map(|mode| {
                        self.picked.mode = mode;
                        self.picked.auto = false;
                    }),
                },
                "colours" => value
                    .as_str()
                    .and_then(Colours::from_name)
                    .map(|colours| self.picked.colours = colours),
                "wild" => number(value).map(|wild| self.picked.wild = wild),
                "colour_range" => value
                    .as_str()
                    .and_then(ColourRange::from_name)
                    .map(|range| self.picked.range = range),
                "music_clock" => number(value).map(|v| self.picked.music_clock = v),
                "emitter_drift" => number(value).map(|v| self.picked.emitter_drift = v),
                "ground" => value
                    .as_str()
                    .and_then(Ground::from_name)
                    .map(|ground| self.picked.ground = ground),
                "trail_colour" => value
                    .as_str()
                    .and_then(TrailColour::from_name)
                    .map(|trail| self.picked.trail = trail),
                "trail_length" => number(value).map(|trails| self.picked.trails = trails),
                "pulse" => number(value).map(|pulse| self.picked.pulse = pulse),
                // A switch before it was a slider: on is the default amount.
                "sparks" => number(value)
                    .or_else(|| {
                        value
                            .as_bool()
                            .map(|on| if on { SPARKS_DEFAULT } else { 0.0 })
                    })
                    .map(|sparks| self.picked.sparks = sparks),
                "camera_drift" => value.as_bool().map(|on| self.picked.drift = on),
                "depth_of_field" => value
                    .as_str()
                    .and_then(DepthOfField::from_name)
                    .map(|depth| self.picked.depth = depth),
                _ => {
                    if self.said.insert(format!("key {key}")) {
                        log::info!(
                            "rox sent a setting Ember doesn't know, {key}, so it's left alone"
                        );
                    }
                    continue;
                }
            };

            if taken.is_none() && self.said.insert(format!("{key}={value}")) {
                log::info!("the {key} setting can't be {value}, so it stays as it was");
            }
        }

        // An override is said once, the first time a setting it hides
        // comes in.
        let hidden = [
            (
                "EMBER_MODE",
                self.mode.is_some() && values.contains_key("mode"),
            ),
            (
                "EMBER_COLOURS",
                self.colours.is_some() && values.contains_key("colours"),
            ),
        ];
        for (name, hides) in hidden {
            if hides && self.said.insert(name.to_string()) {
                log::info!("{name} is set, so it wins over the target's setting");
            }
        }
    }
}

/// A slider's value as rox sends it, held to 0..100. JSON doesn't tell an
/// integer from a float, so either reads.
fn number(value: &serde_json::Value) -> Option<f32> {
    value
        .as_f64()
        .filter(|v| v.is_finite())
        .map(|v| (v as f32).clamp(0.0, 100.0))
}

impl Drive {
    /// The drive as Calm to Wild has it move the scene, by `response` from
    /// [`Settings::response`]. A level or a jet's energy is raised to the
    /// power `1 / response`, so Wild lifts a quiet passage towards loud and
    /// Calm sinks it, and silence and full stay where they are. A pulse is
    /// scaled, so Calm makes a kick's flare smaller and lets a soft hit
    /// under the flare's threshold, and Wild makes a soft hit flare too.
    pub fn shaped(&self, response: f32) -> Drive {
        if response == 1.0 || !response.is_finite() || response <= 0.0 {
            return *self;
        }

        let curve = |v: f32| v.clamp(0.0, 1.0).powf(1.0 / response);
        let pulse = |v: f32| (v * response).clamp(0.0, 1.0);

        let mut drive = Drive {
            low: curve(self.low),
            mid: curve(self.mid),
            high: curve(self.high),
            level: curve(self.level),
            pulse: pulse(self.pulse),
            high_pulse: pulse(self.high_pulse),
            ..*self
        };
        if let Some(jets) = &mut drive.jets {
            for energy in &mut jets.energy[..jets.count] {
                *energy = curve(*energy);
            }
        }
        drive
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drive::Jets;

    fn values(json: &str) -> Values {
        serde_json::from_str(json).expect("a settings object")
    }

    #[test]
    fn a_whole_set_reaches_every_setting() {
        let mut chosen = Chosen::default();
        chosen.take(&values(
            r#"{"mode":"ink","colours":"own","colour_range":"wide","ground":"dark","wild":80.0,"music_clock":0,"trail_colour":"band","trail_length":20,"pulse":0,"sparks":70,"emitter_drift":60,"camera_drift":false,"depth_of_field":"strong"}"#,
        ));

        assert_eq!(
            chosen.now(),
            Settings {
                auto: false,
                mode: Mode::Ink,
                colours: Colours::Own,
                range: ColourRange::Wide,
                ground: Ground::Dark,
                wild: 80.0,
                music_clock: 0.0,
                trail: TrailColour::Band,
                trails: 20.0,
                pulse: 0.0,
                sparks: 70.0,
                emitter_drift: 60.0,
                drift: false,
                depth: DepthOfField::Strong,
            }
        );
    }

    #[test]
    fn auto_keeps_the_scene_it_was_pinned_to_and_a_scene_pins_it() {
        let mut chosen = Chosen::default();
        assert!(chosen.now().auto, "Auto is the default");

        chosen.take(&values(r#"{"mode":"nebula"}"#));
        assert_eq!(
            (chosen.now().auto, chosen.now().mode),
            (false, Mode::Nebula)
        );

        chosen.take(&values(r#"{"mode":"auto"}"#));
        assert_eq!((chosen.now().auto, chosen.now().mode), (true, Mode::Nebula));

        // A scene the nebula replaced, saved before it, draws the nebula.
        for retired in ["loom", "fibres", "blasts"] {
            let mut chosen = Chosen::default();
            chosen.take(&values(&format!(r#"{{"mode":"{retired}"}}"#)));
            assert_eq!(
                (chosen.now().auto, chosen.now().mode),
                (false, Mode::Nebula)
            );
        }

        // An override pins its scene whatever the target says.
        let mut pinned = Chosen::with_overrides(Some(Mode::Ink), None);
        pinned.take(&values(r#"{"mode":"auto"}"#));
        assert_eq!((pinned.now().auto, pinned.now().mode), (false, Mode::Ink));
    }

    #[test]
    fn an_unknown_key_and_a_bad_value_are_left_alone() {
        let mut chosen = Chosen::default();
        chosen.take(&values(r#"{"mode":"row","sparkle":true}"#));
        chosen.take(&values(r#"{"mode":"plaid","colours":3,"wild":"loud"}"#));

        let now = chosen.now();
        assert_eq!(
            (now.mode, now.colours, now.wild),
            (Mode::Row, Colours::Cover, WILD)
        );
        assert!(chosen.said.contains("key sparkle"));
    }

    #[test]
    fn the_manifest_offers_every_scene_and_only_those() {
        // A scene missing from the Scene setting can't be picked in rox, and
        // a choice Ember doesn't know would draw the jets.
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../renderer.json")).expect("renderer.json");
        let settings = &manifest["capabilities"]["renderer"]["settings"];
        let scene = settings
            .as_array()
            .and_then(|all| all.iter().find(|s| s["key"] == "mode"))
            .expect("a mode setting");
        let offered: Vec<&str> = scene["choices"]
            .as_array()
            .expect("choices")
            .iter()
            .filter_map(|c| c["value"].as_str())
            .collect();
        assert_eq!(offered[0], AUTO);
        assert_eq!(offered[1..], Mode::ALL.map(Mode::name));

        let mut chosen = Chosen::default();
        chosen.take(&values(r#"{"mode":"rings"}"#));
        assert_eq!(chosen.now().mode, Mode::Rings);
    }

    #[test]
    fn the_manifests_defaults_are_the_settings_defaults() {
        // Every setting the manifest declares is one Ember reads, and its
        // default is the one Ember starts with before hello says otherwise.
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../renderer.json")).expect("renderer.json");
        let declared = manifest["capabilities"]["renderer"]["settings"]
            .as_array()
            .expect("settings");
        let defaults: Values = declared
            .iter()
            .map(|s| {
                let key = s["key"].as_str().expect("a key").to_string();
                (key, s["default"].clone())
            })
            .collect();

        let mut chosen = Chosen::default();
        chosen.take(&defaults);
        assert_eq!(chosen.now(), Settings::default());
        assert!(chosen.said.is_empty(), "{:?}", chosen.said);
        // rox takes up to 32. Fourteen is already a list that's searched
        // rather than read through: past it, the list wants grouping or two
        // settings should become one.
        assert!(declared.len() <= 14, "a list past fourteen wants grouping");
    }

    #[test]
    fn the_middle_of_each_slider_is_ember_as_it_was() {
        let middle = Settings::default();
        assert_eq!(middle.persistence(), 1.0);
        assert_eq!(middle.beat(), 1.0);

        let ends = |trails, pulse| Settings {
            trails,
            pulse,
            ..Settings::default()
        };
        assert!((ends(0.0, 0.0).persistence() - 0.5).abs() < 1e-6);
        assert!((ends(100.0, 100.0).persistence() - 2.0).abs() < 1e-6);
        assert_eq!(ends(0.0, 0.0).beat(), 0.0);
        assert_eq!(ends(100.0, 100.0).beat(), 2.0);
    }

    #[test]
    fn an_override_wins_over_the_target() {
        let mut chosen = Chosen::with_overrides(Some(Mode::Head), None);
        chosen.take(&values(r#"{"mode":"ribbons","colours":"palette"}"#));

        assert_eq!(chosen.now().mode, Mode::Head);
        assert_eq!(chosen.now().colours, Colours::Palette);
    }

    #[test]
    fn wild_runs_from_half_to_double() {
        let at = |wild| {
            Settings {
                wild,
                ..Settings::default()
            }
            .response()
        };
        assert_eq!(at(WILD), 1.0);
        assert!((at(0.0) - 0.5).abs() < 1e-6);
        assert!((at(100.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn the_middle_leaves_the_drive_as_it_is_and_the_ends_move_it() {
        let drive = Drive {
            low: 0.25,
            level: 0.5,
            pulse: 0.4,
            jets: Some(Jets {
                count: 2,
                energy: [0.25, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                ..Jets::default()
            }),
            ..Drive::default()
        };
        assert_eq!(drive.shaped(1.0), drive);

        let wild = drive.shaped(2.0);
        assert!((wild.low - 0.5).abs() < 1e-6, "{wild:?}");
        assert!((wild.pulse - 0.8).abs() < 1e-6);
        assert_eq!(wild.jets.unwrap().energy[1], 1.0);

        let calm = drive.shaped(0.5);
        assert!((calm.low - 0.0625).abs() < 1e-6, "{calm:?}");
        assert!((calm.pulse - 0.2).abs() < 1e-6);
        assert_eq!(calm.mid, 0.0);
    }

    #[test]
    fn the_manifests_version_is_the_crates() {
        // rox shows the manifest's version on the card and a release is
        // tagged with the crate's, so the two can't drift apart.
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../renderer.json")).expect("renderer.json");
        assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
    }
}
