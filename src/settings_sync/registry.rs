//! Every setting the app and its crates declare, each with whether it follows the user to their other Macs (E113).

use ide_core::settings::{Declared, Sharing};

/// The settings of each crate and of the app, as their declarations say.
const SETTINGS: &[&[Declared]] = &[
    ide_core::settings::keys::SETTINGS,
    ide_browser::SETTINGS,
    ide_mcp::settings::SETTINGS,
    ide_ui_agent::own_agent::SETTINGS,
    crate::agent_tab::SETTINGS,
    crate::agent_accounts::SETTINGS,
    crate::companion::SETTINGS,
    ide_ui_git::SETTINGS,
    ide_ui_lsp::SETTINGS,
    ide_ui_lsp::keys::SETTINGS,
    ide_ui_editor::keys::SETTINGS,
    ide_ui_editor::rewrite::source::SETTINGS,
    ide_terminal_config::keys::SETTINGS,
    ide_ui_settings::keys::SETTINGS,
    #[cfg(feature = "dictation")]
    crate::dictation::SETTINGS,
    &[
        ide_ui_common::ui_size::INTERFACE_FONT_SIZE.declared(),
        super::ENABLED.declared(),
        super::FOLDER.declared(),
        crate::ci_panel::CI_HOSTS.declared(),
        crate::ci_panel::CI_OAUTH_CLIENTS.declared(),
        crate::editor::predict::model::PROVIDER.declared(),
        crate::editor::predict::model::OFF_FOR.declared(),
        crate::editor::predict::model::EXCLUDE.declared(),
        crate::editor::predict::model::OLLAMA.declared(),
        crate::editor::predict::model::LM_STUDIO.declared(),
        crate::editor::predict::model::CONSENT.declared(),
        crate::editor::predict::model::UNCHECKED.declared(),
        crate::leitstand::DEFAULTS.declared(),
    ],
];

pub(super) fn all() -> impl Iterator<Item = Declared> {
    SETTINGS.iter().flat_map(|settings| settings.iter().copied())
}

/// Whether the setting `name` follows the user to their other Macs, as its declaration says; a name nothing declares
/// stays on this Mac.
pub(super) fn is_shared(name: &str) -> bool {
    all().any(|setting| setting.name == name && setting.sync == Sharing::Shared)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// The settings that follow the user to their other Macs, as docs/phase-12.md lists them.
    const SHARED: &[&str] = &[
        "agentEffort",
        "agentModel",
        "agentPrices",
        "agentsOffered",
        "appTools",
        "appToolsBrowser",
        "appToolsCode",
        "appToolsRunning",
        "appearance",
        "autoSave",
        "blameAtLineEnd",
        "bracketColors",
        "chatFontSize",
        "checker",
        "ciHosts",
        "ciOAuthClients",
        "codeLens",
        "commitMessageModel",
        "diagnosticsAtLineEnd",
        #[cfg(feature = "dictation")]
        "dictation",
        #[cfg(feature = "dictation")]
        "dictationWithFn",
        "diffTwoColumns",
        "editPrediction",
        "editPredictionExclude",
        "editPredictionOffFor",
        "emmet",
        "eslintFixOnSave",
        "extensionLanguages",
        "extensionServerChoice",
        "fontSize",
        "formatOnSave",
        "formatter",
        "goBuildTags",
        "hiddenSidebarPanels",
        "inlayHints",
        "inlayHintsOffFor",
        "interfaceFontSize",
        "markdownPreviewBeside",
        "minimap",
        "optionAsMeta",
        "phpServer",
        "previewTabs",
        "renameOnDoubleClick",
        "reopenProjects",
        "rewriteModel",
        "searchEngine",
        "showIgnoredFiles",
        "showWhitespace",
        "stickyScrollLines",
        "terminalBlocks",
        "terminalCopyOnSelect",
        "terminalCursor",
        "terminalCursorBlink",
        "terminalFont",
        "terminalHighlighting",
        "terminalInputField",
        "terminalInputVim",
        "terminalLigatures",
        "terminalLineHeight",
        "terminalMenuAsYouType",
        "terminalPasteProtection",
        "terminalScrollback",
        "terminalSuggestions",
        "terminalUnderlineErrors",
        "theme",
        "vimClipboard",
        "vimMode",
        "wrapLines",
    ];

    /// The settings that stay on each Mac: paths, local addresses, consents and reminders.
    const PER_MAC: &[&str] = &[
        "agentAccounts",
        "agentAccountsSwitch",
        "agentAccountsWaiting",
        "agentAllowedFolders",
        "agentEndpoints",
        "agentRules",
        "appToolsOutside",
        "claudeAccount",
        "claudeAccounts",
        "codexAccount",
        "codexAccounts",
        "commitMessageConsent",
        "companionsDeclined",
        #[cfg(feature = "dictation")]
        "dictationLowspeakOffered",
        "editPredictionConsent",
        "editPredictionLmStudio",
        "editPredictionOllama",
        "editPredictionUnchecked",
        "extensionServers",
        "factoryDefaults",
        "installToolsOnOpen",
        "iphoneAccess",
        "iphoneCompanion",
        "languageServers",
        "rewriteConsent",
        "settingsSync",
        "settingsSyncFolder",
        "toolLicenses",
        "transparency",
        "verboseLog",
    ];

    fn names(sync: Sharing) -> BTreeSet<&'static str> {
        all()
            .filter(|setting| setting.sync == sync)
            .map(|setting| setting.name)
            .collect()
    }

    #[test]
    fn every_setting_is_declared_once() {
        let declared: Vec<&str> = all().map(|setting| setting.name).collect();
        let unique: BTreeSet<&str> = declared.iter().copied().collect();
        assert_eq!(unique.len(), declared.len(), "a name declared twice: {declared:?}");
        assert!(declared.iter().all(|name| !name.is_empty() && !name.contains(' ')));
    }

    #[test]
    fn the_synced_settings_are_those_of_e113() {
        assert_eq!(names(Sharing::Shared), SHARED.iter().copied().collect());
        assert_eq!(names(Sharing::PerMac), PER_MAC.iter().copied().collect());
    }

    #[test]
    fn the_sync_asks_the_declarations() {
        assert!(is_shared("fontSize"));
        assert!(is_shared("agentModel"));
        assert!(!is_shared("agentEndpoints"));
        assert!(!is_shared("settingsSync"));
        assert!(!is_shared("openProjects"), "an entry of the state file is no setting");
        assert!(!is_shared("unknownSetting"));
    }
}
