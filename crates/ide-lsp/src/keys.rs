//! The user's settings that decide which server serves, checks and formats a language, as both the app and the server
//! read them; the app's registry of settings declares them.

use std::collections::BTreeMap;

use ide_core::settings::{Key, Settings, Sharing};
use ide_project::prettier::FormatterChoice;

use crate::{CheckerChoice, Choices, CustomServer, PhpServer};

/// The language servers the user set up, which take their files from the built-in ones.
pub const LANGUAGE_SERVERS: Key<Vec<CustomServer>> = Key::user("languageServers", Sharing::PerMac, Vec::new);

/// Who formats each language, by `Language::name`; a language not listed follows the project's configuration.
pub const FORMATTER: Key<BTreeMap<String, FormatterChoice>> = Key::project("formatter", Sharing::Shared, BTreeMap::new);

/// Who checks each language, by `Language::name`; a language not listed follows the project's configuration.
pub const CHECKER: Key<BTreeMap<String, CheckerChoice>> = Key::project("checker", Sharing::Shared, BTreeMap::new);

/// Which server serves PHP.
pub const PHP_SERVER: Key<PhpServer> = Key::user("phpServer", Sharing::Shared, || PhpServer::Automatic);

/// The build tags gopls reads Go files with, apart by commas, such as `integration,withdb`; files behind other
/// build constraints get no help from it.
pub const GO_BUILD_TAGS: Key<String> = Key::project("goBuildTags", Sharing::Shared, String::new);

/// Whether Emmet's abbreviations show in completion for HTML, CSS and JSX.
pub const EMMET: Key<bool> = Key::user("emmet", Sharing::Shared, || true);

/// What `settings`, those of a project, say about who checks and formats each language.
pub fn choices(settings: &Settings) -> Choices {
    Choices {
        emmet: settings.get(&EMMET),
        checkers: settings.get(&CHECKER),
        formatters: settings.get(&FORMATTER),
    }
}
