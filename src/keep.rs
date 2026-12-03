//! What Ember keeps between runs: where the user left the camera in each view.
//!
//! It lives in rox's cache folder for the renderer (`ROX_CACHE_DIR`), the one folder a
//! sandboxed renderer may write, one file a host so a panel and the backdrop keep their
//! own. Without that folder nothing is kept. A file that's missing or doesn't parse reads
//! as nothing kept.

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

/// Written beside the file and renamed over it, so a renderer stopped mid-write leaves the old one.
pub fn save(path: &Path, kept: &Kept) -> Result<(), String> {
    let text = serde_json::to_string(kept).map_err(|e| e.to_string())?;
    let beside = path.with_extension("json.new");
    std::fs::write(&beside, text).map_err(|e| format!("writing {}: {e}", beside.display()))?;
    std::fs::rename(&beside, path).map_err(|e| format!("renaming to {}: {e}", path.display()))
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
    fn a_view_this_ember_doesnt_know_is_left_out() {
        let kept: Kept =
            serde_json::from_str(r#"{"views":{"front":{"yaw":1.0,"pitch":0.0,"zoom":1.0},"spiral":{"yaw":2.0,"pitch":0.0,"zoom":1.0}}}"#)
                .unwrap();
        let poses = kept.poses();
        assert_eq!(poses.len(), 1);
        assert_eq!(poses[0].0, View::Front);
    }
}
