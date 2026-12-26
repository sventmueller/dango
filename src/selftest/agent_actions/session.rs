//! What the `agent-actions` scenario does once the first turn rests: Remote Control, renaming, bookmarks, the clock's
//! menu, the composer's keyboard, attachments, and rewinding.

use std::path::PathBuf;

use ide_thread::{EntryKind, Status};
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAlertThirdButtonReturn};
use serde_json::Value;

use super::{NAME, call_entry, index_of, soon, stand_in, titles};
use crate::selftest::agent::{controller_of, tab_of};
use crate::selftest::agent_stand_in::SESSION;
use crate::selftest::helpers::{self, answer_when_shown, answered};
use crate::selftest::{check, give_up, give_up_saying};
use ide_ui_agent::probe::TabMenu;
use ide_ui_agent::{AgentKey, AgentTab};

/// How long the conversation must stay whole once the user refused a rewind.
const REFUSED: std::time::Duration = std::time::Duration::from_millis(500);

/// The phone connects the session to Remote Control and its menu ends it again.
pub(super) fn remote(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    tab.remote_control(&tab.root());
    let on = splat_i18n::t("Remote Control ist an: diese Sitzung läuft auch auf dem Handy und auf claude.ai");
    soon(
        "Remote Control connects",
        move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).inspect().remote.as_deref() == Some(on)),
        move || {
            let Some(tab) = tab_of(key) else {
                return give_up(NAME, "the AI tab is open");
            };
            let menu = ide_ui_agent::probe::tab(&tab).menu(TabMenu::Remote);
            let shown = titles(&menu);
            if let Some(end) = index_of(&menu, "Remote Control beenden") {
                menu.performActionForItemAtIndex(end);
            }
            soon(
                "the end of Remote Control reaches the CLI",
                || stand_in().requests("remote_control").len() == 2,
                move || {
                    let asked: Vec<Value> = stand_in()
                        .requests("remote_control")
                        .into_iter()
                        .map(|r| r["enabled"].clone())
                        .collect();
                    check(
                        "the phone connects the session, and its menu opens the page, copies the link or ends it",
                        shown.len() == 4 && asked == [Value::Bool(true), Value::Bool(false)],
                        format!("{shown:?}, {asked:?}"),
                    );
                    names(root, key);
                },
            );
        },
    );
}

/// Renaming, bookmarking, the clock's menu, opening a file of a card and pasting.
fn names(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    answer_when_shown(NSAlertFirstButtonReturn, Some("Aktionen im Test"));
    tab.rename();
    check(
        "renaming asks for the name and the tab takes it",
        tab.title() == "Aktionen im Test",
        tab.title(),
    );
    tab.toggle_bookmark();
    check(
        "the bookmark marks the session in the tab and the AI panel",
        ide_ui_agent::probe::tab(&tab).is_bookmarked() && ide_ui_agent::probe::panel::is_bookmarked(tab.thread_id()),
        "",
    );
    let listed = move || {
        tab_of(key).is_some_and(|tab| {
            titles(&ide_ui_agent::probe::tab(&tab).menu(TabMenu::History))
                .iter()
                .any(|t| t.starts_with("Aktionen im Test · "))
        })
    };
    helpers::wait_until(listed, move |_| history(root, key));
}

/// The clock's menu, opening a file of a card and the keyboard on a card.
fn history(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let history = ide_ui_agent::probe::tab(&tab).menu(TabMenu::History);
    let past = titles(&history);
    check(
        "the clock lists the folder's sessions with their age",
        past.iter().any(|t| t.starts_with("Aktionen im Test · ")),
        format!("{past:?}"),
    );
    let before = ide_ui_agent::all(&ide_ui_agent::state()).len();
    if let Some(index) = past.iter().position(|t| t.starts_with("Aktionen im Test · ")) {
        history.performActionForItemAtIndex(isize::try_from(index).unwrap_or(0));
    }
    let open_tabs = ide_ui_agent::all(&ide_ui_agent::state()).len() - before;
    let pressed = call_entry(&tab, "toolu_write")
        .is_some_and(|write| ide_ui_agent::probe::timeline(&tab).press_on(write, "Im Editor öffnen"));
    let shown = controller_of(&root)
        .map(|c| crate::probe::tab_titles(&c))
        .unwrap_or_default();
    check(
        "a session of the clock that is open is shown, not opened twice, and a Write card opens its file",
        open_tabs == 0 && pressed && shown.iter().any(|t| t == "hello.txt"),
        format!("{open_tabs} tabs, {shown:?}"),
    );
    let ls = call_entry(&tab, "toolu_ls");
    let closed =
        ls.is_some_and(|ls| ide_ui_agent::probe::timeline(&tab).is_open(ls, ide_ui_agent::probe::Part::Output));
    let keyed = ls.is_some_and(|ls| ide_ui_agent::probe::timeline(&tab).key_on(ls, " "));
    let opened =
        ls.is_some_and(|ls| ide_ui_agent::probe::timeline(&tab).is_open(ls, ide_ui_agent::probe::Part::Output));
    check(
        "Space on a selected command card opens its output",
        keyed && opened != closed,
        format!("{closed} -> {opened}"),
    );
    keys(root, key);
}

/// A prompt sent with Return that takes a pasted file, picture and page along.
fn attachments(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    paste(&tab, &root);
    tab.select();
    ide_ui_agent::probe::timeline(&tab).scroll_to_end();
    ide_ui_agent::probe::tab(&tab).type_in_composer("Mit Anhängen");
    ide_ui_agent::probe::tab(&tab).composer_key(36, "\r", objc2_app_kit::NSEventModifierFlags::empty());
    soon(
        "the prompt with attachments is answered",
        move || stand_in().prompts().len() == 3 && tab_of(key).is_some_and(|t| t.status() == Status::Idle),
        move || {
            let sent = stand_in()
                .written()
                .into_iter()
                .rfind(|f| f["type"] == "user")
                .map(|f| f.to_string())
                .unwrap_or_default();
            check(
                "a prompt takes its pasted file, picture and web text along",
                sent.contains("README.md") && sent.contains("image/png") && sent.contains("docs.example.org"),
                sent.chars().take(400).collect::<String>(),
            );
            both_refused(root, key);
        },
    );
}

/// The keyboard in the composer: the arrows and Tab pick a completion, Esc closes the list, ⌘Esc leaves the composer
/// and comes back, and the window's menu commands show the session's work.
fn keys(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    tab.select();
    ide_ui_agent::probe::tab(&tab).type_in_composer("schau @REA");
    soon(
        "the composer offers completions",
        move || tab_of(key).is_some_and(|t| !ide_ui_agent::probe::tab(&t).suggestion_labels().is_empty()),
        move || {
            use objc2::sel;
            let Some(tab) = tab_of(key) else {
                return give_up(NAME, "the AI tab is open");
            };
            let listed = ide_ui_agent::probe::tab(&tab).suggestion_labels();
            ide_ui_agent::probe::tab(&tab).composer_does(sel!(moveDown:));
            ide_ui_agent::probe::tab(&tab).composer_does(sel!(moveUp:));
            ide_ui_agent::probe::tab(&tab).composer_does(sel!(insertTab:));
            let picked = ide_ui_agent::probe::tab(&tab).composer_text();
            ide_ui_agent::probe::tab(&tab).type_in_composer("schau @REA");
            soon(
                "the composer offers completions again",
                move || tab_of(key).is_some_and(|t| !ide_ui_agent::probe::tab(&t).suggestion_labels().is_empty()),
                move || {
                    let Some(tab) = tab_of(key) else {
                        return give_up(NAME, "the AI tab is open");
                    };
                    ide_ui_agent::probe::tab(&tab).composer_does(sel!(cancelOperation:));
                    let closed = ide_ui_agent::probe::tab(&tab).suggestion_labels().is_empty();
                    check(
                        "the arrows and Tab pick a completion in the composer, and Esc closes the list",
                        picked == "schau @README.md " && closed,
                        format!("{listed:?}, {picked:?}, {closed}"),
                    );
                    focus(root, key);
                },
            );
        },
    );
}

/// ⌘Esc moves into the composer and out again, and the window's menu commands show the session's work.
fn focus(root: PathBuf, key: AgentKey) {
    let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
        return give_up(NAME, "the folder's window and the AI tab are open");
    };
    ide_ui_agent::probe::tab(&tab).type_in_composer("");
    ide_ui_agent::probe::tab(&tab).composer_key(48, "\t", objc2_app_kit::NSEventModifierFlags::Control);
    let before = tab.composer_has_focus();
    ide_ui_agent::toggle_focus(&ide_ui_agent::state(), &controller);
    let inside = tab.composer_has_focus() != before;
    ide_ui_agent::toggle_focus(&ide_ui_agent::state(), &controller);
    let left = tab.composer_has_focus() == before;
    let (agent, subagents) = (controller.context().agent(), ide_ui_agent::work::Part::Subagents);
    let shown = ide_ui_agent::can_show_work(agent, &controller, subagents);
    ide_ui_agent::show_work(agent, &controller, subagents);
    check(
        "⌘Esc moves the focus into the composer and back, and the menu offers the session's subagents",
        inside && left && shown,
        format!("{inside} {left} {shown}"),
    );
    attachments(root, key);
}

/// A file, a picture and nothing usable pasted into the composer.
fn paste(tab: &AgentTab, root: &std::path::Path) {
    let pasteboard = objc2_app_kit::NSPasteboard::pasteboardWithUniqueName();
    let url = objc2_foundation::NSURL::fileURLWithPath(&crate::util::ns(&root.join("README.md").to_string_lossy()));
    pasteboard.clearContents();
    let wrote = url.absoluteString().is_some_and(|text| {
        pasteboard.setString_forType(&text, crate::util::constant!(objc2_app_kit::NSPasteboardTypeFileURL))
    });
    let file = tab.take_pasteboard(&pasteboard);
    pasteboard.clearContents();
    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let data = objc2_foundation::NSData::with_bytes(&png);
    pasteboard.setData_forType(Some(&data), crate::util::constant!(objc2_app_kit::NSPasteboardTypePNG));
    let image = tab.take_pasteboard(&pasteboard);
    pasteboard.clearContents();
    let nothing = tab.take_pasteboard(&pasteboard);
    pasteboard.clearContents();
    let page = "Erste Zeile der Seite\nZweite Zeile der Seite\nDritte Zeile der Seite\nVierte Zeile der Seite";
    pasteboard.setString_forType(
        &crate::util::ns(page),
        crate::util::constant!(objc2_app_kit::NSPasteboardTypeString),
    );
    pasteboard.setString_forType(
        &crate::util::ns("https://docs.example.org/page"),
        &crate::util::ns("org.chromium.source-url"),
    );
    let web = tab.take_pasteboard(&pasteboard);
    let names = ide_ui_agent::probe::tab(tab).attachment_names();
    check(
        "a pasted picture and page from a browser become attachments, a file once read, an empty paste does nothing",
        wrote
            && file
            && image
            && web
            && !nothing
            && ide_ui_agent::probe::tab(tab).attachments_arriving() == 1
            && names == ["image", "Text von docs.example.org (external)"],
        format!("{file} {image} {web} {nothing}: {names:?}"),
    );
}

/// "Beides zurückspulen" changes nothing when the user keeps the files they changed since: neither these nor the
/// conversation go back.
fn both_refused(root: PathBuf, key: AgentKey) {
    const TYPED: &str = "typed by the user\n";
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let prompts = move || {
        tab_of(key)
            .map(|tab| ide_ui_agent::probe::tab(&tab).entry_ids(|kind| matches!(kind, EntryKind::UserMessage(_))))
    };
    let before = prompts();
    let Some(second) = before.as_ref().and_then(|prompts| prompts.get(1).copied()) else {
        return give_up_saying(NAME, "both prompts are in the conversation", format!("{before:?}"));
    };
    let file = root.join("hello.txt");
    let had = std::fs::read_to_string(&file).unwrap_or_default();
    if let Err(error) = std::fs::write(&file, TYPED) {
        return give_up_saying(NAME, "the user's file is written", error.to_string());
    }
    ide_ui_agent::probe::answer_alerts(&[NSAlertThirdButtonReturn]);
    // The background work still runs, which the rewind would end.
    answer_when_shown(NSAlertFirstButtonReturn, None);
    if let Some(menu) = ide_ui_agent::probe::tab(&tab).rewind_menu_of(second) {
        menu.performActionForItemAtIndex(2);
    }
    soon(
        "rewinding both asks about the files the user changed",
        || !ide_ui_agent::probe::alerts_seen().is_empty(),
        move || {
            let same = before.clone();
            let whole = move || {
                prompts() == same && tab_of(key).is_some_and(|tab| !ide_ui_agent::probe::tab(&tab).rewind_pending())
            };
            helpers::stays(REFUSED, whole, move |kept| {
                let text = std::fs::read_to_string(&file).unwrap_or_default();
                check(
                    "cancelling the question about changed files keeps the files and the whole conversation",
                    kept && text == TYPED,
                    format!("{kept}, {text:?}, asked {:?}", ide_ui_agent::probe::alerts_seen()),
                );
                if let Err(error) = std::fs::write(&file, had) {
                    return give_up_saying(NAME, "the user's file goes back", error.to_string());
                }
                rewind(root, key);
            });
        },
    );
}

/// The code and then the conversation go back to before the second prompt, which starts the stand-in again.
fn rewind(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let prompts = ide_ui_agent::probe::tab(&tab).entry_ids(|kind| matches!(kind, EntryKind::UserMessage(_)));
    let Some(&second) = prompts.get(1) else {
        return give_up_saying(NAME, "both prompts are in the conversation", format!("{prompts:?}"));
    };
    let offered = ide_ui_agent::probe::tab(&tab).rewind_titles(second);
    let menu = ide_ui_agent::probe::tab(&tab).rewind_menu_of(second);
    let had_checkpoint = ide_ui_agent::probe::tab(&tab).checkpoint_count() > 0;
    if had_checkpoint {
        ide_ui_agent::probe::answer_alerts(&[NSAlertFirstButtonReturn, NSAlertFirstButtonReturn]);
    } else {
        answer_when_shown(NSAlertFirstButtonReturn, None);
    }
    let seen_before = answered().len();
    let rewound_before = ide_ui_agent::probe::alerts_seen().len();
    if let Some(menu) = &menu {
        menu.performActionForItemAtIndex(1);
    }
    soon(
        "the code rewind reports",
        move || ide_ui_agent::probe::alerts_seen().len() > rewound_before || answered().len() > seen_before,
        move || {
            check(
                "the rewind menu offers the conversation, the code and both, and the code goes back",
                offered.len() == 3 && (had_checkpoint || !stand_in().requests("rewind_files").is_empty()),
                format!(
                    "{offered:?}, checkpoint {had_checkpoint}, {:?}",
                    ide_ui_agent::probe::alerts_seen()
                ),
            );
            let Some(tab) = tab_of(key) else {
                return give_up(NAME, "the AI tab is open");
            };
            let _ = std::fs::remove_file(stand_in().dir.join("args.txt"));
            // The background command and the test moved there still run, which the new start ends.
            answer_when_shown(NSAlertFirstButtonReturn, None);
            if let Some(menu) = ide_ui_agent::probe::tab(&tab).rewind_menu_of(second) {
                menu.performActionForItemAtIndex(0);
            }
            soon(
                "the session starts again as a branch",
                move || {
                    stand_in().args().iter().any(|a| *a == format!("--resume={SESSION}"))
                        && tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).is_live())
                },
                move || {
                    let args = stand_in().args();
                    let composer = tab_of(key)
                        .map(|t| ide_ui_agent::probe::tab(&t).composer_text())
                        .unwrap_or_default();
                    check(
                        "rewinding the conversation asks before it ends background work and resumes the session up to before the prompt, whose text returns",
                        args.iter().any(|a| a == "--fork-session")
                            && composer == "Danach die Tests"
                            && answered().iter().any(|asked| asked.starts_with("Sitzung neu starten?")),
                        format!("{composer:?}, {:?}: {}", answered(), args.join(" ")),
                    );
                    refused(root, key);
                },
            );
        },
    );
}

/// The CLI refuses the rewind with the first prompt: the whole conversation comes back, the session resumes without
/// the rewind, and the prompt goes out again.
fn refused(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let _ = crate::selftest::agent_stand_in::next_start(
        &stand_in(),
        &[crate::selftest::agent_stand_in::rewind_rejected()],
        &crate::selftest::agent_stand_in::short_answer(),
    );
    let sent = stand_in().prompts().len();
    tab.send_or_stop();
    soon(
        "the refused rewind resumes the whole conversation and sends the prompt again",
        move || {
            stand_in().prompts().len() >= sent + 2
                && tab_of(key).is_some_and(|t| {
                    ide_ui_agent::probe::tab(&t).is_live()
                        && t.status() == Status::Idle
                        && !ide_ui_agent::probe::tab(&t).rewind_pending()
                        && ide_ui_agent::probe::tab(&t)
                            .entry_ids(|k| matches!(k, EntryKind::Notice(ide_thread::Notice::RewindRejected { .. })))
                            .len()
                            == 1
                })
        },
        move || {
            let args = stand_in().args();
            // The stand-in writes no transcript to resume, so the server starts the session under the same id.
            let again = |a: &String| *a == format!("--resume={SESSION}") || *a == format!("--session-id={SESSION}");
            check(
                "a refused rewind brings the conversation back and resumes the session without the rewind",
                args.iter().any(again) && !args.iter().any(|a| a.starts_with("--resume-session-at")),
                args.join(" "),
            );
            crate::selftest::agent_links::link(root, key);
        },
    );
}
