//! The settings of formatting and of what language servers show in the user's settings file.

use std::collections::BTreeMap;

use ide_core::settings::{Declared, Key, Sharing};
pub use ide_lsp::keys::{CHECKER, EMMET, FORMATTER, GO_BUILD_TAGS, PHP_SERVER};

/// The settings this module declares, for the app's registry of every setting.
pub const SETTINGS: &[Declared] = &[
    FORMAT_ON_SAVE.declared(),
    FORMATTER.declared(),
    CHECKER.declared(),
    PHP_SERVER.declared(),
    GO_BUILD_TAGS.declared(),
    EMMET.declared(),
    ESLINT_FIX_ON_SAVE.declared(),
    INLAY_HINTS.declared(),
    INLAY_HINTS_OFF.declared(),
    CODE_LENS.declared(),
    INSTALL_ON_OPEN.declared(),
    TOOL_LICENSES.declared(),
    EXTENSION_SERVERS.declared(),
    EXTENSION_SERVER_CHOICE.declared(),
    EXTENSION_LANGUAGES.declared(),
];

/// Formats a file with its language server when ⌘S saves it.
pub const FORMAT_ON_SAVE: Key<bool> = Key::project("formatOnSave", Sharing::Shared, || false);

/// Whether ⌘S runs ESLint's fixes before formatting.
pub const ESLINT_FIX_ON_SAVE: Key<bool> = Key::user("eslintFixOnSave", Sharing::Shared, || false);

/// Shows the language server's inlay hints, such as inferred types and parameter names, in editors.
pub const INLAY_HINTS: Key<bool> = Key::user("inlayHints", Sharing::Shared, || true);

/// The languages, by name, whose editors leave inlay hints out although they are on.
pub const INLAY_HINTS_OFF: Key<Vec<String>> = Key::user("inlayHintsOffFor", Sharing::Shared, Vec::new);

/// Shows the language server's code lenses, such as a definition's references, above their lines.
pub const CODE_LENS: Key<bool> = Key::user("codeLens", Sharing::Shared, || true);

/// Whether opening a file of a trusted folder installs the server, checkers and formatters its language lacks without
/// asking.
pub const INSTALL_ON_OPEN: Key<bool> = Key::user("installToolsOnOpen", Sharing::PerMac, || true);

/// The licenses of tools the user accepted, as `ide_lsp::Tool::consent` names them.
pub const TOOL_LICENSES: Key<Vec<String>> = Key::user("toolLicenses", Sharing::PerMac, Vec::new);

/// What the servers of extensions are told, by the server's id: an object with `binary`, `initialization_options` and
/// `settings`, as the extension asks for it.
pub const EXTENSION_SERVERS: Key<BTreeMap<String, serde_json::Value>> =
    Key::user("extensionServers", Sharing::PerMac, BTreeMap::new);

/// The servers of extensions a language uses, the main one first, by the language's name; a language not listed uses all
/// its extensions bring, or the usual one of those that replace each other.
pub const EXTENSION_SERVER_CHOICE: Key<BTreeMap<String, Vec<String>>> =
    Key::user("extensionServerChoice", Sharing::Shared, BTreeMap::new);

/// The languages of extensions that take their files from the built-in ones, by name.
pub const EXTENSION_LANGUAGES: Key<Vec<String>> = Key::user("extensionLanguages", Sharing::Shared, Vec::new);

#[cfg(test)]
mod tests {
    use ide_core::settings::Settings;

    use super::*;

    #[test]
    fn a_project_sets_its_own_go_build_tags_in_its_settings_file() {
        let dir = ide_core::testing::scratch("go-build-tags");
        let root = dir.join("project");
        let file = Settings::project_file(&root);
        assert_eq!(file, root.join(&ide_core::identity().project_dir).join("settings.json"));
        let settings = Settings::load(dir.join("user.json")).in_project(&root);
        assert_eq!(settings.get(&GO_BUILD_TAGS), "");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"goBuildTags": "withdb,integration"}"#).unwrap();
        let settings = Settings::load(dir.join("user.json")).in_project(&root);
        assert_eq!(settings.get(&GO_BUILD_TAGS), "withdb,integration");
    }
}
