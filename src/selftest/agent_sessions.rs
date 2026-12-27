//! The second half of the `agent-actions` scenario: the AI panel's context menu, the overlays of a tab that cannot
//! run (no model, no sign-in, an untrusted folder), sessions without a tab opened from the panel, and the code of a
//! prompt rewound through the CLI's own file history.

use std::path::PathBuf;

use ide_thread::EntryKind;
use ide_ui_agent::AgentKey;
use objc2::MainThreadMarker;
use objc2_app_kit::NSAlertFirstButtonReturn;

use super::agent::{controller_of, picture, tab_of};
use super::agent_actions::{soon, stand_in, titles};
use super::agent_stand_in::SESSION;
use super::helpers::{answer_when_shown, answered};
use super::{check, finish, give_up, give_up_saying, helpers};
use crate::window::Panel;

const NAME: &str = "agent-actions";

/// The AI panel's context menu renames, bookmarks and archives the session, and shows the archive.
pub(super) fn panel(root: PathBuf, key: AgentKey) {
    let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
        return give_up(NAME, "the folder's window and the AI tab are open");
    };
    controller.sidebar().activate_panel(Panel::Agents);
    let row_of = |title: &str| {
        ide_ui_agent::probe::panel::inspect(&controller)
            .and_then(|seen| seen.rows.iter().position(|(_, _, t)| t == title))
            .and_then(|n| isize::try_from(n).ok())
    };
    let tabs = ide_ui_agent::all(&ide_ui_agent::state()).len();
    let Some(row) = row_of(&tab.title()) else {
        return give_up_saying(NAME, "the AI panel lists the session", tab.title());
    };
    let menu = ide_ui_agent::probe::panel::session_menu(&controller, row);
    let shown = menu.as_ref().map(|m| titles(m)).unwrap_or_default();
    check(
        "the context menu of a bookmarked session renames, removes the bookmark, archives and shows the archive",
        shown
            == [
                "Umbenennen …",
                "Lesezeichen entfernen",
                "Weitergeben an",
                "Archivieren",
                "",
                "Archiv zeigen",
            ],
        format!("{shown:?}"),
    );
    if let Some(menu) = &menu {
        menu.performActionForItemAtIndex(1);
    }
    let thread = tab.thread_id().clone();
    helpers::wait_until(
        move || !ide_ui_agent::probe::panel::is_bookmarked(&thread),
        move |_| helpers::next_turn(move || rename_in_panel(root, key, tabs)),
    );
}

/// Renames the session in the panel, then archives it there.
fn rename_in_panel(root: PathBuf, key: AgentKey, tabs: usize) {
    let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
        return give_up(NAME, "the folder's window and the AI tab are open");
    };
    let row_of = |title: &str| row_of_in(&root, title);
    answer_when_shown(NSAlertFirstButtonReturn, Some("Im Panel benannt"));
    let Some(row) = row_of(&tab.title()) else {
        return give_up_saying(NAME, "the AI panel lists the session", tab.title());
    };
    if let Some(menu) = ide_ui_agent::probe::panel::session_menu(&controller, row) {
        menu.performActionForItemAtIndex(0);
    }
    check(
        "the panel's menu takes the bookmark away and renames the open session",
        !ide_ui_agent::probe::panel::is_bookmarked(tab.thread_id()) && tab.title() == "Im Panel benannt",
        tab.title(),
    );
    let row = row_of("Im Panel benannt").unwrap_or(row);
    if let Some(menu) = ide_ui_agent::probe::panel::session_menu(&controller, row) {
        menu.performActionForItemAtIndex(3);
    }
    let id = tab.thread_id().clone();
    helpers::wait_until(move || archived(&id), move |_| archive(root, key, tabs));
}

fn row_of_in(root: &PathBuf, title: &str) -> Option<isize> {
    let controller = controller_of(root)?;
    ide_ui_agent::probe::panel::inspect(&controller)
        .and_then(|seen| seen.rows.iter().position(|(_, _, t)| t == title))
        .and_then(|n| isize::try_from(n).ok())
}

/// The archive: an archived session shows there and comes back from it.
fn archive(root: PathBuf, key: AgentKey, tabs: usize) {
    let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
        return give_up(NAME, "the folder's window and the AI tab are open");
    };
    let row_of = |title: &str| row_of_in(&root, title);
    let was_archived = archived(tab.thread_id());
    if let Some(menu) = ide_ui_agent::probe::panel::session_menu(&controller, -1) {
        let only = titles(&menu);
        menu.performActionForItemAtIndex(0);
        check(
            "an archived session leaves the list; the menu beside the rows shows the archive",
            was_archived && only == ["Archiv zeigen"] && row_of("Im Panel benannt").is_some(),
            format!("{was_archived}, {only:?}"),
        );
    }
    if let Some(row) = row_of("Im Panel benannt") {
        let back = ide_ui_agent::probe::panel::session_menu(&controller, row)
            .map(|m| titles(&m))
            .unwrap_or_default();
        if let Some(menu) = ide_ui_agent::probe::panel::session_menu(&controller, row) {
            menu.performActionForItemAtIndex(3);
        }
        ide_ui_agent::probe::panel::open_session_row(&controller, usize::try_from(row).unwrap_or(0));
        let id = tab.thread_id().clone();
        let back_again = move || !archived(&id);
        helpers::wait_until(back_again, move |_| {
            let Some(tab) = tab_of(key) else {
                return give_up(NAME, "the AI tab is open");
            };
            check(
                "the archive's menu brings a session back, and a click on an open session shows its tab",
                back.get(3).map(String::as_str) == Some("Aus dem Archiv holen")
                    && !archived(tab.thread_id())
                    && ide_ui_agent::all(&ide_ui_agent::state()).len() == tabs,
                format!("{back:?}"),
            );
            leave(root, key);
        });
        return;
    }
    leave(root, key);
}

/// The archive's own menu leads back to the sessions.
fn leave(root: PathBuf, key: AgentKey) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    let leave = ide_ui_agent::probe::panel::session_menu(&controller, -1);
    let shown = leave.as_ref().map(|m| titles(m)).unwrap_or_default();
    if let Some(menu) = &leave {
        menu.performActionForItemAtIndex(0);
    }
    check(
        "the archive's own menu leads back to the sessions",
        shown == ["Zurück zu den Sitzungen"],
        format!("{shown:?}"),
    );
    picture(&controller, "agent-actions");
    out_of_view(root, key, Away::Panel);
}

/// How the AI panel goes out of view: another panel shows, or the window leaves the screen as that of a workspace away.
#[derive(Clone, Copy, PartialEq)]
enum Away {
    Panel,
    Window,
}

/// A panel out of view leaves its list as it was and lists what changed once it comes back.
fn out_of_view(root: PathBuf, key: AgentKey, away: Away) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    let (before, after) = match away {
        Away::Panel => ("Im Panel benannt", "Nachgeholt"),
        Away::Window => ("Nachgeholt", "Nochmals nachgeholt"),
    };
    let (Some(row), Some(window)) = (row_of_in(&root, before), controller.window()) else {
        return give_up(NAME, "the AI panel lists the session");
    };
    match away {
        Away::Panel => controller.sidebar().activate_panel(Panel::Files),
        Away::Window => window.orderOut(None),
    }
    answer_when_shown(NSAlertFirstButtonReturn, Some(after));
    if let Some(menu) = ide_ui_agent::probe::panel::session_menu(&controller, row) {
        menu.performActionForItemAtIndex(0);
    }
    let lists = move |root: &PathBuf| {
        controller_of(root).is_some_and(|c| {
            let titles = ide_ui_agent::probe::panel::shown_titles(&c);
            titles.iter().any(|t| t == after)
        })
    };
    let renaming = move || tab_of(key).is_some_and(|t| t.title() == after);
    helpers::wait_until(renaming, move |renamed| {
        let unlisted = root.clone();
        helpers::stays(
            UNLISTED,
            move || !lists(&unlisted),
            move |kept| {
                check(
                    "a session renamed while the AI panel is out of view leaves its list as it was",
                    renamed && kept,
                    format!("renamed {renamed}, unlisted {kept}"),
                );
                match (away, controller_of(&root)) {
                    (Away::Panel, Some(controller)) => controller.sidebar().activate_panel(Panel::Agents),
                    _ => window.makeKeyAndOrderFront(None),
                }
                let shown = root.clone();
                soon(
                    "the AI panel lists what changed once it comes back",
                    move || lists(&shown),
                    move || {
                        check(
                            "the AI panel lists what changed once it comes back",
                            true,
                            String::new(),
                        );
                        match away {
                            Away::Panel => out_of_view(root, key, Away::Window),
                            Away::Window => no_model(root, key),
                        }
                    },
                );
            },
        );
    });
}

/// How long the AI panel out of view is watched for listing a rename it took in.
const UNLISTED: std::time::Duration = std::time::Duration::from_millis(300);

/// An own-agent tab without a provider says what is missing and leads to the settings.
fn no_model(root: PathBuf, key: AgentKey) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    let Some(own) = ide_ui_agent::open_own(&ide_ui_agent::state(), &controller, None) else {
        return give_up(NAME, "the AI tab opens");
    };
    let own = own.key;
    soon(
        "the own agent says it has no model",
        move || tab_of(own).is_some_and(|t| ide_ui_agent::probe::tab(&t).problem_name() == Some("no model")),
        move || {
            let shown = tab_of(own)
                .map(|t| ide_ui_agent::probe::tab(&t).problem_texts())
                .unwrap_or_default();
            check(
                "an own-agent tab without a provider says so and offers the settings",
                shown.iter().any(|t| t == "Noch kein Modell") && shown.iter().any(|t| t == "Einstellungen öffnen"),
                format!("{shown:?}"),
            );
            signed_out(root, key);
        },
    );
}

/// A CLI without a sign-in: the new tab says so, signs in in a terminal and starts once the CLI has one.
fn signed_out(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let answer = stand_in().dir.join("answer-initialize.json");
    let usual = std::fs::read_to_string(&answer).unwrap_or_default();
    let _ = std::fs::write(
        &answer,
        r#"{"commands": [], "models": [], "account": {"tokenSource": "none"}}"#,
    );
    let before = ide_ui_agent::all(&ide_ui_agent::state()).len();
    tab.new_session();
    let Some(new) = ide_ui_agent::all(&ide_ui_agent::state())
        .last()
        .map(|t| t.key)
        .filter(|_| ide_ui_agent::all(&ide_ui_agent::state()).len() > before)
    else {
        return give_up(NAME, "a new session opens a tab");
    };
    soon(
        "the signed-out CLI asks for a sign-in",
        move || tab_of(new).is_some_and(|t| ide_ui_agent::probe::tab(&t).problem_name() == Some("sign in")),
        move || {
            let Some(tab) = tab_of(new) else {
                return give_up(NAME, "the AI tab is open");
            };
            let shown = ide_ui_agent::probe::tab(&tab).problem_texts();
            let terminals = controller_of(&root).map_or(0, |c| crate::probe::tab_titles(&c).len());
            let signed = ide_ui_agent::probe::tab(&tab).press_problem("claude im Terminal anmelden");
            let opened = controller_of(&root).map_or(0, |c| crate::probe::tab_titles(&c).len()) > terminals;
            let _ = std::fs::write(&answer, usual);
            ide_ui_agent::probe::tab(&tab).press_problem("Erneut versuchen");
            soon(
                "the CLI starts once it has a sign-in",
                move || {
                    tab_of(new).is_some_and(|t| {
                        ide_ui_agent::probe::tab(&t).is_live() && ide_ui_agent::probe::tab(&t).problem_name().is_none()
                    })
                },
                move || {
                    check(
                        "a CLI without a sign-in says so, signs in in a terminal of the folder and starts again",
                        shown.iter().any(|t| t == "Anmeldung nötig") && signed && opened,
                        format!("{shown:?}, terminal {opened}"),
                    );
                    reopen(root, key);
                },
            );
        },
    );
}

/// The id of a session the CLI saved from a terminal in the scenario's folder.
const TERMINAL_SESSION: &str = "51e1f7e5-6000-4000-8000-000000000001";

/// Sessions without a tab open from the AI panel: one of the app's, resumed, and one the CLI saved from a terminal,
/// with the conversation of its transcript.
fn reopen(root: PathBuf, key: AgentKey) {
    let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
        return give_up(NAME, "the folder's window and the AI tab are open");
    };
    let title = tab.title();
    if let Some(id) = controller.tabs().with_key(&tab.tab_key()) {
        controller.tabs().close(id);
    }
    let project = ide_ui_agent::probe::panel::claude_config_dir()
        .join("projects")
        .join(ide_claude::history::project_folder(&root));
    let _ = std::fs::create_dir_all(&project);
    let _ = std::fs::write(
        project.join(format!("{TERMINAL_SESSION}.jsonl")),
        "{\"type\":\"user\",\"uuid\":\"51e1f7e5-6000-4000-8000-0000000000a1\",\"message\":{\"role\":\"user\",\"content\":\"Aus dem Terminal\"}}\n",
    );
    let (folder, wanted) = (root.clone(), title.clone());
    let listed = move || {
        controller_of(&folder).is_some_and(|controller| {
            controller.sidebar().activate_panel(Panel::Agents);
            let rows = ide_ui_agent::probe::panel::inspect(&controller)
                .map(|seen| seen.rows)
                .unwrap_or_default();
            rows.iter()
                .any(|(kind, open, t)| *kind == "AI" && !*open && *t == wanted)
                && rows.iter().any(|(kind, _, _)| *kind == "CLI")
        })
    };
    helpers::wait_until(listed, move |_| {
        let Some(controller) = controller_of(&root) else {
            return give_up(NAME, "the folder's window is open");
        };
        controller.sidebar().activate_panel(Panel::Agents);
        let rows = ide_ui_agent::probe::panel::inspect(&controller)
            .map(|seen| seen.rows)
            .unwrap_or_default();
        let ours = rows
            .iter()
            .position(|(kind, open, t)| *kind == "AI" && !*open && *t == title);
        let Some(ours) = ours.filter(|_| rows.iter().any(|(kind, _, _)| *kind == "CLI")) else {
            return give_up_saying(
                NAME,
                "the panel lists the closed session and the terminal's",
                format!("{rows:?}"),
            );
        };
        let _ = std::fs::remove_file(stand_in().dir.join("args.txt"));
        ide_ui_agent::probe::panel::open_session_row(&controller, ours);
        soon(
            "the closed session opens again from the panel",
            || {
                // The server resumes a conversation it finds a transcript of; the stand-in writes none, so the
                // server starts it again under the same id.
                (stand_in().args().iter())
                    .any(|a| *a == format!("--resume={SESSION}") || *a == format!("--session-id={SESSION}"))
                    && ide_ui_agent::all(&ide_ui_agent::state())
                        .iter()
                        .any(|t| t.session_id().as_deref() == Some(SESSION) && ide_ui_agent::probe::tab(t).is_live())
            },
            move || {
                let _ = std::fs::remove_file(stand_in().dir.join("args.txt"));
                if let Some(controller) = controller_of(&root)
                    && let Some(row) = ide_ui_agent::probe::panel::inspect(&controller)
                        .and_then(|seen| seen.rows.iter().position(|(kind, _, _)| *kind == "CLI"))
                {
                    ide_ui_agent::probe::panel::open_session_row(&controller, row);
                }
                soon(
                    "the terminal's session opens with its conversation",
                    || {
                        stand_in()
                            .args()
                            .iter()
                            .any(|a| *a == format!("--resume={TERMINAL_SESSION}"))
                            && ide_ui_agent::all(&ide_ui_agent::state()).iter().any(|t| {
                                ide_ui_agent::probe::tab(t).is_live()
                                    && ide_ui_agent::probe::tab(t)
                                        .entry_ids(
                                            |k| matches!(k, EntryKind::UserMessage(m) if m.text == "Aus dem Terminal"),
                                        )
                                        .len()
                                        == 1
                            })
                    },
                    move || {
                        check(
                            "a closed session and one the CLI saved from a terminal open from the panel, resumed with their conversation",
                            true,
                            "",
                        );
                        cli_rewind();
                    },
                );
            },
        );
    });
}

/// The code of a prompt the app took no checkpoint before goes back through the CLI's own file history.
fn cli_rewind() {
    let tab = ide_ui_agent::all(&ide_ui_agent::state())
        .into_iter()
        .find(|t| t.session_id().as_deref() == Some(TERMINAL_SESSION));
    let prompt = tab.as_ref().and_then(|t| {
        ide_ui_agent::probe::tab(t)
            .entry_ids(|k| matches!(k, EntryKind::UserMessage(m) if m.text == "Aus dem Terminal"))
            .first()
            .copied()
    });
    let (Some(tab), Some(prompt)) = (tab, prompt) else {
        return give_up(NAME, "the terminal's session shows its prompt");
    };
    let before = answered().len();
    answer_when_shown(NSAlertFirstButtonReturn, None);
    if let Some(menu) = ide_ui_agent::probe::tab(&tab).rewind_menu_of(prompt) {
        menu.performActionForItemAtIndex(1);
    }
    soon(
        "the CLI's file history reports",
        move || answered().len() > before,
        move || {
            let asked = stand_in().requests("rewind_files");
            check(
                "without a checkpoint of the app the code goes back through the CLI's file history, which says what it did",
                asked
                    .iter()
                    .any(|r| r["user_message_id"] == "51e1f7e5-6000-4000-8000-0000000000a1")
                    && answered().last().map(String::as_str) == Some("Code zurückgespult"),
                format!("{asked:?}, {:?}", answered()),
            );
            untrusted();
        },
    );
}

/// A folder not trusted yet: its AI tab starts nothing until the user trusts it.
fn untrusted() {
    let Some(mtm) = MainThreadMarker::new() else {
        return give_up(NAME, "the scenario runs on the main thread");
    };
    let folder = ide_core::paths::home().join("untrusted-project");
    let _ = std::fs::create_dir_all(&folder);
    let folder = folder.canonicalize().unwrap_or(folder);
    super::helpers::open_beside(mtm, &folder);
    let Some(controller) = controller_of(&folder) else {
        return give_up(NAME, "the untrusted folder opens beside");
    };
    let Some(tab) = ide_ui_agent::open_tab(&ide_ui_agent::state(), &controller, None) else {
        return give_up(NAME, "the AI tab opens");
    };
    let key = tab.key;
    let offers = move || {
        tab_of(key).is_some_and(|tab| {
            let texts = ide_ui_agent::probe::tab(&tab).problem_texts();
            texts.iter().any(|text| text == "Ordner vertrauen")
        })
    };
    soon("the untrusted folder's tab offers the trust", offers, move || {
        trust(folder, key);
    });
}

fn trust(folder: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the untrusted folder's AI tab is open");
    };
    let probe = ide_ui_agent::probe::tab(&tab);
    let shown = probe.problem_texts();
    let blocked = !probe.is_live() && probe.problem_name() == Some("untrusted");
    let pressed = probe.press_problem("Ordner vertrauen");
    soon(
        "the trusted folder's session starts",
        move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).is_live()),
        move || {
            check(
                "an untrusted folder's tab starts nothing until the user trusts the folder",
                blocked
                    && pressed
                    && shown.iter().any(|t| t == "Ordner nicht vertraut")
                    && crate::trust::is_trusted_on_disk(&folder),
                format!("{shown:?}"),
            );
            finish(NAME);
        },
    );
}

fn archived(id: &ide_thread::ThreadId) -> bool {
    ide_thread::ThreadIndex::open(&ide_thread::ThreadIndex::default_dir())
        .get(id)
        .is_some_and(|e| e.archived)
}
