//! The settings of the app's windows and its log in the user's settings file, which the General page writes and the app
//! reads.

use std::collections::BTreeMap;

use ide_core::settings::{Declared, Key, Sharing};
use serde::{Deserialize, Serialize};

/// The settings this module declares, for the app's registry of every setting.
pub const SETTINGS: &[Declared] = &[
    REOPEN_PROJECTS.declared(),
    VERBOSE_LOG.declared(),
    PREVIEW_TABS.declared(),
    MARKDOWN_PREVIEW.declared(),
    SHOW_IGNORED_FILES.declared(),
    HIDDEN_PANELS.declared(),
    APPEARANCE.declared(),
    RENAME_ON_DOUBLE_CLICK.declared(),
    AGENTS_OFFERED.declared(),
];

/// Whether the app's windows are light or dark.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// As macOS is.
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];
}

/// The appearance of the app's windows.
pub const APPEARANCE: Key<Appearance> = Key::user("appearance", Sharing::Shared, Appearance::default);

/// Whether a double click on a workspace in the sidebar asks for its new name.
pub const RENAME_ON_DOUBLE_CLICK: Key<bool> = Key::user("renameOnDoubleClick", Sharing::Shared, || true);

/// Which agents new tabs offer, by id, where the user departs from what the app offers.
pub const AGENTS_OFFERED: Key<BTreeMap<String, bool>> = Key::user("agentsOffered", Sharing::Shared, BTreeMap::new);

/// Opens the folders that were open when the app quit.
pub const REOPEN_PROJECTS: Key<bool> = Key::user("reopenProjects", Sharing::Shared, || true);

/// Whether `app.log` also records when language servers, agents and other child processes start and end (E355).
pub const VERBOSE_LOG: Key<bool> = Key::user("verboseLog", Sharing::PerMac, || false);

/// Whether a single click opens a file in the window's preview tab, which the next one replaces; off, every file
/// gets a tab of its own (E62).
pub const PREVIEW_TABS: Key<bool> = Key::user("previewTabs", Sharing::Shared, || false);

/// Whether a Markdown file opens with its preview beside it, which closes with its editor.
pub const MARKDOWN_PREVIEW: Key<bool> = Key::user("markdownPreviewBeside", Sharing::Shared, || true);

/// Whether the file tree also lists what Git ignores and what the system hides, marked as such.
pub const SHOW_IGNORED_FILES: Key<bool> = Key::user("showIgnoredFiles", Sharing::Shared, || false);

/// The panels whose symbol the activity bar leaves out, by the app's name for each panel.
pub const HIDDEN_PANELS: Key<Vec<String>> = Key::user("hiddenSidebarPanels", Sharing::Shared, Vec::new);
