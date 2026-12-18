//! What Ember keeps between runs: where the user left the camera in each view, and the
//! tempo it heard in the playing track.
//!
//! It lives in rox's cache folder for the renderer (`ROX_CACHE_DIR`), the one folder a
//! sandboxed renderer may write, one file of each a host so a panel and the backdrop keep
//! their own. Without that folder nothing is kept. A file that's missing or doesn't parse
//! reads as nothing kept.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::camera::Pose;
use crate::mode::View;
use crate::wire::Host;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub views: BTreeMap<String, Pose>,
}

impl Kept {
    pub fn from_poses(poses: &[(View, Pose)]) -> Kept {
        Kept {
            views: poses
                .iter()
                .map(|&(view, pose)| (view.name().to_string(), pose))
                .collect(),
        }
    }

    pub fn poses(&self) -> Vec<(View, Pose)> {
        View::ALL
            .into_iter()
            .filter_map(|view| self.views.get(view.name()).map(|&pose| (view, pose)))
            .collect()
    }
}

pub fn path(host: Host) -> Option<PathBuf> {
    let dir = std::env::var_os("ROX_CACHE_DIR").filter(|dir| !dir.is_empty())?;
    Some(Path::new(&dir).join(format!("camera-{}.json", host.name())))
}

pub fn load(path: &Path) -> Kept {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Kept::default();
    };
    serde_json::from_str(&text).unwrap_or_else(|why| {
        log::info!(
            "{} doesn't parse ({why}), so the camera starts fresh",
            path.display()
        );
        Kept::default()
    })
}

pub fn save(path: &Path, kept: &Kept) -> Result<(), String> {
    write(path, kept)
}

/// Written beside the file and renamed over it, so a renderer stopped mid-write leaves the old one.
fn write<T: Serialize>(path: &Path, kept: &T) -> Result<(), String> {
    let text = serde_json::to_string(kept).map_err(|e| e.to_string())?;
    let beside = path.with_extension("json.new");
    std::fs::write(&beside, text).map_err(|e| format!("writing {}: {e}", beside.display()))?;
    std::fs::rename(&beside, path).map_err(|e| format!("renaming to {}: {e}", path.display()))
}

/// Seconds a track may sit either side of where the clock puts it and still be the same one.
const SLACK: f32 = 3.0;

/// The tempo Ember heard and where the track was then. rox starts a renderer again when its
/// panel moves to another window, and an estimate from a different stretch of a track can
/// land an octave away, which moves everything that follows the tempo.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Heard {
    pub bpm: f32,
    /// Seconds into the track.
    pub position: f32,
    /// Seconds since the Unix epoch.
    pub at: f64,
}

impl Heard {
    /// Ember is told no track's name. The track is the same one when it's no further on
    /// than the time since allows, and no further back than where it was: it may have
    /// been paused.
    pub fn same_track(&self, position: f32, now: f64) -> bool {
        let since = (now - self.at) as f32;
        let moved = position - self.position;

        self.bpm.is_finite()
            && self.bpm > 0.0
            && since >= 0.0
            && (-SLACK..=since + SLACK).contains(&moved)
    }
}

pub fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

pub fn tempo_path(host: Host) -> Option<PathBuf> {
    let dir = std::env::var_os("ROX_CACHE_DIR").filter(|dir| !dir.is_empty())?;
    Some(Path::new(&dir).join(format!("tempo-{}.json", host.name())))
}

pub fn load_tempo(path: &Path) -> Option<Heard> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save_tempo(path: &Path, heard: &Heard) -> Result<(), String> {
    write(path, heard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poses_survive_a_save_and_a_load() {
        let dir = std::env::temp_dir().join(format!("ember-keep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("camera-panel.json");

        let poses = vec![
            (
                View::Front,
                Pose {
                    yaw: 0.4,
                    pitch: -0.2,
                    zoom: 0.8,
                },
            ),
            (View::Near, Pose::default()),
        ];
        save(&path, &Kept::from_poses(&poses)).unwrap();
        assert_eq!(load(&path).poses(), poses);

        std::fs::write(&path, "not json").unwrap();
        assert_eq!(load(&path), Kept::default());
        assert_eq!(load(&dir.join("missing.json")), Kept::default());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_tempo_survives_a_save_and_a_load() {
        let dir = std::env::temp_dir().join(format!("ember-keep-tempo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tempo-panel.json");

        let heard = Heard {
            bpm: 176.4,
            position: 61.5,
            at: 1_800_000_000.25,
        };
        save_tempo(&path, &heard).unwrap();
        assert_eq!(load_tempo(&path), Some(heard));

        std::fs::write(&path, "not json").unwrap();
        assert_eq!(load_tempo(&path), None);
        assert_eq!(load_tempo(&dir.join("missing.json")), None);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_kept_tempo_is_for_the_track_that_was_playing() {
        let heard = Heard {
            bpm: 176.0,
            position: 60.0,
            at: 1000.0,
        };

        // Played straight through, paused for part of it, and paused the whole time.
        assert!(heard.same_track(70.0, 1010.0));
        assert!(heard.same_track(64.0, 1010.0));
        assert!(heard.same_track(60.0, 1300.0));

        // Further on than ten seconds allow, back at a start, and a clock that went backwards.
        assert!(!heard.same_track(90.0, 1010.0));
        assert!(!heard.same_track(2.0, 1010.0));
        assert!(!heard.same_track(60.0, 990.0));

        let unheard = Heard { bpm: 0.0, ..heard };
        assert!(!unheard.same_track(70.0, 1010.0));
    }

    #[test]
    fn a_view_this_ember_doesnt_know_is_left_out() {
        let kept: Kept =
            serde_json::from_str(r#"{"views":{"front":{"yaw":1.0,"pitch":0.0,"zoom":1.0},"spiral":{"yaw":2.0,"pitch":0.0,"zoom":1.0}}}"#)
                .unwrap();
        let poses = kept.poses();
        assert_eq!(poses.len(), 1);
        assert_eq!(poses[0].0, View::Front);
    }
}
