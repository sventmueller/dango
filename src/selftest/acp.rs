//! The `acp` scenario: AI tabs with agents over ACP, played by the test agent of `ide_acp`, which is this program
//! started with `IDE_ACP_TEST_AGENT`. No agent installed on the Mac ever starts: every launch is the test agent or
//! nothing, and the registry is a fixture.

use std::path::PathBuf;
use std::time::Duration;

use ide_thread::{EntryKind, Lane, Notice, Status};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAlertFirstButtonReturn, NSAppearanceNameAqua, NSAppearanceNameDarkAqua};

use ide_ui_agent::AgentKey;
use splat_i18n::t;

use super::agent::{appearance, controller_of, picture, tab_of, view_picture, when_drawn};
use super::{check, finish, give_up, give_up_saying, helpers};
use crate::util::constant;
use crate::window::Panel;

const NAME: &str = "acp";
const PROJECT: &str = "acp-project";
const REGISTRY: &str = include_str!("../../crates/ide-acp/tests/fixtures/registry.json");

/// The places of the agents in the "+" menu.
const CODEX: usize = 0;
const GEMINI: usize = 1;
const OPENCODE: usize = 3;

/// The name of the agent that stands in for Claude.
const OVER_ACP: &str = "Claude (ACP)";

fn test_launch(scenario: &str, root: &PathBuf) -> Option<ide_acp::Launch> {
    let program = std::env::current_exe().ok()?;
    Some(ide_acp::Launch::new(
        "test",
        "Test",
        program,
        Vec::new(),
        vec![
            ("IDE_ACP_TEST_AGENT".into(), scenario.into()),
            ("PATH".into(), "/usr/bin:/bin".into()),
        ],
        root,
    ))
}

/// Calls `then` once `ready` holds; after `limit` it fails `what` and ends the scenario.
fn wait(what: &'static str, limit: Duration, ready: impl Fn() -> bool + 'static, then: impl FnOnce() + 'static) {
    helpers::wait_within(limit, ready, move |ok| {
        if ok {
            then();
        } else {
            let tabs = ide_ui_agent::all(&ide_ui_agent::state());
            let said: Vec<String> = tabs
                .iter()
                .map(|t| {
                    format!(
                        "{:?} {:?}",
                        ide_ui_agent::probe::tab(t).problem_name(),
                        ide_ui_agent::probe::tab(t).problem_texts()
                    )
                })
                .collect();
            give_up_saying(NAME, what, format!("waited in vain: {said:?}"));
        }
    });
}

fn soon(what: &'static str, ready: impl Fn() -> bool + 'static, then: impl FnOnce() + 'static) {
    wait(what, Duration::from_secs(15), ready, then);
}

pub(crate) fn run() {
    if let Ok(register) = ide_acp::Register::parse(REGISTRY) {
        ide_ui_agent::probe::set_test_register(register);
    }
    let made = helpers::make_project(PROJECT, &[("README.md", "# ACP project\n")]);
    ide_ui_agent::probe::set_test_launch(made.ok().and_then(|root| test_launch("basic", &root)));
    helpers::open_project(NAME, PROJECT, &[], |controller| {
        let root = helpers::root(PROJECT);
        let names: Vec<String> = ide_ui_agent::preset_menu().into_iter().map(|(n, _)| n).collect();
        check(
            "the new tab menu offers the ACP agents",
            names == ["Codex", "Gemini", "Antigravity", "OpenCode"],
            names.join(", "),
        );
        let Some(tab) = ide_ui_agent::open_preset(&ide_ui_agent::state(), &controller, GEMINI) else {
            return give_up(NAME, "the AI tab opens");
        };
        let key = tab.key;
        soon(
            "the ACP session opens",
            move || {
                tab_of(key).is_some_and(|t| {
                    ide_ui_agent::probe::tab(&t).is_live()
                        && ide_ui_agent::probe::tab(&t)
                            .acp_capabilities()
                            .is_some_and(|c| !c.modes.is_empty())
                })
            },
            move || ready(root, key),
        );
    });
}

/// The session is open: what the agent offers shows in the composer.
fn ready(root: PathBuf, key: AgentKey) {
    let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
        return give_up(NAME, "the folder's window and the AI tab are open");
    };
    check(
        "the tab runs the agent it was opened with",
        ide_ui_agent::probe::tab(&tab).agent_name() == "Gemini",
        ide_ui_agent::probe::tab(&tab).agent_name(),
    );
    let (model, mode, _) = ide_ui_agent::probe::tab(&tab).pills();
    check(
        "the pills show the agent's model and mode",
        model == "Fast" && mode == "Ask",
        format!("{model} / {mode}"),
    );
    for part in [
        ide_ui_agent::work::Part::Subagents,
        ide_ui_agent::work::Part::Background,
    ] {
        let (tip, enabled, _) = ide_ui_agent::probe::tab(&tab).work_button(part);
        check(
            "the head's subagent and background buttons are unavailable for an agent that reports neither",
            !enabled && tip.starts_with("Gemini meldet keine"),
            tip,
        );
    }
    picture(&controller, "acp-ready");
    ide_ui_agent::probe::tab(&tab).type_and_send("list the files");
    soon(
        "the agent asks for permission",
        move || tab_of(key).is_some_and(|t| t.snapshot().pending_requests().len() == 1),
        move || permission(root, key),
    );
}

fn permission(root: PathBuf, key: AgentKey) {
    let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
        return give_up(NAME, "the folder's window and the AI tab are open");
    };
    let thread = tab.snapshot();
    let request = thread.pending_requests().first().map(|e| (e.id.get(), e.kind.clone()));
    let Some((id, EntryKind::PermissionRequest(_))) = request else {
        return give_up(NAME, "the request is a permission");
    };
    when_drawn(root, move |root| {
        let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
            return give_up(NAME, "the folder's window and the AI tab are open");
        };
        picture(&controller, "acp-permission");
        ide_ui_agent::probe::tab(&tab).permission(id, ide_ui_agent::probe::ALLOW_ONCE);
        soon(
            "the turn ends after the permission",
            move || {
                tab_of(key).is_some_and(|t| {
                    let thread = t.snapshot();
                    thread.status() == Status::Idle && thread.title() == "Listing files"
                })
            },
            move || done(root, key),
        );
    });
    drop(controller);
}

/// The turn is over: its cards, the to-dos, the usage and the title.
fn done(root: PathBuf, key: AgentKey) {
    let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
        return give_up(NAME, "the folder's window and the AI tab are open");
    };
    let seen = ide_ui_agent::probe::tab(&tab).inspect();
    check(
        "the agent's plan, title and cost show",
        seen.title == "Listing files" && seen.status.iter().any(|s| s.contains('$')),
        format!("{} | {}", seen.title, seen.status.join(" | ")),
    );
    let (activity, _) = ide_ui_activity::probe::inspect(crate::window::app().activity(), controller.handle().id());
    ide_ui_activity::probe::close(crate::window::app().activity());
    check(
        "the activity view lists the ACP session",
        activity.iter().any(|l| l.starts_with("Listing files")),
        activity.join(" | "),
    );
    ide_ui_agent::probe::timeline(&tab).scroll_to_end();
    when_drawn(root, move |root| {
        let Some(controller) = controller_of(&root) else {
            return give_up(NAME, "the folder's window is open");
        };
        picture(&controller, "acp-done");
        appearance(&controller, constant!(NSAppearanceNameDarkAqua));
        when_drawn(root, move |root| {
            let Some(controller) = controller_of(&root) else {
                return give_up(NAME, "the folder's window is open");
            };
            picture(&controller, "acp-dark");
            appearance(&controller, constant!(NSAppearanceNameAqua));
            code_rewind(root, key);
        });
    });
    drop(controller);
}

/// Taking the code back to before an ACP prompt: the app's own checkpoint, with the question about the user's own
/// changes since.
fn code_rewind(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let edited = root.join(ide_acp::test_agent::EDITED.0);
    check(
        "a checkpoint was taken before the ACP prompt",
        ide_ui_agent::probe::tab(&tab).checkpoint_count() == 1,
        format!("{}", ide_ui_agent::probe::tab(&tab).checkpoint_count()),
    );
    check(
        "the agent's edit is in the folder",
        edited.is_file(),
        edited.display().to_string(),
    );
    let prompt = tab.snapshot().entries(&Lane::Main).iter().find_map(|e| match &e.kind {
        EntryKind::UserMessage(m) if m.message_id.is_some() => Some(e.id.get()),
        _ => None,
    });
    let Some(prompt) = prompt else {
        return give_up(NAME, "the ACP prompt has the app's id");
    };
    let choices = ide_ui_agent::probe::tab(&tab).rewind_titles(prompt);
    check(
        "an ACP prompt offers only the code rewind",
        choices == ["Code auf den Stand vor dieser Nachricht"],
        choices.join(", "),
    );
    soon(
        "the turn's checkpoint is finished",
        move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).finished_checkpoints() == 1),
        move || {
            let readme = root.join("README.md");
            let _ = std::fs::write(&readme, "# Changed by hand\n");
            ide_ui_agent::probe::answer_alerts(&[NSAlertFirstButtonReturn, NSAlertFirstButtonReturn]);
            if let Some(tab) = tab_of(key) {
                ide_ui_agent::probe::tab(&tab).rewind(prompt, 2);
            }
            soon(
                "the agent's edit is taken back",
                move || !edited.exists() && ide_ui_agent::probe::alerts_seen().len() == 2,
                move || {
                    let seen = ide_ui_agent::probe::alerts_seen();
                    check(
                        "rewinding asks about the user's own changes",
                        seen.first().is_some_and(|q| q.contains("selbst geändert"))
                            && seen.get(1).is_some_and(|q| q == "Code zurückgespult"),
                        seen.join(" | "),
                    );
                    let kept = std::fs::read_to_string(&readme).unwrap_or_default();
                    check("the user's own change stays", kept == "# Changed by hand\n", kept);
                    options(root, key);
                },
            );
        },
    );
}

/// Model, mode and the sandbox, as the composer's pills change them.
fn options(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    ide_ui_agent::probe::tab(&tab).choose_option("model", "deep");
    ide_ui_agent::probe::tab(&tab).choose_mode("code");
    soon(
        "the agent takes the new model and mode",
        move || {
            tab_of(key).is_some_and(|t| {
                ide_ui_agent::probe::tab(&t).pills().0 == "Deep" && ide_ui_agent::probe::tab(&t).pills().1 == "Code"
            })
        },
        move || {
            check("the pills follow the agent's model and mode", true, "");
            let Some(tab) = tab_of(key) else {
                return give_up(NAME, "the AI tab is open");
            };
            tab.toggle_sandbox();
            soon(
                "the session starts again with the sandbox",
                move || {
                    tab_of(key).is_some_and(|t| {
                        ide_ui_agent::probe::tab(&t).is_live()
                            && ide_ui_agent::probe::tab(&t).pills().2.starts_with("Sandbox an")
                    })
                },
                move || {
                    check("the sandbox restarts the agent with its switch", true, "");
                    remembered(root, key);
                },
            );
        },
    );
}

/// A new session of the agent starts with the model and mode picked in the first.
fn remembered(root: PathBuf, key: AgentKey) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    let Some(second) = ide_ui_agent::open_preset(&ide_ui_agent::state(), &controller, GEMINI) else {
        return give_up(NAME, "the AI tab opens");
    };
    let other = second.key;
    soon(
        "a new session takes the model and mode picked last",
        move || {
            tab_of(other).is_some_and(|t| {
                ide_ui_agent::probe::tab(&t).is_live()
                    && ide_ui_agent::probe::tab(&t).pills().0 == "Deep"
                    && ide_ui_agent::probe::tab(&t).pills().1 == "Code"
            })
        },
        move || {
            check(
                "a new session of the agent starts with the model and mode picked last",
                true,
                "",
            );
            if let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(other))
                && let Some(id) = controller.tabs().with_key(&tab.tab_key())
            {
                controller.tabs().close(id);
            }
            cancel(root, key);
        },
    );
}

fn cancel(root: PathBuf, key: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    ide_ui_agent::probe::tab(&tab).type_and_send("go slow");
    soon(
        "the slow turn streams",
        move || {
            tab_of(key).is_some_and(|t| {
                t.snapshot()
                    .entries(&Lane::Main)
                    .iter()
                    .any(|e| matches!(&e.kind, EntryKind::AgentMessage(m) if m.markdown == "Working on it"))
            })
        },
        move || {
            if let Some(tab) = tab_of(key) {
                tab.stop_turn(ide_ui_agent::Stop::Button);
            }
            soon(
                "the turn stops",
                move || tab_of(key).is_some_and(|t| t.snapshot().status() == Status::Idle),
                move || {
                    let stopped = tab_of(key).is_some_and(|t| {
                        let thread = t.snapshot();
                        matches!(
                            thread.entries(&Lane::Main).last().map(|e| &e.kind),
                            Some(EntryKind::Notice(Notice::Interrupted))
                        )
                    });
                    check("stopping cancels the agent's turn", stopped, "");
                    panel(root);
                },
            );
        },
    );
}

/// The panel lists the session with its agent and offers the agents that are ready; the settings' Agents tab lists
/// every agent's state and the registry.
fn panel(root: PathBuf) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    controller.sidebar().activate_panel(Panel::Agents);
    let seen = ide_ui_agent::probe::panel::inspect(&controller);
    let rows = seen.as_ref().map(|s| s.rows.clone()).unwrap_or_default();
    check(
        "the session list shows the agent's session as an AI session, without the agent's name",
        rows.iter().any(|(kind, _, _)| *kind == "AI") && !rows.iter().any(|(_, _, title)| title.contains("Gemini")),
        format!("{rows:?}"),
    );
    let offered = seen.map(|s| s.new_session).unwrap_or_default();
    check(
        "a new session offers the agents that are ready, not Gemini any more, and the way to manage them",
        offered.iter().any(|t| t == "Codex")
            && !offered.iter().any(|t| t == "Gemini")
            && offered.last().map(String::as_str) == Some(t("Agenten verwalten …")),
        offered.join(" | "),
    );
    when_drawn(root, move |root| {
        let Some(controller) = controller_of(&root) else {
            return give_up(NAME, "the folder's window is open");
        };
        picture(&controller, "acp-panel");
        ide_ui_settings::probe::show_agents(MainThreadMarker::from(&*controller));
        let looked = || {
            ide_ui_settings::probe::agents_lines()
                .iter()
                .any(|l| l.starts_with("Codex Bereit"))
        };
        helpers::wait_until(looked, move |_| {
            settings_list_the_agents();
            helpers::wait_until(
                || ide_ui_settings::probe::window().is_some_and(|w| w.isVisible()),
                move |_| registry(root),
            );
        });
    });
}

fn settings_list_the_agents() {
    let lines = ide_ui_settings::probe::agents_lines();
    check(
        "the settings list every offered agent's state, not Gemini any more, and the loaded registry",
        lines.iter().any(|l| l.starts_with("Codex Bereit"))
            && !lines.iter().any(|l| l.starts_with("Gemini"))
            && lines.iter().any(|l| l.starts_with("Codex über ACP"))
            && lines.iter().any(|l| l.starts_with("Claude über ACP"))
            && lines.iter().any(|l| l.starts_with("ACP-Register 9 Agenten")),
        lines.join(" | "),
    );
}

/// The registry's window from the settings' Agents tab; "Tab schließen" closes it in front of the folder's window,
/// then the settings.
fn registry(root: PathBuf) {
    if let Some(window) = ide_ui_settings::probe::window() {
        super::snapshot(&window, "acp-agents");
    }
    let listed = ide_ui_settings::probe::open_register().map_or(0, |ids| ids.len());
    check(
        "the registry window lists every entry",
        listed == 9,
        format!("{listed}"),
    );
    helpers::wait_until(
        || ide_ui_settings::probe::register_window().is_some_and(|w| w.isVisible()),
        move |_| {
            if let Some(window) = ide_ui_settings::probe::register_window()
                && let Some(view) = window.contentView()
            {
                view_picture(&view, "acp-register");
            }
            close_in_front(root);
        },
    );
}

/// "Tab schließen" with the registry's panel and then the settings in front of the folder's window. A self-test has
/// no key window, so the window in front goes in as the menu command would find it.
fn close_in_front(root: PathBuf) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    let before = controller.tabs().ids().len();
    let fronts = [
        (
            "\"Tab schließen\" closes the registry's panel in front, not a tab of the folder's window behind it",
            ide_ui_settings::probe::register_window().map(Retained::into_super),
        ),
        (
            "\"Tab schließen\" closes the settings in front, not a tab of the folder's window behind them",
            ide_ui_settings::probe::window(),
        ),
    ];
    for (name, window) in fronts {
        let front = window.clone().and_then(crate::window::closable);
        crate::probe::close_tab_or_front(&controller, front.clone());
        let open = window.is_some_and(|window| window.isVisible());
        let after = controller.tabs().ids().len();
        check(
            name,
            front.is_some() && !open && after == before,
            format!(
                "closable {}, still open {open}, tabs {before} → {after}",
                front.is_some()
            ),
        );
    }
    controller.sidebar().activate_panel(Panel::Files);
    sign_in(root);
}

/// An agent that wants a sign-in first opens its session after it.
fn sign_in(root: PathBuf) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    ide_ui_agent::probe::set_test_launch(test_launch("auth", &root));
    let Some(tab) = ide_ui_agent::open_preset(&ide_ui_agent::state(), &controller, CODEX) else {
        return give_up(NAME, "the AI tab opens");
    };
    let key = tab.key;
    soon(
        "the agent asks for a sign-in",
        move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).problem_name() == Some("sign in")),
        move || {
            let Some(controller) = controller_of(&root) else {
                return give_up(NAME, "the folder's window is open");
            };
            picture(&controller, "acp-sign-in");
            if let Some(tab) = tab_of(key) {
                tab.sign_in(0);
            }
            soon(
                "the session opens after the sign-in",
                move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).is_live()),
                move || {
                    check("signing in opens the session", true, "");
                    usage(root, 0);
                },
            );
        },
    );
}

/// Usage-only responses reach the status line even when the agent reports no monetary cost or context window.
fn usage(root: PathBuf, index: usize) {
    let scenarios = ["usage-tokens", "usage-credits"];
    let Some(&scenario) = scenarios.get(index) else {
        return claude_goes_over(root, false);
    };
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    ide_ui_agent::probe::set_test_launch(test_launch(scenario, &root));
    let Some(tab) = ide_ui_agent::open_preset(&ide_ui_agent::state(), &controller, CODEX) else {
        return give_up(NAME, "the AI tab opens");
    };
    let key = tab.key;
    soon(
        "the usage agent opens",
        move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).is_live()),
        move || {
            if let Some(tab) = tab_of(key) {
                ide_ui_agent::probe::tab(&tab).type_and_send("report usage");
            }
            soon(
                "the usage response arrives",
                move || tab_of(key).is_some_and(|t| t.snapshot().usage().reported_tokens.is_some()),
                move || {
                    let Some(tab) = tab_of(key) else {
                        return give_up(NAME, "the AI tab is open");
                    };
                    let status = ide_ui_agent::probe::tab(&tab).inspect().status.join(" | ");
                    let credit = index == 1;
                    check(
                        "ACP token reports stand on the left like the context, original cost units on the right",
                        if credit {
                            status.contains("2,5 credits") && status.contains("6 % Kontext")
                        } else {
                            status.starts_with("1 k Tokens") && !status.contains("Kontext")
                        },
                        status,
                    );
                    if let Some(controller) = controller_of(&root) {
                        picture(&controller, scenario);
                    }
                    usage(root, index + 1);
                },
            );
        },
    );
}

/// The open AI tab that runs `agent`.
fn tab_running(agent: &str) -> Option<AgentKey> {
    ide_ui_agent::all(&ide_ui_agent::state())
        .iter()
        .find(|t| ide_ui_agent::probe::tab(t).agent_name() == agent)
        .map(|t| t.key)
}

/// The messages of the user in the tab over ACP that read `text`.
fn asked_over_acp(text: &str) -> usize {
    tab_running(OVER_ACP).and_then(tab_of).map_or(0, |t| {
        let thread = t.snapshot();
        let entries = thread.entries(&Lane::Main);
        entries
            .iter()
            .filter(|e| matches!(&e.kind, EntryKind::UserMessage(m) if m.text == text))
            .count()
    })
}

/// Without its own program, Claude goes on over its adapter with the message that waited, first in a new conversation,
/// then in one it `continues`.
fn claude_goes_over(root: PathBuf, continues: bool) {
    const WAITING: &str = "sent before the agent started";
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    ide_ui_agent::workspace_closed(&ide_ui_agent::state(), &controller);
    ide_ui_agent::probe::set_test_claude(root.join("no-claude"));
    ide_ui_agent::probe::set_test_launch(test_launch("basic", &root));
    let resume = continues.then(|| ide_ui_agent::Resume {
        session: "begun-by-the-cli".into(),
        thread: Some(ide_thread::ThreadId::from("begun-by-the-cli")),
        title: None,
        transcript: None,
        agent: None,
    });
    let Some(tab) = ide_ui_agent::open_tab(&ide_ui_agent::state(), &controller, resume) else {
        return give_up(NAME, "the Claude tab opens");
    };
    ide_ui_agent::probe::tab(&tab).type_and_send(WAITING);
    soon(
        "the tab over ACP gets the message that waited",
        || asked_over_acp(WAITING) > 0,
        move || {
            let (waited, before) = (asked_over_acp(WAITING), asked_over_acp("Earlier question"));
            check(
                if continues {
                    "a continued conversation goes on over ACP, with the waiting message once"
                } else {
                    "a new conversation goes on over ACP, with the waiting message once"
                },
                waited == 1 && before == usize::from(continues) && tab_running("Claude").is_none(),
                format!("{waited} waiting, {before} earlier"),
            );
            if continues {
                claude_offers_acp(root);
            } else {
                claude_goes_over(root, true);
            }
        },
    );
}

/// With neither its program nor the adapter, Claude's tab offers the way over ACP, which then offers the adapter.
fn claude_offers_acp(root: PathBuf) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    ide_ui_agent::workspace_closed(&ide_ui_agent::state(), &controller);
    ide_ui_agent::probe::set_test_launch(None);
    let Some(tab) = ide_ui_agent::open_tab(&ide_ui_agent::state(), &controller, None) else {
        return give_up(NAME, "the Claude tab opens");
    };
    let key = tab.key;
    soon(
        "a missing Claude says so",
        move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).problem_name() == Some("not found")),
        move || {
            when_drawn(root, move |root| {
                if let Some(controller) = controller_of(&root) {
                    picture(&controller, "acp-claude-missing");
                }
                let pressed = tab_of(key)
                    .is_some_and(|tab| ide_ui_agent::probe::tab(&tab).press_problem(t("Über ACP weitermachen")));
                check("a missing Claude offers to go on over ACP", pressed, "");
                soon(
                    "the tab over ACP offers its adapter",
                    || {
                        tab_running(OVER_ACP)
                            .and_then(tab_of)
                            .is_some_and(|t| ide_ui_agent::probe::tab(&t).problem_name() == Some("missing"))
                    },
                    move || missing(root),
                );
            });
        },
    );
}

/// An agent that is neither on the PATH nor installed offers its installation.
fn missing(root: PathBuf) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    ide_ui_agent::probe::set_test_launch(None);
    let Some(tab) = ide_ui_agent::open_preset(&ide_ui_agent::state(), &controller, OPENCODE) else {
        return give_up(NAME, "the AI tab opens");
    };
    let key = tab.key;
    soon(
        "a missing agent says so",
        move || tab_of(key).is_some_and(|t| ide_ui_agent::probe::tab(&t).problem_name() == Some("missing")),
        move || {
            when_drawn(root, move |root| {
                let Some(controller) = controller_of(&root) else {
                    return give_up(NAME, "the folder's window is open");
                };
                picture(&controller, "acp-missing");
                ide_ui_agent::workspace_closed(&ide_ui_agent::state(), &controller);
                end();
            });
        },
    );
}

/// Finishes once no agent process is left.
fn end() {
    let running = || {
        ide_process::Supervisor::global()
            .running()
            .into_iter()
            .filter(|p| p.kind == ide_process::Kind::Agent)
            .count()
    };
    helpers::wait_within(
        Duration::from_secs(8),
        move || running() == 0,
        move |_| {
            let agents = running();
            check(
                "closing the tabs ends the agents",
                agents == 0,
                format!("{agents} left"),
            );
            finish(NAME);
        },
    );
}
