//! The step of the `servers-offline` scenario for what an added server keeps (E574, E575): its window lists the
//! accounts there, and an automation added in its sheet runs on the server and shows how it went.

use ide_ui_settings::probe;
use splat_i18n::{t, tf};

use super::check;
use super::helpers::wait_until;
use super::snapshot;

const NAME: &str = "Nightly build";

fn says(server: &str, words: &str) -> bool {
    probe::kept_texts(server).iter().any(|text| text.contains(words))
}

/// Shows the window of `server`, adds an automation and runs it, then goes on with `then`.
pub(super) fn run(server: &'static str, then: impl FnOnce() + 'static) {
    crate::probe::show_kept(server);
    wait_until(
        move || says(server, t("Keine Automation")) && says(server, t("Abo am Limit automatisch wechseln")),
        move |ok| {
            check(
                "the window of a server shows its automations and accounts",
                ok,
                format!("{:?}", probe::kept_texts(server)),
            );
            probe::press_add_automation(server);
            wait_until(
                move || probe::kept_window(server).is_some_and(|w| w.attachedSheet().is_some()),
                move |_| add(server, then),
            );
        },
    );
}

fn add(server: &'static str, then: impl FnOnce() + 'static) {
    let filled = probe::fill_automation(server, (NAME, "echo built in \"$PWD\""), false);
    if let Some(sheet) = probe::kept_window(server).and_then(|window| window.attachedSheet()) {
        snapshot(&sheet, "server-automation-sheet");
    }
    probe::fill_automation(server, (NAME, "echo built in \"$PWD\""), true);
    wait_until(
        move || says(server, NAME) && says(server, &tf("Täglich um {}", &["08:00"])),
        move |ok| {
            check(
                "an automation added in the sheet is listed with its schedule",
                ok && filled && probe::kept_window(server).is_some_and(|w| w.attachedSheet().is_none()),
                format!("{:?}", probe::kept_texts(server)),
            );
            probe::run_automation(server, NAME);
            wait_until(move || went(server), move |ok| ran(server, ok, then));
        },
    );
}

fn went(server: &str) -> bool {
    says(server, t("Fertig")) || says(server, t("Nicht gestartet")) || says(server, t("Fehlgeschlagen"))
}

fn ran(server: &'static str, ok: bool, then: impl FnOnce()) {
    check(
        "an automation run now says how it went",
        ok && says(server, t("Fertig")),
        format!("{:?}", probe::kept_texts(server)),
    );
    if let Some(window) = probe::kept_window(server) {
        snapshot(&window, "server-automations");
    }
    then();
}
