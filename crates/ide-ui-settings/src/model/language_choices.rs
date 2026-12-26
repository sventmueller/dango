//! Who checks and who formats a built-in language, as the menus of its page offer it (E546).

use std::collections::BTreeMap;

use ide_core::explain::Explained;
use ide_core::settings::{SetError, Settings};
use ide_lsp::{CheckerChoice, FormatterChoice, Language, PhpServer, checkers, formatters, old_names};
use ide_ui_lsp::keys::{CHECKER, FORMATTER};
use splat_i18n::t;

/// The servers PHP's menu offers, in its order.
pub const PHP_SERVERS: [PhpServer; 3] = [PhpServer::Automatic, PhpServer::Intelephense, PhpServer::Phpactor];

/// A menu: its items, the first of them "automatic", and which is chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    items: Vec<String>,
    chosen: usize,
}

impl Menu {
    pub(super) fn new(items: Vec<String>, chosen: usize) -> Self {
        Self { items, chosen }
    }

    pub fn items(&self) -> &[String] {
        &self.items
    }

    pub fn chosen(&self) -> usize {
        self.chosen
    }
}

fn menu<T: PartialEq>(offered: &[T], label: impl Fn(&T) -> &str, chosen: Option<&T>) -> Option<Menu> {
    if offered.is_empty() {
        return None;
    }
    let place = chosen.and_then(|chosen| offered.iter().position(|one| one == chosen));
    let items = std::iter::once(t("Automatisch"))
        .chain(offered.iter().map(label))
        .map(str::to_owned)
        .collect();
    Some(Menu::new(items, place.map_or(0, |place| place + 1)))
}

/// The menu of who checks `language`; `None` where there is no choice.
pub fn checker_menu(settings: &Settings, language: &Language) -> Option<Menu> {
    let kept = settings.get(&CHECKER);
    menu(checkers(language), CheckerChoice::label, kept.get(language.name()))
}

/// The menu of who formats `language`; `None` where there is no choice.
pub fn formatter_menu(settings: &Settings, language: &Language) -> Option<Menu> {
    let kept = settings.get(&FORMATTER);
    let chosen = std::iter::once(&language.name())
        .chain(old_names(language))
        .find_map(|name| kept.get(*name));
    menu(formatters(language), FormatterChoice::label, chosen)
}

/// `kept` with the item at `place` of the menu of `offered` chosen for `language`.
fn with<T: Clone>(
    mut kept: BTreeMap<String, T>,
    language: &Language,
    offered: &[T],
    place: usize,
) -> BTreeMap<String, T> {
    kept.remove(language.name());
    for name in old_names(language) {
        kept.remove(*name);
    }
    if let Some(choice) = place.checked_sub(1).and_then(|at| offered.get(at)) {
        kept.insert(language.name().to_owned(), choice.clone());
    }
    kept
}

/// Keeps the item at `place` of the menu of `language`'s checkers, for the project `settings` name if `project`.
pub fn choose_checker(
    settings: &mut Settings,
    project: bool,
    language: &Language,
    place: usize,
) -> Result<(), SetError> {
    let chosen = with(settings.get(&CHECKER), language, checkers(language), place);
    if project {
        settings.set_for_project(&CHECKER, &chosen)
    } else {
        settings.set(&CHECKER, &chosen).map_err(SetError::Write)
    }
}

/// Keeps the item at `place` of the menu of `language`'s formatters, for the project `settings` name if `project`.
pub fn choose_formatter(
    settings: &mut Settings,
    project: bool,
    language: &Language,
    place: usize,
) -> Result<(), SetError> {
    let chosen = with(settings.get(&FORMATTER), language, formatters(language), place);
    if project {
        settings.set_for_project(&FORMATTER, &chosen)
    } else {
        settings.set(&FORMATTER, &chosen).map_err(SetError::Write)
    }
}

pub fn own_choices(settings: &Settings) -> bool {
    settings.is_set_for_project(&CHECKER) || settings.is_set_for_project(&FORMATTER)
}

/// Lets the user's choices count again in the project `settings` name.
pub fn forget_own_choices(settings: &mut Settings) -> Result<(), SetError> {
    settings.remove_for_project(&CHECKER)?;
    settings.remove_for_project(&FORMATTER)
}

/// What the row of Intelephense's license key says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LicenseWords {
    action: &'static str,
    detail: String,
    failed: bool,
}

impl LicenseWords {
    /// The title of the button that asks for the key.
    pub fn action(&self) -> &'static str {
        self.action
    }

    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// Whether the detail says what went wrong.
    pub fn failed(&self) -> bool {
        self.failed
    }
}

/// The words for whether a license key is `kept`, or why that is not known; `None` until the keychain answered.
pub fn license_words(kept: Option<&Result<bool, Explained>>) -> LicenseWords {
    let (action, detail) = match kept {
        None => (t("Eintragen …"), String::new()),
        Some(Ok(false)) => (
            t("Eintragen …"),
            t("Umbenennen, Schnellkorrekturen und Faltung brauchen einen gekauften Schlüssel.").to_owned(),
        ),
        Some(Ok(true)) => (t("Ändern …"), t("Liegt im Schlüsselbund dieses Macs.").to_owned()),
        Some(Err(why)) => (t("Eintragen …"), why.0.clone()),
    };
    LicenseWords {
        action,
        detail,
        failed: matches!(kept, Some(Err(_))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_license_key_offers_a_change_only_while_one_is_kept_and_says_why_it_is_unknown() {
        assert_eq!(license_words(None).detail(), "");
        assert_eq!(license_words(Some(&Ok(true))).action(), "Ändern …");
        assert_eq!(license_words(Some(&Ok(false))).action(), "Eintragen …");
        assert!(!license_words(Some(&Ok(false))).failed());
        let refused = license_words(Some(&Err(Explained("Zugriff verweigert".into()))));
        assert_eq!((refused.detail(), refused.failed()), ("Zugriff verweigert", true));
    }

    #[test]
    fn a_choice_replaces_the_one_under_an_old_name() {
        let old = BTreeMap::from([
            ("javascript".to_owned(), FormatterChoice::Prettier),
            ("css".to_owned(), FormatterChoice::Prettier),
        ]);
        let language = Language::TypeScript;
        let chosen = with(old, &language, formatters(&language), 1);
        assert_eq!(chosen.get(language.name()), Some(&formatters(&language)[0]));
        assert!(!chosen.contains_key("javascript"));
        assert_eq!(chosen.get("css"), Some(&FormatterChoice::Prettier));
        assert!(!with(chosen, &language, formatters(&language), 0).contains_key(language.name()));
    }

    #[test]
    fn a_menu_starts_with_automatic_and_shows_an_unknown_word_as_that() {
        let offered = checkers(&Language::Python);
        let shown = menu(offered, CheckerChoice::label, Some(&CheckerChoice::Off)).expect("Python has a choice");
        assert_eq!(shown.items.len(), offered.len() + 1);
        assert_eq!(shown.chosen, offered.len());
        let unknown = CheckerChoice::Other("flake8".into());
        assert_eq!(
            menu(offered, CheckerChoice::label, Some(&unknown)).map(|menu| menu.chosen),
            Some(0)
        );
        assert_eq!(menu(checkers(&Language::Java), CheckerChoice::label, None), None);
    }
}
