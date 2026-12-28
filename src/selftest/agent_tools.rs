//! The `agent-tools` scenario: an agent of the app, a stand-in for Claude, gets the app's tools as it starts and uses
//! them over the socket its program would. It sees its own workspace unasked; starting another agent asks the user on a
//! card in its thread, for good, and that one opens beside, in the mode of its starter, counted in the Agents panel; a
//! command in a terminal the user refuses does not run; its browser uses a page of this Mac in a tab behind the one in
//! front, and a site the user refuses does not open. At last it hands its own task over to another agent.

pub(super) mod steps;

use std::cell::Cell;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;
use ide_mcp::client::Client;
use ide_mcp::link::{Outcome, Part};
use ide_thread::{EntryKind, Lane};
use ide_ui_agent::{Agent, AgentKey, Reply};
use ide_ui_common::workspace_host::{AsWorkspace, Tabs};
use objc2::{MainThreadMarker, sel};
use serde_json::{Value, json};
use splat_i18n::tf;

use super::agent::{picture, tab_of};
use super::settings_pages::control;
use super::{check, finish, give_up, helpers};
use crate::window::Panel;

const NAME: &str = "agent-tools";
/// The options of the server's cards, which offer to allow for good only where that is possible.
pub(crate) const ALWAYS: usize = 1;
const DENY: usize = 2;
const DENY_WITHOUT_ALWAYS: usize = 1;

/// A prompt with `work` runs until it is interrupted.
const CLI: &str = r#"#!/bin/sh
printf '%s\n' "$@" >> tools-args.txt
session="00000000-0000-4000-8000-0000000000$$"
printf '{"type":"system","subtype":"init","session_id":"%s","cwd":"/","model":"claude-haiku-5-5","permissionMode":"default","tools":[]}\n' "$session"
while IFS= read -r frame; do
    case "$frame" in
        *interrupt*)
            printf '{"type":"result","subtype":"success","is_error":false,"result":"stopped","session_id":"%s"}\n' "$session"
            ;;
        *work*) ;;
        *through*)
            sh through.sh > through.txt 2>&1
            printf '{"type":"result","subtype":"success","is_error":false,"result":"done","session_id":"%s"}\n' "$session"
            ;;
        *'"type":"user"'*)
            printf '{"type":"result","subtype":"success","is_error":false,"result":"done","session_id":"%s"}\n' "$session"
            ;;
    esac
done
"#;

/// The scenario's folder with the tab of the agent that calls.
#[derive(Clone)]
pub(crate) struct Stage {
    /// The scenario it belongs to.
    name: &'static str,
    pub(super) root: PathBuf,
    key: AgentKey,
    pub(super) thread: String,
    /// The thread the agent started, as it was told its id.
    led: String,
}

pub(crate) fn run() {
    begin(NAME, &[], looks_around);
}

/// Opens a project with `more` files for scenario `name` whose agent, a stand-in, can call the tools; `then` goes on with it.
pub(crate) fn begin(name: &'static str, more: &[(&str, &str)], then: fn(Stage)) {
    let files = [&[("notes.txt", "notes\n")], more].concat();
    helpers::open_project(name, name, &files, move |controller| {
        let root = helpers::root(name);
        // A `claude` inside the workspace never runs, so the stand-in lives beside it.
        let folder = ide_core::paths::home().join("stand-ins");
        let program = folder.join("claude");
        if std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(&program, CLI))
            .and_then(|()| std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)))
            .is_err()
        {
            return give_up(name, "the stand-in is executable");
        }
        ide_ui_agent::probe::set_test_claude(program);
        let installed = crate::mcp::folder().join(ide_mcp::PROGRAM);
        helpers::wait_until(
            move || installed.is_file(),
            move |installed| {
                check("the tools' program lies where agents start it", installed, "");
                let Some(tab) = ide_ui_agent::open_agent(&ide_ui_agent::state(), &*controller, Agent::Claude, None)
                else {
                    return give_up(name, "a Claude tab opens");
                };
                let stage = Stage {
                    name,
                    root,
                    key: tab.key,
                    thread: tab.thread_id().as_str().to_owned(),
                    led: String::new(),
                };
                let started = stage.clone();
                helpers::wait_until(
                    move || {
                        let live = tab_of(started.key).is_some_and(|tab| ide_ui_agent::probe::tab(&tab).is_live());
                        live && !args(&started).is_empty()
                    },
                    move |live| {
                        if !live {
                            return give_up(name, "the stand-in starts");
                        }
                        then(stage);
                    },
                );
            },
        );
    });
}

/// How long a tool may take: a language server indexes the project first, on a busy Mac far longer than on a calm one.
const ANSWER: std::time::Duration = std::time::Duration::from_secs(120);

/// Calls the tool `name` as the agent of `stage` does, off the main thread; `then` hears its outcome.
pub(crate) fn call(stage: &Stage, name: &'static str, arguments: Value, then: impl FnOnce(bool, String) + 'static) {
    let scenario = stage.name;
    let told: Arc<Mutex<Option<Outcome>>> = Arc::default();
    let answer = Arc::clone(&told);
    let client = Client::new(&crate::mcp::folder(), &stage.thread, &stage.root);
    let started = crate::util::spawn("selftest-agent", move || {
        let outcome = client.call(name, arguments, &|| false);
        *answer.lock_ignoring_poison() = Some(outcome);
    });
    if started.is_err() {
        return give_up(scenario, "a thread calls the tools");
    }
    helpers::wait_for_within(
        ANSWER,
        move || told.lock_ignoring_poison().take(),
        move |outcome| {
            let Some(outcome) = outcome else {
                return super::give_up_saying(scenario, "a tool answers", name.to_owned());
            };
            let text = outcome.parts.iter().map(|part| match part {
                Part::Text(text) => text.clone(),
                Part::Picture { media_type, base64 } => format!("{media_type} {}", base64.len()),
            });
            then(!outcome.failed, text.collect::<Vec<_>>().join("\n"));
        },
    );
}

fn args(stage: &Stage) -> String {
    std::fs::read_to_string(stage.root.join("tools-args.txt")).unwrap_or_default()
}

/// The modes the stand-ins were started in, one after the other.
fn modes_of(stage: &Stage) -> Vec<String> {
    args(stage)
        .lines()
        .filter(|arg| arg.starts_with("--permission-mode"))
        .map(str::to_owned)
        .collect()
}

fn looks_around(stage: Stage) {
    let given = args(&stage);
    check(
        "the agent starts with the app's tools for its thread",
        given.contains("--mcp-config") && given.contains(ide_mcp::PROGRAM) && given.contains(&stage.thread),
        &given,
    );
    let next = stage.clone();
    call(&stage, "workspaces", json!({}), move |fine, text| {
        check(
            "it sees its workspace and thread unasked",
            fine && text.contains(&next.root.display().to_string())
                && text.contains(&next.thread)
                && helpers::no_alert(),
            &text,
        );
        goes_through(next);
    });
}

/// The stand-in starts the program as a real agent does and speaks MCP with it.
fn goes_through(stage: Stage) {
    let program = crate::mcp::folder().join(ide_mcp::PROGRAM);
    let asks = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stand-in", "version": "1"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "workspaces", "arguments": {}}}),
    ];
    let lines: String = asks.iter().map(|ask| format!("printf '%s\\n' '{ask}'; ")).collect();
    let script = format!(
        "({lines} sleep 3) | '{}' {} {}\n",
        program.display(),
        ide_mcp::THREAD_ARG,
        stage.thread
    );
    let Some(tab) = tab_of(stage.key).filter(|_| std::fs::write(stage.root.join("through.sh"), script).is_ok()) else {
        return give_up(NAME, "the stand-in can be asked");
    };
    tab.set_draft("through");
    tab.submit();
    let told = stage.root.join("through.txt");
    let answers = move || std::fs::read_to_string(&told).unwrap_or_default();
    let look = answers.clone();
    helpers::wait_until(
        move || look().contains("\"id\":3"),
        move |_| {
            let text = answers();
            check(
                "the program hands the agent the tools and a call's answer",
                text.contains("start_thread") && text.contains("\"id\":3") && text.contains(&stage.thread),
                &text,
            );
            starts_another(stage);
        },
    );
}

/// The name the questions give the agent.
pub(crate) fn asker(stage: &Stage) -> String {
    tab_of(stage.key).map(|tab| tab.title()).unwrap_or_default()
}

/// Answers the card that asks `title` in the agent's thread with its option `option` once it is drawn, after a picture
/// named `name`; the cell tells whether it did.
pub(crate) fn answers(stage: &Stage, title: String, option: usize, name: &'static str) -> Rc<Cell<bool>> {
    let answered = Rc::new(Cell::new(false));
    let (seen, stage) = (Rc::clone(&answered), stage.clone());
    helpers::wait_for(
        move || waiting(stage.key, &title),
        move |entry| {
            let Some(entry) = entry else { return };
            helpers::when_drawn(stage.root, move |root| {
                if let Some(controller) = helpers::window_of(&root) {
                    picture(&controller, name);
                }
                let took =
                    tab_of(stage.key).map(|tab| ide_ui_agent::answer_request(&tab, entry, Reply::Permission(option)));
                seen.set(matches!(took, Some(Ok(()))));
            });
        },
    );
    answered
}

/// The entry of the card that asks `title` in the tab `key`.
fn waiting(key: AgentKey, title: &str) -> Option<u64> {
    let thread = tab_of(key)?.snapshot();
    let waits = thread.pending_requests();
    let card = waits.iter().find(
        |entry| matches!(&entry.kind, EntryKind::PermissionRequest(card) if card.title.as_deref() == Some(title)),
    )?;
    Some(card.id.get())
}

fn starts_another(stage: Stage) {
    let title = tf("Darf „{}“ in „{}“ andere Agenten starten?", &[&asker(&stage), NAME]);
    let asked = answers(&stage, title, ALWAYS, "agent-tools-question");
    let next = stage.clone();
    let prompt = json!({"agent": "claude", "prompt": "work"});
    call(&stage, "start_thread", prompt, move |fine, text| {
        check("starting another agent asks in the thread", asked.get(), "");
        check("the other agent starts", fine, &text);
        let led = (text.strip_prefix("Started thread ")).and_then(|rest| rest.split(' ').next());
        let next = Stage {
            led: led.unwrap_or_default().to_owned(),
            ..next
        };
        let state = ide_ui_agent::state();
        let (counted, stand_ins) = (Rc::clone(&state), next.clone());
        helpers::wait_until(
            move || ide_ui_agent::led_working(&counted).len() == 1 && modes_of(&stand_ins).len() == 2,
            move |works| {
                let Some(controller) = helpers::window_of(&next.root) else {
                    return give_up(NAME, "the window is open");
                };
                let front = controller.as_workspace().selected_tab();
                let own = tab_of(next.key).and_then(|tab| tab.tab());
                check(
                    "it works in a tab behind the one in front",
                    works && front.is_some() && front == own,
                    format!("works {works}, front {front:?}, own {own:?}"),
                );
                let modes = modes_of(&next);
                check(
                    "it starts in the mode of its starter",
                    modes.last().is_some_and(|mode| mode == "--permission-mode=default"),
                    format!("{modes:?}"),
                );
                controller.sidebar().activate_panel(Panel::Agents);
                helpers::when_drawn(next.root.clone(), move |_| {
                    if let Some(controller) = helpers::window_of(&next.root) {
                        picture(&controller, "agent-tools");
                    }
                    is_refused(next);
                });
            },
        );
    });
}

fn is_refused(stage: Stage) {
    let title = tf("Darf „{}“ in „{}“ einen Befehl ausführen?", &[&asker(&stage), NAME]);
    let asked = answers(&stage, title, DENY_WITHOUT_ALWAYS, "agent-tools-command");
    let next = stage.clone();
    let command = json!({"command": "touch ran.txt"});
    call(&stage, "run_in_terminal", command, move |fine, text| {
        check(
            "a command the user refuses does not run",
            asked.get() && !fine && !next.root.join("ran.txt").exists(),
            &text,
        );
        browses(next);
    });
}

/// The page the agent's browser uses, as a development server of the project gives it.
const PAGE: &str = r#"<!doctype html><title>Shop</title><h1>Orders</h1>
<label>Name <input id=name></label>
<button onclick="document.title = 'Saved'; document.querySelector('h1').textContent = 'Hello ' + document.querySelector('#name').value; console.error('no stock')">Save</button>
<iframe src="https://frame.invalid/"></iframe>"#;

fn serve() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // WebKit may open a connection ahead and send nothing on it, which must not hold up the page.
            std::thread::spawn(move || give_page(stream));
        }
    });
    Ok(port)
}

fn give_page(mut stream: TcpStream) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    while lines.next().transpose()?.is_some_and(|line| !line.is_empty()) {}
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
        PAGE.len()
    )
}

fn browses(stage: Stage) {
    let url = match serve() {
        Ok(port) => format!("http://127.0.0.1:{port}/"),
        Err(error) => return super::give_up_saying(NAME, "the page server starts", error.to_string()),
    };
    let next = stage.clone();
    call(&stage, "browser_open", json!({ "url": url }), move |fine, text| {
        check(
            "its browser opens a page of this Mac unasked",
            fine && text.contains("Shop") && helpers::no_alert(),
            &text,
        );
        let last = next.clone();
        call(&next, "browser_read", json!({}), move |fine, text| {
            let (field, button) = (element(&text, "Name"), element(&text, "Save"));
            check(
                "it reads the page and its elements",
                fine && text.contains("Orders") && field.is_some() && button.is_some(),
                &text,
            );
            fills_in(last, field.unwrap_or_default(), button.unwrap_or_default());
        });
    });
}

/// The id of the element `name` in what the page reads as, such as `[e2] button "Save"`.
fn element(text: &str, name: &str) -> Option<String> {
    let line = text
        .lines()
        .find(|line| line.contains("[e") && line.contains(&format!("\"{name}\"")))?;
    let (_, rest) = line.split_once('[')?;
    rest.split_once(']').map(|(id, _)| id.to_owned())
}

fn fills_in(stage: Stage, field: String, button: String) {
    let next = stage.clone();
    let typed = json!({"element": field, "text": "Ada"});
    call(&stage, "browser_type", typed, move |fine, text| {
        check("it fills in a field", fine, &text);
        let last = next.clone();
        call(&next, "browser_click", json!({"element": button}), move |fine, text| {
            check("it presses a button", fine && text.contains("Saved"), &text);
            let end = last.clone();
            call(&last, "browser_read", json!({}), move |fine, text| {
                check(
                    "the page did what it was asked",
                    fine && text.contains("Hello Ada"),
                    &text,
                );
                looks(end);
            });
        });
    });
}

fn looks(stage: Stage) {
    let next = stage.clone();
    call(&stage, "browser_console", json!({}), move |fine, text| {
        check("it reads the page's console", fine && text.contains("no stock"), &text);
        check(
            "a frame of another site stays empty without a question",
            text.contains("https://frame.invalid") && helpers::no_alert(),
            &text,
        );
        let last = next.clone();
        call(&next, "browser_screenshot", json!({}), move |fine, text| {
            check(
                "it takes a picture of the page",
                fine && text.starts_with("image/png"),
                &text,
            );
            shows_its_tab(last);
        });
    });
}

fn shows_its_tab(stage: Stage) {
    let Some(controller) = helpers::window_of(&stage.root) else {
        return give_up(NAME, "the window is open");
    };
    let workspace = controller.as_workspace();
    let front = workspace.selected_tab();
    let Some(browser) = workspace.tab_with_key(&format!("agent-browser:{}", stage.thread)) else {
        return give_up(NAME, "the browser has a tab");
    };
    check("its tab opens behind the one in front", front != Some(browser), "");
    workspace.select_tab_by_id(browser);
    helpers::when_drawn(stage.root.clone(), move |_| {
        if let Some(controller) = helpers::window_of(&stage.root) {
            picture(&controller, "agent-tools-browser");
            if let Some(front) = front {
                controller.as_workspace().select_tab_by_id(front);
            }
        }
        stays_out(stage);
    });
}

fn stays_out(stage: Stage) {
    let site = "https://shop.invalid";
    let title = tf("Darf „{}“ im Browser {} öffnen?", &[&asker(&stage), site]);
    let asked = answers(&stage, title, DENY, "agent-tools-site");
    let next = stage.clone();
    call(&stage, "browser_open", json!({ "url": site }), move |fine, text| {
        check("a site the user refuses does not open", asked.get() && !fine, &text);
        stops_all(next);
    });
}

fn hands_over(stage: Stage) {
    let before: Vec<AgentKey> = ide_ui_agent::all(&ide_ui_agent::state())
        .iter()
        .map(|tab| tab.key)
        .collect();
    let task = json!({"agent": "claude", "summary": "The form saves; the tests are missing."});
    call(&stage.clone(), "hand_over", task, move |fine, text| {
        check("the agent hands its task over", fine, &text);
        let taker = move || {
            ide_ui_agent::all(&ide_ui_agent::state())
                .into_iter()
                .find(|tab| !before.contains(&tab.key))
        };
        let got = move || {
            let thread = taker()?.view_snapshot();
            thread.entries(&Lane::Main).iter().find_map(|entry| match &entry.kind {
                EntryKind::UserMessage(message) => Some(message.text.clone()),
                _ => None,
            })
        };
        let told = got.clone();
        helpers::wait_until(
            move || got().is_some(),
            move |_| {
                let text = told().unwrap_or_default();
                let handed = tab_of(stage.key).is_some_and(|tab| ide_ui_agent::probe::handed_to(&tab).is_some());
                check("the thread before says who took it", handed, "");
                check(
                    "the other agent gets the task, the conversation and the summary",
                    text.contains("the tests are missing") && text.contains("through"),
                    &text,
                );
                helpers::when_drawn(stage.root, |root| {
                    if let Some(controller) = helpers::window_of(&root) {
                        picture(&controller, "agent-tools-handed-over");
                    }
                    shows_settings();
                });
            },
        );
    });
}

fn shows_settings() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    ide_ui_settings::probe::show_agents(mtm);
    helpers::wait_until(
        || control(sel!(ideAgentsToolsToggled:), Some(0)).is_some(),
        |shown| {
            check("the settings have the tools' switches", shown, "");
            if let Some(switch) = control(sel!(ideAgentsToolsToggled:), Some(0)) {
                let mut around = switch.bounds();
                around.origin.y -= 260.0;
                around.size.height += 520.0;
                switch.scrollRectToVisible(around);
            }
            if let Some(window) = ide_ui_settings::probe::window() {
                super::snapshot(&window, "agent-tools-settings");
            }
            finish(NAME);
        },
    );
}

fn stops_all(stage: Stage) {
    let state = ide_ui_agent::state();
    if ide_ui_agent::led_working(&state).is_empty() {
        return give_up(NAME, "the other agent still works");
    }
    let thread = json!({"thread": stage.led});
    call(&stage.clone(), "stop_thread", thread, move |fine, text| {
        check("the agent stops the one it started", fine, &text);
        helpers::wait_until(
            move || ide_ui_agent::led_working(&state).is_empty(),
            move |stopped| {
                check("it stops", stopped, "");
                hands_over(stage);
            },
        );
    });
}
