//! Parks a real supervised stand-in for Claude, then sends a prompt by resuming the same session.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Instant;

use ide_core::system::physical_footprint;
use ide_process::Supervisor;
use ide_ui_agent::{Agent, AgentKey};

use super::agent::tab_of;
use super::{check, finish, give_up, helpers};

const NAME: &str = "agent-sleep";

const CLI: &str = r#"#!/bin/sh
printf '%s\n' "$@" >> parking-args.txt
printf '%s\n' '{"type":"system","subtype":"init","session_id":"00000000-0000-4000-8000-000000000091","cwd":"/","model":"claude-haiku-5-5","permissionMode":"default","tools":[]}'
while IFS= read -r frame; do
    case "$frame" in
        *background*) (sleep 300; :) > /dev/null 2>&1 & ;;
    esac
    case "$frame" in
        *'"type":"user"'*)
            printf '%s\n' '{"type":"assistant","message":{"id":"resumed","content":[{"type":"text","text":"resumed reply"}]},"parent_tool_use_id":null}'
            printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"result":"resumed reply","session_id":"00000000-0000-4000-8000-000000000091"}'
            ;;
    esac
done
"#;

pub(crate) fn run() {
    helpers::open_project(NAME, NAME, &[("editor.txt", "another tab\n")], |controller| {
        let root = helpers::root(NAME);
        // A `claude` inside the workspace never runs (E22), so the stand-in lives beside it.
        let program = ide_core::paths::home().join("agent-sleep-claude");
        if std::fs::write(&program, CLI)
            .and_then(|()| std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)))
            .is_err()
        {
            return give_up(NAME, "the stand-in is executable");
        }
        ide_ui_agent::probe::set_test_claude(program);
        let Some(tab) = ide_ui_agent::open_agent(&*controller, Agent::Claude, None) else {
            return give_up(NAME, "a Claude tab opens");
        };
        let key = tab.key;
        helpers::wait_until(
            move || {
                tab_of(key).is_some_and(|tab| ide_ui_agent::probe::tab(&tab).is_live() && tab.session_id().is_some())
            },
            move |ready| {
                if !ready {
                    return super::give_up_saying(NAME, "Claude initialized", super::helpers::tabs_said());
                }
                park(root, key);
            },
        );
    });
}

fn park(root: PathBuf, key: AgentKey) {
    let (Some(controller), Some(tab)) = (helpers::window_of(&root), tab_of(key)) else {
        return give_up(NAME, "the window and Claude tab are open");
    };
    let Some(pid) = stand_in(&controller) else {
        let server = controller.context().server().status().map(|status| status.pid);
        let below: Vec<_> = server
            .map(ide_core::system::children)
            .unwrap_or_default()
            .into_iter()
            .map(|pid| (pid, ide_core::system::name(i32::try_from(pid).unwrap_or(0))))
            .collect();
        return super::give_up_saying(
            NAME,
            "the stand-in is supervised",
            format!("server {server:?}, below {below:?}"),
        );
    };
    let before = physical_footprint(pid);
    controller.tabs().open_file(&root.join("editor.txt"));
    ide_ui_agent::probe::tab(&tab).check_parking_for_selftest();
    helpers::wait_until(
        move || {
            !ide_core::system::exists(pid)
                && tab_of(key).is_some_and(|tab| ide_ui_agent::probe::tab(&tab).is_parked_for_selftest())
        },
        move |parked| {
            check(
                "hidden idle Claude releases its process",
                parked,
                format!(
                    "agent physical footprint bytes before {before:?}, after {:?}",
                    physical_footprint(pid)
                ),
            );
            resume(root, key);
        },
    );
}

/// The process of the stand-in: in the app's supervisor, else below the server that runs the session (E289).
fn stand_in(controller: &crate::window::WindowController) -> Option<u32> {
    let own = Supervisor::global()
        .running()
        .into_iter()
        .find(|p| p.kind == ide_process::Kind::Agent)
        .map(|p| p.pid);
    own.or_else(|| {
        let server = controller.context().server().status()?.pid;
        let mut below = ide_core::system::children(server);
        let mut found = Vec::new();
        while let Some(pid) = below.pop() {
            below.extend(ide_core::system::children(pid));
            found.push(pid);
        }
        // The stand-in is a `/bin/sh` script, which macOS runs with bash; the server's other children, such as a
        // login shell asked for its environment, run the user's shell.
        found.into_iter().find(|pid| {
            matches!(
                ide_core::system::name(i32::try_from(*pid).unwrap_or(0)).as_deref(),
                Some("sh" | "bash")
            )
        })
    })
}

fn resume(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the parked tab is still open");
    };
    let started = Instant::now();
    tab.select();
    tab.set_draft("resume this session");
    tab.submit();
    helpers::wait_until(
        move || {
            tab_of(key).is_some_and(|tab| {
            tab.view_snapshot().entries(&ide_thread::Lane::Main).iter().any(|entry| {
                matches!(&entry.kind, ide_thread::EntryKind::AgentMessage(message) if message.markdown.contains("resumed reply"))
            })
        })
        },
        move |answered| {
            let resumed = std::fs::read_to_string(root.join("parking-args.txt")).is_ok_and(|args| {
                args.lines().any(|arg| {
                    // The server resumes a conversation it finds a transcript of; the stand-in writes none, so
                    // the server starts it again under the same id (E437).
                    arg == "--resume=00000000-0000-4000-8000-000000000091"
                        || arg == "--session-id=00000000-0000-4000-8000-000000000091"
                })
            });
            check(
                "the next prompt resumes the same Claude session",
                answered && resumed,
                format!(
                    "{} ms to a reply from the stand-in, answered {answered}, args {:?}",
                    started.elapsed().as_millis(),
                    std::fs::read_to_string(root.join("parking-args.txt")).unwrap_or_default()
                ),
            );
            background(root, key);
        },
    );
}

/// How often the stand-in started.
fn starts(root: &std::path::Path) -> usize {
    std::fs::read_to_string(root.join("parking-args.txt"))
        .unwrap_or_default()
        .matches("--output-format")
        .count()
}

/// The sandbox switch starts the session again, so it asks first while a command runs in the background.
fn background(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the resumed tab is open");
    };
    let replies = move || {
        tab_of(key).map_or(0, |tab| {
            let thread = tab.view_snapshot();
            let entries = thread.entries(&ide_thread::Lane::Main).iter();
            entries
                .filter(|entry| matches!(&entry.kind, ide_thread::EntryKind::AgentMessage(_)))
                .count()
        })
    };
    let before = replies();
    tab.set_draft("run something in the background");
    tab.submit();
    helpers::wait_until(
        move || replies() > before && tab_of(key).is_some_and(|tab| tab.status() == ide_thread::Status::Idle),
        move |answered| {
            let Some(tab) = tab_of(key).filter(|_| answered) else {
                return give_up(NAME, "the command in the background started");
            };
            let started = starts(&root);
            let asked = helpers::answer_alert_saying(question(), objc2_app_kit::NSAlertSecondButtonReturn);
            tab.toggle_sandbox();
            helpers::wait_until(
                move || asked.get(),
                move |asked| {
                    check(
                        "the sandbox switch asks while a command runs in the background",
                        asked,
                        "",
                    );
                    let live = tab_of(key).is_some_and(|tab| ide_ui_agent::probe::tab(&tab).is_live());
                    check(
                        "declined, the session and its command run on",
                        live && starts(&root) == started,
                        format!("live {live}, {started} starts, now {}", starts(&root)),
                    );
                    agreed(root, key, started);
                },
            );
        },
    );
}

fn question() -> String {
    splat_i18n::t("Sitzung neu starten? Befehle und Agenten, die im Hintergrund noch laufen, enden dabei.").to_owned()
}

fn agreed(root: PathBuf, key: AgentKey, started: usize) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the tab is still open");
    };
    let asked = helpers::answer_alert_saying(question(), objc2_app_kit::NSAlertFirstButtonReturn);
    tab.toggle_sandbox();
    let probe = root.clone();
    helpers::wait_until(
        move || starts(&probe) > started && tab_of(key).is_some_and(|tab| ide_ui_agent::probe::tab(&tab).is_live()),
        move |again| {
            check(
                "agreed, the session starts again with the sandbox",
                again && asked.get(),
                "",
            );
            rest(root, key);
        },
    );
}

/// A tab out of view whose session its server keeps asleep rests on it, and joins it again once something else woke it
/// (E453).
fn rest(root: PathBuf, key: AgentKey) {
    let (Some(controller), Some(tab)) = (helpers::window_of(&root), tab_of(key)) else {
        return give_up(NAME, "the window and Claude tab are still open");
    };
    let started = starts(&root);
    let shown = tab.view_snapshot().entries(&ide_thread::Lane::Main).len();
    controller.tabs().open_file(&root.join("editor.txt"));
    let rests = ide_server_sessions::probe::rest_on_the_only_session(&**controller.context(), tab.view_snapshot());
    let kept = tab.view_snapshot().entries(&ide_thread::Lane::Main).len();
    check(
        "a tab out of view rests on its sleeping session and keeps showing the conversation",
        rests == Ok(true) && !ide_ui_agent::probe::tab(&tab).is_live() && shown > 0 && kept == shown,
        format!("{rests:?}, {shown} entries, now {kept}"),
    );
    helpers::wait_until(
        move || tab_of(key).is_some_and(|tab| ide_ui_agent::probe::tab(&tab).is_live()),
        move |joined| {
            check(
                "it joins the session again once something else woke it, without a second agent",
                joined && starts(&root) == started,
                format!("live {joined}, {started} starts, now {}", starts(&root)),
            );
            finish(NAME);
        },
    );
}
