//! The settings of formatting and of what language servers show in the user's settings file.

use std::collections::BTreeMap;

use ide_core::settings::{Declared, Key, Sharing};
use ide_lsp::{CheckerChoice, PhpServer};
use ide_project::prettier::FormatterChoice;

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

/// Who formats each language, by `Language::name`; a language not listed follows the project's configuration (E133,
/// E546).
pub const FORMATTER: Key<BTreeMap<String, FormatterChoice>> = Key::project("formatter", Sharing::Shared, BTreeMap::new);

/// Who checks each language, by `Language::name`; a language not listed follows the project's configuration (E546).
pub const CHECKER: Key<BTreeMap<String, CheckerChoice>> = Key::project("checker", Sharing::Shared, BTreeMap::new);

/// Which server serves PHP (E556).
pub const PHP_SERVER: Key<PhpServer> = Key::user("phpServer", Sharing::Shared, || PhpServer::Automatic);

/// The build tags gopls reads Go files with, apart by commas, such as `integration,withdb`; files behind other
/// build constraints get no help from it.
pub const GO_BUILD_TAGS: Key<String> = Key::project("goBuildTags", Sharing::Shared, String::new);

/// Whether Emmet's abbreviations show in completion for HTML, CSS and JSX (E109).
pub const EMMET: Key<bool> = Key::user("emmet", Sharing::Shared, || true);

/// Whether ⌘S runs ESLint's fixes before formatting (E132).
pub const ESLINT_FIX_ON_SAVE: Key<bool> = Key::user("eslintFixOnSave", Sharing::Shared, || false);

/// Shows the language server's inlay hints, such as inferred types and parameter names, in editors (E83).
pub const INLAY_HINTS: Key<bool> = Key::user("inlayHints", Sharing::Shared, || true);

/// The languages, by name, whose editors leave inlay hints out although they are on.
pub const INLAY_HINTS_OFF: Key<Vec<String>> = Key::user("inlayHintsOffFor", Sharing::Shared, Vec::new);

/// Shows the language server's code lenses, such as a definition's references, above their lines (E372).
pub const CODE_LENS: Key<bool> = Key::user("codeLens", Sharing::Shared, || true);

/// Whether opening a file of a trusted folder installs the server, checkers and formatters its language lacks without
/// asking (E545).
pub const INSTALL_ON_OPEN: Key<bool> = Key::user("installToolsOnOpen", Sharing::PerMac, || true);

/// The licenses of tools the user accepted, as `ide_lsp::Tool::consent` names them (E556).
pub const TOOL_LICENSES: Key<Vec<String>> = Key::user("toolLicenses", Sharing::PerMac, Vec::new);

/// What the servers of extensions are told, by the server's id: an object with `binary`, `initialization_options` and
/// `settings`, as the extension asks for it (E549).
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
