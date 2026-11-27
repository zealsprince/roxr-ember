//! The settings a user picks for Ember on each render target, as
//! `plugin.json` declares them under `capabilities.renderer.settings`. rox
//! sends every one in `hello` and again, the whole set, on a `settings` line
//! whenever the user moves one, and each applies on the next step.
//!
//! `EMBER_MODE` and `EMBER_COLOURS` stay as a developer's overrides: set,
//! they win over what the target says, since reaching Ember at all takes
//! listing them in rox's `ROX_PLUGIN_ENV` on purpose.

use std::collections::HashSet;

use crate::drive::Drive;
use crate::mode::Mode;
use crate::theme::Colours;
use crate::wire::Values;

/// Where Calm to Wild sits unless the target says otherwise: the scene as
/// Ember draws it with no setting at all.
pub const WILD: f32 = 50.0;

/// What the target picked, with the defaults the manifest declares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    pub colours: Colours,
    /// Calm to Wild, 0 to 100.
    pub wild: f32,
    /// Whether the camera moves on its own between drags.
    pub drift: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            mode: Mode::Jets,
            colours: Colours::Cover,
            wild: WILD,
            drift: true,
        }
    }
}

impl Settings {
    /// How hard the music moves the scene: 1 at the middle of Calm to
    /// Wild, halving towards Calm and doubling towards Wild.
    pub fn response(&self) -> f32 {
        2f32.powf((self.wild.clamp(0.0, 100.0) - WILD) / WILD)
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
    /// colours replaced by an override where one is set.
    pub fn now(&self) -> Settings {
        Settings {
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
                "mode" => value
                    .as_str()
                    .and_then(Mode::from_name)
                    .map(|mode| self.picked.mode = mode),
                "colours" => value
                    .as_str()
                    .and_then(Colours::from_name)
                    .map(|colours| self.picked.colours = colours),
                "wild" => value
                    .as_f64()
                    .filter(|wild| wild.is_finite())
                    .map(|wild| self.picked.wild = (wild as f32).clamp(0.0, 100.0)),
                "camera_drift" => value.as_bool().map(|on| self.picked.drift = on),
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
            r#"{"mode":"ink","colours":"own","wild":80.0,"camera_drift":false}"#,
        ));

        assert_eq!(
            chosen.now(),
            Settings {
                mode: Mode::Ink,
                colours: Colours::Own,
                wild: 80.0,
                drift: false,
            }
        );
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
            serde_json::from_str(include_str!("../plugin.json")).expect("plugin.json");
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
        assert_eq!(offered, Mode::ALL.map(Mode::name));

        let mut chosen = Chosen::default();
        chosen.take(&values(r#"{"mode":"rings"}"#));
        assert_eq!(chosen.now().mode, Mode::Rings);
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
}
