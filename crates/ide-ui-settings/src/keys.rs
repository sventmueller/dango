//! The settings of the app's windows and its log in the user's settings file, which the General page writes and the app
//! reads.

use ide_core::settings::{Declared, Key, Sharing};

/// The settings this module declares, for the app's registry of every setting.
pub const SETTINGS: &[Declared] = &[
    REOPEN_PROJECTS.declared(),
    VERBOSE_LOG.declared(),
    PREVIEW_TABS.declared(),
    MARKDOWN_PREVIEW.declared(),
    SHOW_IGNORED_FILES.declared(),
    HIDDEN_PANELS.declared(),
];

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
