//! What the button in the editor's status bar does about a language server: installing a missing one when the user asks,
//! never silently (E10), or starting it again.

use std::path::Path;
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_lsp::{Cancel, NotFound};
use ide_process::Supervisor;
use splat_i18n::{t, tf};

use crate::LspState;
use crate::editor::Editor;
use crate::events::{Events, refresh_slot};
use crate::held::servers::{Slot, State};
use crate::held::status;
use crate::languages::registry;
use crate::running::find;
use crate::servers::{serving_root, slot};
use crate::standing::{DECLINED, shown_slot, slot_status};
use ide_ui_common::util::main_soon;

/// The button in the status bar of `view` was pressed: install, cancel, or start the server again.
pub fn status_action(view: &dyn Editor) {
    let Some(root) = serving_root(view) else { return };
    let state = crate::host::state();
    let Some(slot) = shown_slot(&state, view, &root) else {
        return;
    };
    let id = slot.id;
    let action = slot_status(&slot).1;
    match action {
        status::Action::Install if slot.language.is_companion() => {
            if ask_companion(view, &slot.language) {
                install(&state, &root, &slot);
            }
        }
        status::Action::Install => install(&state, &root, &slot),
        status::Action::Cancel => {
            if let State::Installing(cancel, _) = &*slot.state.borrow() {
                cancel.cancel();
            }
        }
        status::Action::Retry => {
            find(&root, &slot, &Events);
        }
        status::Action::Restart => {
            if let State::Running(server) = &*slot.state.borrow() {
                server.restart();
            }
        }
        status::Action::None => {}
    }
    refresh_slot(&state, &root, id);
}

/// Asks once for the app whether to install the second server `language`: install, never ask again, or not now.
fn ask_companion(view: &dyn Editor, language: &ide_lsp::Language) -> bool {
    use ide_ui_common::alert::{Alert, Role};
    use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertSecondButtonReturn};
    let answer = Alert::new(crate::editor::marker(view), &tf("{} installieren?", &[language.name()]))
        .informative(&tf(
            "{} läuft neben dem Sprachserver der Datei und gilt danach für alle Projekte.",
            &[language.name()],
        ))
        .button(t("Installieren"), Role::Plain)
        .button(t("Nicht mehr fragen"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .run_modal();
    if answer == NSAlertSecondButtonReturn {
        let mut settings = ide_core::settings::Settings::load_user();
        let mut declined = settings.get(&DECLINED);
        declined.push(language.name().to_string());
        ide_ui_common::unsaved::kept("remembering a declined server", settings.set(&DECLINED, &declined));
    }
    answer == NSAlertFirstButtonReturn
}

/// Installs the slot's missing server into the app's tools folder, after the user asked for it in the status bar.
fn install(state: &LspState, folder: &Path, slot: &Slot) {
    let what = match &*slot.state.borrow() {
        State::Missing(NotFound {
            install: Some(what), ..
        }) => *what,
        _ => return,
    };
    let cancel = Cancel::new();
    *slot.state.borrow_mut() = State::Installing(cancel.clone(), t("Installiere …").to_string());
    let (folder, id) = (folder.to_path_buf(), slot.id);
    let failed = folder.clone();
    if let Err(why) = ide_ui_common::util::spawn("lsp-install", move || {
        let registry = registry();
        let environment = ide_ui_common::workspace_host::environment(std::time::Duration::ZERO);
        let installer = ide_lsp::Installer::new(
            Supervisor::global(),
            environment,
            registry.tools().to_path_buf(),
            Arc::new(ide_net::Http::new("language server installer")),
        )
        .loading_node();
        let report = {
            let folder = folder.clone();
            move |progress: ide_lsp::Progress| {
                let folder = folder.clone();
                main_soon(move || install_progress(&folder, id, &progress));
            }
        };
        let mut report = report;
        let result = installer.install(what, &cancel, &mut report);
        main_soon(move || {
            let result = result.map(|_| ()).map_err(|e| Explained::of(&e));
            installed(&crate::host::state(), &folder, id, result);
        });
    }) {
        installed(state, &failed, id, Err(why));
    }
}

/// The installation into slot `id` of the window of `folder` reported `progress`, which its status bars show.
fn install_progress(folder: &Path, id: u64, progress: &ide_lsp::Progress) {
    let state = crate::host::state();
    let Some(slot) = slot(&state, folder, id) else { return };
    let Some(text) = progress_text(progress) else { return };
    if let State::Installing(_, shown) = &mut *slot.state.borrow_mut() {
        *shown = text;
    }
    refresh_slot(&state, folder, id);
}

/// What the status bar says while an installation reports `progress`; `None` for a byte count of unknown size.
fn progress_text(progress: &ide_lsp::Progress) -> Option<String> {
    Some(match progress {
        ide_lsp::Progress::Step(step) => match step {
            ide_lsp::Step::Downloading => t("Installation: lade herunter …").to_string(),
            ide_lsp::Step::Verifying => t("Installation: prüfe die Prüfsumme …").to_string(),
            ide_lsp::Step::Unpacking => t("Installation: entpacke …").to_string(),
            ide_lsp::Step::Running | ide_lsp::Step::Done => t("Installiere …").to_string(),
        },
        ide_lsp::Progress::Bytes {
            done,
            total: Some(total),
        } if *total > 0 => tf(
            "Installation: lade herunter … {} %",
            &[&(done.saturating_mul(100) / total).to_string()],
        ),
        ide_lsp::Progress::Bytes { .. } => return None,
        ide_lsp::Progress::Output(line) => {
            let line: String = line.chars().take(80).collect();
            tf("Installiere … {}", &[&line])
        }
    })
}

/// The installation into slot `id` of the window of `folder` in `state` ended with `result`: the slot looks for its
/// server again, or says why it failed.
fn installed(state: &LspState, folder: &Path, id: u64, result: Result<(), Explained>) {
    let Some(slot) = slot(state, folder, id) else { return };
    match result {
        Ok(()) => {
            find(folder, &slot, &Events);
        }
        Err(Explained(error)) => {
            ide_ui_common::diag::report("installing a language server", &error);
            *slot.state.borrow_mut() = State::Failed(tf("Installation fehlgeschlagen: {}", &[&error]));
        }
    }
    refresh_slot(state, folder, id);
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use ide_lsp::{Progress, Server, Status, Step};

    use super::*;

    #[test]
    fn an_installation_tells_its_stage_its_share_and_the_installers_last_line() {
        assert_eq!(
            progress_text(&Progress::Step(Step::Verifying)).as_deref(),
            Some(t("Installation: prüfe die Prüfsumme …"))
        );
        assert_eq!(
            progress_text(&Progress::Step(Step::Done)).as_deref(),
            Some(t("Installiere …"))
        );
        let share = progress_text(&Progress::Bytes {
            done: 512,
            total: Some(2048),
        });
        assert_eq!(share, Some(tf("Installation: lade herunter … {} %", &["25"])));
        for unknown in [None, Some(0)] {
            assert_eq!(
                progress_text(&Progress::Bytes {
                    done: 9,
                    total: unknown
                }),
                None
            );
        }
        let long = "x".repeat(200);
        let line = progress_text(&Progress::Output(long)).unwrap();
        assert_eq!(line, tf("Installiere … {}", &[&"x".repeat(80)]));
    }

    fn slot(state: State) -> Slot {
        Slot {
            id: 1,
            language: ide_lsp::Language::Go,
            root: std::env::temp_dir(),
            state: RefCell::new(state),
            progress: RefCell::default(),
            #[cfg(feature = "selftest")]
            progress_at: std::cell::Cell::new(None),
            message: RefCell::new(None),
            hold: std::cell::Cell::new(crate::lease::Hold::default()),
            timer: std::cell::Cell::new(false),
        }
    }

    #[test]
    fn the_status_bar_offers_what_fits_where_the_server_stands() {
        let finding = slot_status(&slot(State::Finding(Cancel::new())));
        assert_eq!(
            finding,
            (tf("Suche Sprachserver für {} …", &["Go"]), status::Action::None)
        );
        let installing = slot_status(&slot(State::Installing(Cancel::new(), "50 %".into())));
        assert_eq!(installing, ("50 %".to_string(), status::Action::Cancel));
        let failed = slot_status(&slot(State::Failed("no disk".into())));
        assert_eq!(failed, ("no disk".to_string(), status::Action::Retry));
    }

    #[test]
    fn only_a_missing_server_the_app_can_install_is_installed() {
        let missing = NotFound {
            language: ide_lsp::Language::Go,
            program: "gopls".into(),
            install: None,
            missing: None,
            hint: Some("brew install gopls"),
            in_copy: false,
        };
        let uninstallable = slot(State::Missing(missing));
        assert_eq!(
            slot_status(&uninstallable),
            (
                tf("{} fehlt – installieren mit „{}“", &["gopls", "brew install gopls"]),
                status::Action::None
            )
        );
        let state = LspState::default();
        install(&state, &std::env::temp_dir(), &uninstallable);
        assert!(
            matches!(&*uninstallable.state.borrow(), State::Missing(_)),
            "nothing to install"
        );
        let failed = slot(State::Failed("no disk".into()));
        install(&state, &std::env::temp_dir(), &failed);
        assert!(matches!(&*failed.state.borrow(), State::Failed(_)));
    }

    fn server(program: &str, args: &[&str]) -> Server {
        let mut config = ide_lsp::ServerConfig::new("stub", Path::new(program), &std::env::temp_dir(), vec![]);
        config.args = args.iter().map(ToString::to_string).collect();
        config.restart.max_restarts = 0;
        config.stop_grace = std::time::Duration::from_millis(100);
        Server::start(&Supervisor::new(), config, |_| {}).unwrap()
    }

    #[test]
    fn a_server_that_did_not_answer_yet_starts_and_one_that_crashed_can_be_restarted() {
        let wait = std::time::Duration::from_secs(10);
        let silent = server("/bin/sleep", &["30"]);
        let starting = slot(State::Running(silent.clone()));
        assert_eq!(
            slot_status(&starting),
            (tf("{} startet …", &["stub"]), status::Action::None)
        );
        silent.stop();
        assert!(silent.wait_for(wait, |s| s == Status::Stopped));
        assert_eq!(
            slot_status(&starting),
            (tf("{} ist beendet", &["stub"]), status::Action::Restart)
        );
        let crashing = server("/usr/bin/false", &[]);
        assert!(crashing.wait_for(wait, |s| s == Status::Failed));
        let failed = slot_status(&slot(State::Running(crashing)));
        assert_eq!(
            failed,
            (tf("{} ist wiederholt abgestürzt", &["stub"]), status::Action::Restart)
        );
    }

    #[test]
    fn every_stage_has_words_of_its_own() {
        let stages = [Step::Downloading, Step::Verifying, Step::Unpacking, Step::Running];
        let texts: std::collections::BTreeSet<String> = stages
            .iter()
            .filter_map(|step| progress_text(&Progress::Step(*step)))
            .collect();
        assert_eq!(texts.len(), stages.len());
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
