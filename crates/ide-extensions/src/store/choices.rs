//! The versions one app chose, in its own file, which only that app writes.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use ide_core::atomic_write;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::App;
use crate::id::{ExtensionId, Key};

/// An app's choices, one version for each extension.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct Choices {
    /// The app's bundle id.
    #[serde(default)]
    app: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    extensions: BTreeMap<ExtensionId, Choice>,
    /// What a newer version of the app wrote here, which an older one leaves.
    #[serde(flatten)]
    more: Map<String, Value>,
}

/// The version of an extension an app uses.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Choice {
    pub(super) key: Key,
    pub(super) enabled: bool,
    /// As in [`Choices`].
    #[serde(flatten)]
    pub(super) more: Map<String, Value>,
}

impl Choices {
    /// The choices in `file`; none where there is no such file yet.
    pub(super) fn read(file: &Path) -> io::Result<Choices> {
        Ok(atomic_write::read_json(file)?.unwrap_or_default())
    }

    /// Writes them as those of `app`.
    pub(super) fn write(&mut self, file: &Path, app: &App) -> io::Result<()> {
        self.app.clone_from(&app.id);
        self.name.clone_from(&app.name);
        atomic_write::write_json(file, self)
    }

    /// The app they are of.
    pub(super) fn app(&self) -> App {
        App {
            id: self.app.clone(),
            name: self.name.clone(),
        }
    }

    pub(super) fn all(&self) -> impl Iterator<Item = &Choice> {
        self.extensions.values()
    }

    pub(super) fn of(&self, id: &ExtensionId) -> Option<&Choice> {
        self.extensions.get(id)
    }

    /// Chooses `key`, switched as `enabled` says, else as the version before was, and on where there was none.
    pub(super) fn set(&mut self, key: Key, enabled: Option<bool>) {
        let before = self.extensions.remove(&key.id);
        let enabled = enabled.unwrap_or_else(|| before.as_ref().is_none_or(|choice| choice.enabled));
        let more = before.map(|choice| choice.more).unwrap_or_default();
        self.extensions.insert(key.id.clone(), Choice { key, enabled, more });
    }

    pub(super) fn forget(&mut self, id: &ExtensionId) {
        self.extensions.remove(id);
    }
}
