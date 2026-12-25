//! The languages of installed extensions as the page of languages lists them (E549): how each stands, in words.

use ide_ui_lsp::{PackagedLanguage, PackagedStanding};
use splat_i18n::t;

use super::language_choices::Menu;

/// What stands under a language's name.
pub fn detail(language: &PackagedLanguage) -> String {
    let standing = match &language.standing {
        PackagedStanding::BuiltIn => t("Die eingebaute Sprache hat Vorrang"),
        PackagedStanding::WithoutServer => t("Ohne Sprachserver"),
        PackagedStanding::NotStarted => t("Wird beim ersten Öffnen geladen"),
        PackagedStanding::Working(text) | PackagedStanding::Failed(text) => text,
        PackagedStanding::Running => t("Bereit"),
    };
    if language.extension_name == language.name {
        standing.to_owned()
    } else {
        format!("{} · {standing}", language.extension_name)
    }
}

/// Whether [`detail`] says that something went wrong.
pub fn has_failed(language: &PackagedLanguage) -> bool {
    matches!(language.standing, PackagedStanding::Failed(_))
}

/// What the files of a language are opened with that the app serves too.
pub fn precedence_menu(language: &PackagedLanguage) -> Option<Menu> {
    language.built_in.then(|| {
        let items = vec![t("Eingebaute Sprache").to_owned(), t("Erweiterung").to_owned()];
        Menu::new(items, usize::from(language.first))
    })
}

/// The servers to choose from, after the usual one, where there are several.
pub fn server_menu(language: &PackagedLanguage) -> Option<Menu> {
    let used = !language.built_in || language.first;
    if !used || language.servers.len() < 2 {
        return None;
    }
    let chosen = language.chosen.as_ref();
    let place = chosen.and_then(|chosen| language.servers.iter().position(|server| server == chosen));
    let usual = std::iter::once(t("Automatisch").to_owned());
    let items = usual.chain(language.servers.iter().cloned()).collect();
    Some(Menu::new(items, place.map_or(0, |place| place + 1)))
}

#[cfg(test)]
mod tests {
    use ide_ui_extensions::ExtensionId;

    use super::*;

    fn kotlin(standing: PackagedStanding) -> PackagedLanguage {
        PackagedLanguage {
            name: "Kotlin".into(),
            extension: ExtensionId::new("kotlin").unwrap(),
            extension_name: "Kotlin".into(),
            standing,
            built_in: false,
            first: false,
            servers: vec!["a".into(), "b".into()],
            chosen: None,
        }
    }

    #[test]
    fn there_is_something_to_choose_only_between_several() {
        let mut language = kotlin(PackagedStanding::NotStarted);
        assert!(precedence_menu(&language).is_none());
        assert_eq!(server_menu(&language).unwrap().chosen(), 0);
        language.chosen = Some("b".into());
        assert_eq!(server_menu(&language).unwrap().chosen(), 2);
        language.built_in = true;
        assert!(
            server_menu(&language).is_none(),
            "the built-in language uses none of them"
        );
        language.first = true;
        assert_eq!(precedence_menu(&language).unwrap().chosen(), 1);
        language.servers.pop();
        assert!(server_menu(&language).is_none());
    }

    #[test]
    fn a_language_names_its_extension_where_that_is_called_otherwise() {
        let same = kotlin(PackagedStanding::Working("lädt".into()));
        assert_eq!(detail(&same), "lädt");
        let other = PackagedLanguage {
            extension_name: "JVM".into(),
            ..same
        };
        assert_eq!(detail(&other), "JVM · lädt");
    }

    #[test]
    fn only_a_failure_counts_as_one() {
        assert!(has_failed(&kotlin(PackagedStanding::Failed("offline".into()))));
        for standing in [
            PackagedStanding::BuiltIn,
            PackagedStanding::WithoutServer,
            PackagedStanding::NotStarted,
            PackagedStanding::Running,
        ] {
            assert!(!has_failed(&kotlin(standing)));
        }
    }
}
