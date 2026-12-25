//! Installing from the user's own source: a folder on this Mac, or a git repository.

use std::path::PathBuf;

use ide_extensions::{GitAddress, Source};
use ide_ui_common::alert::{self, Alert, Role};
use ide_ui_common::util::ns;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSTextField};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::t;

use crate::state::State;

pub(super) fn ask_for_folder(state: &State, mtm: MainThreadMarker) {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(false);
    panel.setPrompt(Some(&ns(t("Installieren"))));
    panel.setMessage(Some(&ns(t(
        "Wähle den Ordner der Erweiterung. Er enthält die Datei „extension.toml“.",
    ))));
    if panel.runModal() != NSModalResponseOK {
        return;
    }
    if let Some(path) = panel.URL().and_then(|url| url.path()) {
        state.install(None, Source::Folder(PathBuf::from(path.to_string())));
    }
}

pub(super) fn ask_for_address(state: &State, mtm: MainThreadMarker) {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(320.0, 24.0));
    let field = NSTextField::textFieldWithString(&ns(""), mtm);
    field.setFrame(frame);
    field.setPlaceholderString(Some(&ns("https://github.com/name/projekt")));
    let answer = Alert::new(mtm, t("Aus Git-Adresse installieren"))
        .informative(t(
            "Geladen wird der neueste Stand des Projekts. Ein Paket ohne geprüfte Quelle kann eigenen Code mitbringen.",
        ))
        .accessory(&field)
        .focus(&field)
        .button(t("Installieren"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .run_modal();
    if !alert::first(answer) {
        return;
    }
    match GitAddress::parse(field.stringValue().to_string().trim()) {
        Some(address) => state.install(
            None,
            Source::Git {
                address,
                revision: None,
            },
        ),
        None => alert::warn(
            mtm,
            t("Das ist keine Git-Adresse, die sich laden lässt."),
            t("Erwartet wird eine Adresse wie https://github.com/name/projekt."),
        ),
    }
}
