use std::collections::HashSet;

use crate::drive::Drive;
use crate::fields::N;
use crate::gpu::Class;
use crate::mode::Mode;
use crate::sim::Sim;
use crate::theme::{ColourRange, Colours, Ground, Theme, TrailColour};
use crate::wire::Values;

pub const WILD: f32 = 50.0;

pub const TRAILS: f32 = 50.0;
pub const PULSE: f32 = 50.0;

pub const SPARKS: f32 = 50.0;
pub const SPARKS_DEFAULT: f32 = 30.0;

pub const MUSIC_CLOCK: f32 = 90.0;

pub const EMITTER_DRIFT: f32 = 20.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DepthOfField {
    Off,

    #[default]
    Soft,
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

    pub fn strength(self) -> f32 {
        match self {
            DepthOfField::Off => 0.0,
            DepthOfField::Soft => 1.0,
            DepthOfField::Strong => 1.8,
        }
    }
}

/// How fine the simulation's grid is. The cost of a step follows the cube of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Detail {
    #[default]
    Auto,
    High,
    Medium,
    Low,
}

impl Detail {
    pub const ALL: [Detail; 4] = [Detail::Auto, Detail::High, Detail::Medium, Detail::Low];

    pub fn name(self) -> &'static str {
        match self {
            Detail::Auto => "auto",
            Detail::High => "high",
            Detail::Medium => "medium",
            Detail::Low => "low",
        }
    }

    pub fn from_name(name: &str) -> Option<Detail> {
        Detail::ALL.into_iter().find(|d| d.name() == name)
    }

    /// The grid's cells a side. Auto takes the full grid on a discrete card, the middle one on
    /// Apple silicon and the smallest on anything else. An M1 Pro draws Jets at 1792x848 at 24
    /// frames a second with 160 cells, 36 with 128 and 47 with 96.
    pub fn cells(self, class: Class) -> u32 {
        match (self, class) {
            (Detail::High, _) | (Detail::Auto, Class::Discrete) => N,
            (Detail::Medium, _) | (Detail::Auto, Class::AppleSilicon) => 128,
            (Detail::Low, _) | (Detail::Auto, Class::Other) => 96,
        }
    }
}

pub const AUTO: &str = "auto";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Wild {
    #[default]
    Music,
    Pinned(f32),
}

impl Wild {
    pub const MUSIC: &str = "music";

    pub const PINS: [(&str, f32); 3] = [("calm", 15.0), ("even", WILD), ("wild", 85.0)];

    /// A number still pins it, as the slider this setting was saved, and the preview's `--set`, send.
    pub fn from_value(value: &serde_json::Value) -> Option<Wild> {
        if let Some(wild) = number(value) {
            return Some(Wild::Pinned(wild));
        }
        let name = value.as_str()?;
        if name == Wild::MUSIC {
            return Some(Wild::Music);
        }
        Wild::PINS
            .iter()
            .find(|(pin, _)| *pin == name)
            .map(|&(_, wild)| Wild::Pinned(wild))
    }

    pub fn value(self) -> serde_json::Value {
        match self {
            Wild::Music => Wild::MUSIC.into(),
            Wild::Pinned(wild) => match Wild::PINS.iter().find(|(_, at)| *at == wild) {
                Some((pin, _)) => (*pin).into(),
                None => f64::from(wild).into(),
            },
        }
    }

    pub fn or(self, heard: f32) -> f32 {
        match self {
            Wild::Music => heard,
            Wild::Pinned(wild) => wild,
        }
    }
}

pub fn response(wild: f32) -> f32 {
    2f32.powf((wild.clamp(0.0, 100.0) - WILD) / WILD)
}

pub fn sensitivity(wild: f32) -> f32 {
    wild.clamp(0.0, 100.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub auto: bool,
    pub mode: Mode,
    pub colours: Colours,
    pub range: ColourRange,
    pub ground: Ground,
    pub wild: Wild,
    pub music_clock: f32,
    pub trail: TrailColour,
    pub trails: f32,
    pub pulse: f32,
    pub sparks: f32,
    pub emitter_drift: f32,
    pub drift: bool,
    /// The camera's drift runs at the simulation's pace, so it slows with the music and stops with it.
    pub camera_follows: bool,
    pub depth: DepthOfField,
    /// Read once, at the start: the fields, the sim and the draw are all built to it.
    pub detail: Detail,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            auto: true,
            mode: Mode::Jets,
            colours: Colours::Cover,
            range: ColourRange::Faithful,
            ground: Ground::Theme,
            wild: Wild::Music,
            music_clock: MUSIC_CLOCK,
            trail: TrailColour::Note,
            trails: TRAILS,
            pulse: PULSE,
            sparks: SPARKS_DEFAULT,
            emitter_drift: EMITTER_DRIFT,
            drift: true,
            camera_follows: true,
            depth: DepthOfField::Soft,
            detail: Detail::Auto,
        }
    }
}

impl Settings {
    pub fn persistence(&self) -> f32 {
        2f32.powf((self.trails.clamp(0.0, 100.0) - TRAILS) / TRAILS)
    }

    pub fn beat(&self) -> f32 {
        self.pulse.clamp(0.0, 100.0) / PULSE
    }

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

    pub fn describe(&self) -> String {
        format!(
            "mode {}, colours from {} {}, ground {}, calm to wild {}, time follows music {:.0}, trail colour by {}, trail length {:.0}, beat pulse {:.0}, sparks {:.0}, emitter drift {:.0}, camera drift {}{}, depth of field {}, detail {}",
            if self.auto { "auto" } else { self.mode.name() },
            self.colours.name(),
            self.range.name(),
            self.ground.name(),
            match self.wild {
                Wild::Music => "following the music".to_string(),
                Wild::Pinned(wild) => format!("{wild:.0}"),
            },
            self.music_clock,
            self.trail.name(),
            self.trails,
            self.pulse,
            self.sparks,
            self.emitter_drift,
            if self.drift { "on" } else { "off" },
            if self.camera_follows {
                " following the music"
            } else {
                ""
            },
            self.depth.name(),
            self.detail.name()
        )
    }
}

#[derive(Debug, Default)]
pub struct Chosen {
    picked: Settings,
    mode: Option<Mode>,
    colours: Option<Colours>,
    said: HashSet<String>,
}

impl Chosen {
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

    pub fn now(&self) -> Settings {
        Settings {
            auto: self.picked.auto && self.mode.is_none(),
            mode: self.mode.unwrap_or(self.picked.mode),
            colours: self.colours.unwrap_or(self.picked.colours),
            ..self.picked
        }
    }

    pub fn take(&mut self, values: &Values) {
        for (key, value) in values {
            let taken = match key.as_str() {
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
                "wild" => Wild::from_value(value).map(|wild| self.picked.wild = wild),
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

                "sparks" => number(value)
                    .or_else(|| {
                        value
                            .as_bool()
                            .map(|on| if on { SPARKS_DEFAULT } else { 0.0 })
                    })
                    .map(|sparks| self.picked.sparks = sparks),
                "camera_drift" => value.as_bool().map(|on| self.picked.drift = on),
                "camera_follows" => value.as_bool().map(|on| self.picked.camera_follows = on),
                "depth_of_field" => value
                    .as_str()
                    .and_then(DepthOfField::from_name)
                    .map(|depth| self.picked.depth = depth),
                "detail" => value
                    .as_str()
                    .and_then(Detail::from_name)
                    .map(|detail| self.picked.detail = detail),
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

fn number(value: &serde_json::Value) -> Option<f32> {
    value
        .as_f64()
        .filter(|v| v.is_finite())
        .map(|v| (v as f32).clamp(0.0, 100.0))
}

impl Drive {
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
            r#"{"mode":"ink","colours":"own","colour_range":"wide","ground":"dark","wild":"calm","music_clock":0,"trail_colour":"band","trail_length":20,"pulse":0,"sparks":70,"emitter_drift":60,"camera_drift":false,"camera_follows":true,"depth_of_field":"strong","detail":"medium"}"#,
        ));

        assert_eq!(
            chosen.now(),
            Settings {
                auto: false,
                mode: Mode::Ink,
                colours: Colours::Own,
                range: ColourRange::Wide,
                ground: Ground::Dark,
                wild: Wild::Pinned(15.0),
                music_clock: 0.0,
                trail: TrailColour::Band,
                trails: 20.0,
                pulse: 0.0,
                sparks: 70.0,
                emitter_drift: 60.0,
                drift: false,
                camera_follows: true,
                depth: DepthOfField::Strong,
                detail: Detail::Medium,
            }
        );
    }

    #[test]
    fn auto_keeps_the_scene_it_was_pinned_to_and_a_scene_pins_it() {
        let mut chosen = Chosen::default();
        assert!(chosen.now().auto, "Auto is the default");

        chosen.take(&values(r#"{"mode":"fission"}"#));
        assert_eq!(
            (chosen.now().auto, chosen.now().mode),
            (false, Mode::Fission)
        );

        chosen.take(&values(r#"{"mode":"auto"}"#));
        assert_eq!(
            (chosen.now().auto, chosen.now().mode),
            (true, Mode::Fission)
        );

        for retired in ["loom", "fibres", "blasts"] {
            let mut chosen = Chosen::default();
            chosen.take(&values(&format!(r#"{{"mode":"{retired}"}}"#)));
            assert_eq!(
                (chosen.now().auto, chosen.now().mode),
                (false, Mode::Fission)
            );
        }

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
            (Mode::Row, Colours::Cover, Wild::Music)
        );
        assert!(chosen.said.contains("key sparkle"));
    }

    #[test]
    fn the_manifest_offers_every_scene_and_only_those() {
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
    fn auto_goes_by_the_graphics() {
        assert_eq!(Detail::Auto.cells(Class::Discrete), N);
        assert_eq!(Detail::Auto.cells(Class::AppleSilicon), 128);
        assert_eq!(Detail::Auto.cells(Class::Other), 96);

        // A level picked by hand holds whatever the graphics are.
        assert_eq!(Detail::High.cells(Class::Other), N);
        assert_eq!(Detail::Low.cells(Class::Discrete), 96);
    }

    #[test]
    fn the_manifests_defaults_are_the_settings_defaults() {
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

        assert!(declared.len() <= 15, "a list past fifteen wants grouping");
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
        assert_eq!(response(WILD), 1.0);
        assert!((response(0.0) - 0.5).abs() < 1e-6);
        assert!((response(100.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn calm_to_wild_follows_the_music_unless_pinned() {
        let mut chosen = Chosen::default();
        assert_eq!(chosen.now().wild, Wild::Music);
        assert_eq!(chosen.now().wild.or(72.0), 72.0);

        for (name, wild) in Wild::PINS {
            chosen.take(&values(&format!(r#"{{"wild":"{name}"}}"#)));
            assert_eq!(chosen.now().wild, Wild::Pinned(wild));
            assert_eq!(chosen.now().wild.or(72.0), wild);
            assert_eq!(chosen.now().wild.value(), name);
        }

        chosen.take(&values(r#"{"wild":"music"}"#));
        assert_eq!(chosen.now().wild, Wild::Music);

        chosen.take(&values(r#"{"wild":64}"#));
        assert_eq!(chosen.now().wild, Wild::Pinned(64.0));
        assert_eq!(chosen.now().wild.value(), 64.0);

        chosen.take(&values(r#"{"wild":"loud"}"#));
        assert_eq!(chosen.now().wild, Wild::Pinned(64.0));
    }

    #[test]
    fn the_manifest_offers_every_wild_choice_and_follows_the_music_first() {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../renderer.json")).expect("renderer.json");
        let wild = manifest["capabilities"]["renderer"]["settings"]
            .as_array()
            .and_then(|all| all.iter().find(|s| s["key"] == "wild"))
            .expect("a wild setting");
        let offered: Vec<&str> = wild["choices"]
            .as_array()
            .expect("choices")
            .iter()
            .filter_map(|c| c["value"].as_str())
            .collect();
        let mut want = vec![Wild::MUSIC];
        want.extend(Wild::PINS.map(|(name, _)| name));
        assert_eq!(offered, want);
        assert_eq!(wild["default"], Wild::MUSIC);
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
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../renderer.json")).expect("renderer.json");
        assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
    }
}
