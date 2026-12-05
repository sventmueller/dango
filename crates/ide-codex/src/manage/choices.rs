//! What Codex offers to choose and switch: permission profiles, apps, experimental features, memories and
//! collaboration modes.

use serde::Deserialize;

/// A permission profile Codex offers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PermissionProfile {
    /// Its id, such as `:workspace`.
    pub id: String,
    /// What it allows.
    #[serde(default)]
    pub description: Option<String>,
    /// Whether the configuration lets it be chosen.
    pub allowed: bool,
}

/// An app (connector) Codex can use.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct App {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What it does.
    #[serde(default)]
    pub description: Option<String>,
    /// Whether the account has connected it.
    #[serde(default)]
    pub is_accessible: bool,
    /// Whether Codex uses it.
    #[serde(default = "yes")]
    pub is_enabled: bool,
    /// The page that connects it.
    #[serde(default)]
    pub install_url: Option<String>,
    /// The plugins that bring it.
    #[serde(default)]
    pub plugin_display_names: Vec<String>,
}

fn yes() -> bool {
    true
}

/// An experimental feature of Codex.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentalFeature {
    /// Its key, which switching it names.
    pub name: String,
    /// `beta`, `underDevelopment`, `stable`, `deprecated` or `removed`.
    pub stage: String,
    /// The name it shows.
    #[serde(default)]
    pub display_name: Option<String>,
    /// What it does.
    #[serde(default)]
    pub description: Option<String>,
    /// What Codex announces about it.
    #[serde(default)]
    pub announcement: Option<String>,
    /// Whether it is on.
    pub enabled: bool,
    /// Whether it is on unless configured otherwise.
    pub default_enabled: bool,
}

/// Where the memories stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct MemoryStatus {
    /// How many threads went into them.
    #[serde(rename = "v2ConsolidatedThreads")]
    pub consolidated_threads: u64,
    /// Whether they are ready for use.
    #[serde(rename = "v2Ready")]
    pub ready: bool,
}

/// A collaboration mode, such as plan.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CollaborationMode {
    /// The name it shows.
    pub name: String,
    /// The mode `turn/start` names, such as `plan`.
    #[serde(default)]
    pub mode: Option<String>,
    /// The model it suggests.
    #[serde(default)]
    pub model: Option<String>,
    /// The reasoning effort it suggests.
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}
