//! What the app, or a server without one, leaves beside the program, so that it knows how to act while nobody listens
//! or the app is gone.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::catalog::Offered;

const FILE: &str = "place.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// The app's bundle; the program offers nothing once it is gone. Empty where a server serves without an app.
    pub app: PathBuf,
    pub bundle_id: String,
    /// The agents outside the app that get no tools though the program may still be registered with them.
    pub off: Vec<String>,
    /// The groups of tools the user left on, for the list while nobody listens.
    pub offered: Offered,
}

impl Place {
    /// The place in `folder`; `None` where the app left none or one this version cannot read.
    pub fn read(folder: &Path) -> Option<Place> {
        let file = folder.join(FILE);
        let bytes = ide_core::diag::unless_missing("the tool server's place", &file, std::fs::read(&file))?;
        serde_json::from_slice(&bytes)
            .inspect_err(|error| ide_core::diag::report("the tool server's place", error))
            .ok()
    }

    pub fn write(&self, folder: &Path) -> io::Result<()> {
        ide_core::atomic_write::write_cache(&folder.join(FILE), &serde_json::to_vec(self)?)
    }

    /// Whether `client`, an agent outside the app or none for one of its threads, gets tools at all.
    pub fn serves(&self, client: Option<&str>) -> bool {
        (self.app.as_os_str().is_empty() || self.app.is_dir())
            && client.is_none_or(|client| self.off.iter().all(|off| off != client))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_served_once_the_app_is_gone_and_nobody_switched_off() {
        let folder = ide_core::testing::scratch("mcp-place");
        let mut place = Place {
            app: folder.to_path_buf(),
            bundle_id: "id".into(),
            off: vec!["opencode".into()],
            offered: Offered {
                code: true,
                browser: false,
                running: true,
                mac: false,
            },
        };
        place.write(&folder).unwrap();
        assert_eq!(Place::read(&folder).as_ref(), Some(&place));
        assert!(place.serves(None) && place.serves(Some("claude")));
        assert!(!place.serves(Some("opencode")));
        place.app = folder.join("gone");
        assert!(!place.serves(None));
        assert!(Place::default().serves(None), "a server without an app");
        assert_eq!(Place::read(&folder.join("gone")), None);
    }
}
