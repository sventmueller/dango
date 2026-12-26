//! The `language-servers` scenario: the settings' languages tab lists every built-in language with how it stands and the
//! tools of the chosen one with what the app does about them; a server added through the sheet takes the files of its extensions, one without a
//! command is refused with a reason, and removing it gives the files back.

use ide_core::settings::Settings;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn, NSModalResponse};
use std::path::Path;

use super::helpers::{answer_alert_saying, servers, wait_until};
use super::{check, finish, give_up, snapshot};
use ide_lsp::Tool;
use ide_ui_lsp::LANGUAGE_SERVERS;
use ide_ui_lsp::probe::language_name;
use ide_ui_settings::probe;
use splat_i18n::tf;

const NAME: &str = "language-servers";

pub(crate) fn run() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    probe::show_servers(mtm);
    let count = isize::try_from(ide_lsp::BUILT_IN.len()).unwrap_or(0);
    wait_until(
        move || probe::server_rows(false).is_some_and(|(_, shown)| shown == count),
        listed,
    );
}

fn listed(ok: bool) {
    let Some((rows, _)) = probe::server_rows(false) else {
        return give_up(NAME, "the settings show a languages tab");
    };
    check(
        "the tab lists every built-in language with how it stands",
        ok && rows.iter().all(|row| row.len() == 2 && !row[1].is_empty())
            && rows.iter().any(|row| row[0] == "Python")
            && rows.iter().any(|row| row[0] == "C/C++"),
        format!("{rows:?}"),
    );
    let python = rows.iter().position(|row| row[0] == "Python").unwrap_or(0);
    let tools = probe::language_tools(python);
    check(
        "choosing a language shows its server, checker and formatter, each once",
        tools.len() == 2
            && tools
                .iter()
                .any(|(name, detail, _)| name == "Ruff" && !detail.is_empty()),
        format!("{tools:?}"),
    );
    let picked = probe::choose_language_checker(true);
    let kept = || {
        Settings::load_user()
            .get(&ide_ui_lsp::keys::CHECKER)
            .get("Python")
            .cloned()
    };
    let off = kept();
    let automatic = probe::choose_language_checker(false);
    check(
        "the language's checker can be switched off and back to automatic",
        picked.is_some()
            && off == Some(ide_lsp::CheckerChoice::Off)
            && automatic.is_some_and(|words| Some(words) != picked)
            && kept().is_none(),
        format!("{off:?} {:?}", kept()),
    );
    if let Some(window) = probe::window() {
        snapshot(&window, "settings-servers");
    }
    licensed();
    probe::press_add_server();
    wait_until(sheet_shown, |_| refuse());
}

/// Whether PHP's server may be installed, and whether the question about its license showed and got `answer`.
fn asked_for_license(answer: NSModalResponse) -> (bool, bool) {
    let asked = answer_alert_saying(tf("Lizenz von {} akzeptieren?", &["Intelephense"]), answer);
    let accepted = ide_ui_lsp::probe::accepts_license(Tool::Intelephense);
    (accepted, asked.get())
}

fn licensed() {
    let kept = || {
        Settings::load_user()
            .get(&ide_ui_lsp::keys::TOOL_LICENSES)
            .contains(&"intelephense@1".to_owned())
    };
    let declined = asked_for_license(NSAlertSecondButtonReturn);
    check(
        "a declined license installs nothing and is asked about again",
        declined == (false, true) && !kept(),
        format!("{declined:?}, kept {}", kept()),
    );
    let accepted = asked_for_license(NSAlertFirstButtonReturn);
    check(
        "an accepted license is remembered",
        accepted == (true, true) && kept(),
        format!("{accepted:?}, kept {}", kept()),
    );
    check(
        "an accepted license is not asked about again",
        ide_ui_lsp::probe::accepts_license(Tool::Intelephense),
        "",
    );
}

fn refuse() {
    if probe::server_rows(true).is_none() {
        return give_up(NAME, "the settings show the servers page");
    }
    let answered = probe::answer_add_server(["Elixir", "ex", "  "], NSAlertFirstButtonReturn);
    let problem = probe::server_problem();
    check(
        "a server without a command is refused with a reason",
        answered && problem.is_some() && probe::server_rows(true).is_some_and(|(_, shown)| shown == 0),
        format!("{problem:?}"),
    );
    probe::press_add_server();
    wait_until(sheet_shown, |_| add());
}

fn add() {
    if probe::server_rows(true).is_none() {
        return give_up(NAME, "the settings show the servers page");
    }
    let answered = probe::answer_add_server(["Elixir", ".ex, exs", "elixir-ls --stdio"], NSAlertFirstButtonReturn);
    let (rows, shown) = probe::server_rows(true).unwrap_or_default();
    let stored = Settings::load_user().get(&LANGUAGE_SERVERS);
    check(
        "an added server is listed and kept in the user's settings",
        answered
            && shown == 1
            && rows[0] == ["Elixir", "ex, exs", "elixir-ls --stdio"]
            && stored.first().is_some_and(|s| s.extensions == ["ex", "exs"]),
        format!("{rows:?} {stored:?}"),
    );
    check(
        "the added server takes the files of its extensions, the built-in ones keep theirs",
        language_name(&servers(), Path::new("lib/app.exs")).as_deref() == Some("Elixir")
            && language_name(&servers(), Path::new("main.py")).as_deref() == Some("Python"),
        format!("{:?}", language_name(&servers(), Path::new("lib/app.exs"))),
    );
    if let Some(window) = probe::window() {
        snapshot(&window, "settings-servers-custom");
    }
    probe::remove_server(0);
    wait_until(given_back, |_| removed());
}

/// The settings window shows the sheet of a server to add.
fn sheet_shown() -> bool {
    probe::window().is_some_and(|w| w.attachedSheet().is_some())
}

fn shown_custom() -> isize {
    probe::server_rows(true).map_or(-1, |(_, shown)| shown)
}

fn given_back() -> bool {
    shown_custom() == 0
        && Settings::load_user().get(&LANGUAGE_SERVERS).is_empty()
        && language_name(&servers(), Path::new("lib/app.exs")).is_none()
}

fn removed() {
    check(
        "removing the server gives its files back",
        given_back(),
        format!("{}", shown_custom()),
    );
    finish(NAME);
}
