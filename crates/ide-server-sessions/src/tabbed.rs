//! A session that starts as an agent tab the server keeps (docs/phase-30.md, E437): a new tab of the workspace opened
//! under a key made before the first try, a tab the server keeps started again, or a conversation the tab resumes
//! registered first, so the server finds the tab it already has of it (R162). Runs off the main thread on its lane,
//! the open or start asked again under its key while the server still makes it (E424, E430).

use std::collections::HashSet;
use std::sync::Arc;

use ide_agent_host::reach::Unreached;
use ide_server_client::{Client, SessionOutcome, TabOpening};
use ide_session::{LaunchError, PortableLaunch};
use ide_thread::ThreadId;
use ide_wire::{KnownTab, TabEntry, TabKind};

use super::calls::{self, COMMAND, Start};
use super::lane::Step;
use super::starts::Started;
use super::way;
use crate::tabs::{Local, TabStart};
use crate::{Back, Host};

/// What a start as a tab found: the session's start, and the tab where the server answered with one.
pub(super) type Tabbed = (Started, Option<TabEntry>);

/// The Mac's agent tab of `thread` where `tab` opens a new one in the server for it.
pub(super) fn opened_by(thread: Option<&str>, tab: &TabStart) -> Option<Local> {
    let thread = thread.filter(|_| matches!(tab, TabStart::Open { .. }))?;
    Some(Local::Agent(thread.to_owned()))
}

/// The keys the start of `thread` as `tab` and its feed go under.
pub(super) fn start_keys(back: &Back, thread: Option<&str>, tab: Option<&TabStart>) -> (String, String) {
    let start = back.with(|cx| start_key(cx, thread, tab)).unwrap_or_else(fresh_key);
    (start, format!("feed-{}", ThreadId::new()))
}

/// An open asked again after its answer did not come goes under the same key, so the server opens one tab.
fn start_key(cx: &dyn Host, thread: Option<&str>, tab: Option<&TabStart>) -> String {
    tab.and_then(|tab| opened_by(thread, tab))
        .map_or_else(fresh_key, |local| cx.open_key(&local))
}

fn fresh_key() -> String {
    format!("start-{}", ThreadId::new())
}

/// Whether the server refused an open without a tab, as one whose key named a tab closed since, so the next try opens
/// under a new key.
pub(super) fn open_refused(started: &Started, entry: Option<&TabEntry>) -> bool {
    entry.is_none() && matches!(started.0, Start::Refused(_))
}

/// Starts `launch` as the tab `tab` says in `client`'s server under `key`, opening a feed under `feed`; a running
/// session the launch resumes is joined unless it is one of `known`. `done` hears it.
pub(super) fn start(
    client: Arc<Client>,
    launch: PortableLaunch,
    tab: TabStart,
    known: &HashSet<u64>,
    keys: (String, String),
    done: impl FnOnce(Tabbed) + Send + 'static,
) -> Step {
    let (key, feed) = keys;
    let ask = match tab {
        TabStart::Kept(id) => Ask::Start(id),
        TabStart::Open {
            workspace,
            agent,
            title,
        } => match launch.resume.clone() {
            None => Ask::Open(workspace, agent),
            Some(resume) => {
                let known = known.clone();
                let asked = Arc::clone(&client);
                return calls::running_then(asked, resume.clone(), move |running| {
                    let there = match running {
                        Ok(there) => there.filter(|there| !known.contains(there)),
                        Err(why) => {
                            done(((Start::from(why), None), None));
                            return Step::Done;
                        }
                    };
                    let resumed = KnownTab {
                        workspace,
                        kind: TabKind::Agent,
                        title: title.unwrap_or_else(|| agent.to_owned()),
                        agent: Some(agent.to_owned()),
                        conversation: Some(resume),
                        session: there,
                        terminal: None,
                        launch: ide_wire::Content::of(&launch).ok(),
                        opened_once: Some(key),
                    };
                    match client.register_tab(&resumed, COMMAND) {
                        Ok(entry) => {
                            // The open's key is the thread's for good, under which the server still answers with the
                            // start of a tab of this thread closed since.
                            let key = fresh_key();
                            started(client, launch, Ask::Start(entry.id), (key, feed), done)
                        }
                        Err(error) => match there {
                            // The conversation runs there, so the app must not start it a second time.
                            Some(there) => super::starts::opened_there(client, there, feed, move |started| {
                                done((started, None));
                            }),
                            None => {
                                done(((Start::from(way::unreached(&error)), None), None));
                                Step::Done
                            }
                        },
                    }
                });
            }
        },
    };
    started(client, launch, ask, (key, feed), done)
}

/// Asks `ask` of `client`'s server for `launch` under the first of `keys`, as [`start`] does once it knows the tab.
fn started(
    client: Arc<Client>,
    launch: PortableLaunch,
    ask: Ask,
    (key, feed): (String, String),
    done: impl FnOnce(Tabbed) + Send + 'static,
) -> Step {
    let asked = Arc::clone(&client);
    calls::asking_then(
        move || {
            let outcome = match &ask {
                Ask::Start(id) => asked.start_tab(&key, id, Some(&launch), COMMAND),
                Ask::Open(workspace, agent) => {
                    let opening = TabOpening::Agent {
                        agent,
                        launch: Some(&launch),
                    };
                    asked.open_tab(&key, workspace, opening, None, None, COMMAND)
                }
            };
            settled(outcome)
        },
        move |outcome| {
            let (start, entry) = match outcome {
                Ok(Ok(entry)) => match entry.session {
                    Some(there) => {
                        return super::starts::opened_there(client, there, feed, move |started| {
                            done((started, Some(entry)));
                        });
                    }
                    None => (Start::Refused(LaunchError::Untrusted(String::new())), Some(entry)),
                },
                Ok(Err(reason)) => (Start::Refused(reason), None),
                Err(why) => (Start::from(why), None),
            };
            done(((start, None), entry));
            Step::Done
        },
        calls::ASKS,
    )
}

pub enum TerminalAsk {
    /// Starts the server's tab of this id.
    Start(String),
    /// Opens a terminal tab of this spec in workspace `0`.
    Open(String, ide_wire::TerminalSpec),
}

/// What became of a terminal tab's open or start: the server's tab, its refusal, or why it did not answer.
pub type Answered = Result<Result<TabEntry, LaunchError>, Unreached>;

/// Asks `ask` of `client`'s server under `key` on a lane of its own, again under the key while the server still makes
/// the tab; `done` hears it. Whether a lane took it.
pub fn terminal(
    client: Arc<Client>,
    ask: TerminalAsk,
    key: String,
    done: impl FnOnce(Answered) + Send + 'static,
) -> bool {
    super::lane::alone(Box::new(move || asking_terminal(client, ask, key, done))).is_ok()
}

/// The first ask of [`terminal`] and the ones after it.
fn asking_terminal(
    client: Arc<Client>,
    ask: TerminalAsk,
    key: String,
    done: impl FnOnce(Answered) + Send + 'static,
) -> Step {
    let once = move || {
        settled(match &ask {
            TerminalAsk::Start(id) => client.start_tab(&key, id, None, COMMAND),
            TerminalAsk::Open(workspace, spec) => {
                let opening = TabOpening::Terminal {
                    spec: Some(spec.clone()),
                };
                client.open_tab(&key, workspace, opening, None, None, COMMAND)
            }
        })
    };
    calls::asking(once, done, calls::ASKS)
}

enum Ask {
    /// Starts the server's tab of this id.
    Start(String),
    /// Opens a tab of `agent` in workspace `0`.
    Open(String, &'static str),
}

/// What an open's or start's outcome means; `None` while asking again under the same key may tell more. A refusal
/// keeps the server's reason.
fn settled(outcome: SessionOutcome<TabEntry>) -> Option<Answered> {
    match outcome {
        SessionOutcome::Answered(entry) => Some(Ok(Ok(entry))),
        SessionOutcome::Refused(reason) => Some(Ok(Err(LaunchError::Start(reason)))),
        SessionOutcome::Untrusted(reason) => Some(Ok(Err(LaunchError::Untrusted(reason)))),
        SessionOutcome::Absent => Some(Err(Unreached::Gone)),
        SessionOutcome::Running | SessionOutcome::Unanswered | SessionOutcome::Busy(_) => None,
        SessionOutcome::Unclear(_) => Some(Err(Unreached::Unknowable)),
        SessionOutcome::NotSent => Some(Err(Unreached::Unreachable)),
        SessionOutcome::Unsupported(why) => Some(Err(way::not_taken(&why))),
        SessionOutcome::Unreadable(_) => Some(Err(Unreached::Mismatch)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab_started(client: &Arc<Client>, launch: &PortableLaunch, tab: TabStart, key: &str) -> Option<Tabbed> {
        let (tell, heard) = std::sync::mpsc::channel();
        let keys = (key.to_owned(), format!("feed-{key}"));
        let step = start(
            Arc::clone(client),
            launch.clone(),
            tab,
            &HashSet::new(),
            keys,
            move |found| {
                let _ = tell.send(found);
            },
        );
        super::super::calls::tests::through(step);
        heard.try_recv().ok()
    }

    #[test]
    fn a_tab_in_an_untrusted_folder_is_opened_once_and_runs_nothing() {
        let (dir, _hub, client) = crate::testing::served("tabbed-open");
        let folder = dir.path().join("work");
        std::fs::create_dir_all(&folder).unwrap();
        let new = ide_wire::NewWorkspace {
            folder: folder.clone(),
            name: None,
            make_folder: false,
            trust: false,
        };
        let Ok(ide_wire::Reply::Workspace(workspace)) = client.call(ide_wire::Call::CreateWorkspace(new), COMMAND)
        else {
            panic!("the server lists the folder");
        };
        let launch = ide_session::Launch::new(
            ide_session::AgentPath::Scripted(ide_session::Script::new(Vec::new())),
            folder,
            Vec::new(),
            ide_session::UserChoices::default(),
        );
        let Some(portable) = launch.portable() else {
            return;
        };
        let open = || TabStart::Open {
            workspace: workspace.id.clone(),
            agent: "claude",
            title: None,
        };
        let Some(((first, _), Some(entry))) = tab_started(&client, &portable, open(), "k1") else {
            panic!("the server answers with the tab");
        };
        assert!(
            matches!(first, Start::Refused(LaunchError::Untrusted(_))),
            "nothing starts (E441)"
        );
        assert!(!entry.trusted && !entry.runs());
        let Some((_, Some(again))) = tab_started(&client, &portable, open(), "k1") else {
            panic!("the server answers the same key again");
        };
        assert_eq!(again.id, entry.id, "asking again under the key opens no second tab");
        let lists = client.tabs(Some(&workspace.id), COMMAND).unwrap();
        assert_eq!(lists[0].tabs.len(), 1);
        let Some((_, kept)) = tab_started(&client, &portable, TabStart::Kept(entry.id.clone()), "k2") else {
            panic!("the server answers the start");
        };
        assert!(kept.is_none(), "a tab in an untrusted folder does not start");
    }

    fn asked(client: &Arc<Client>, ask: TerminalAsk, key: &str) -> Answered {
        let (tell, heard) = std::sync::mpsc::channel();
        let step = asking_terminal(Arc::clone(client), ask, key.to_owned(), move |answered| {
            let _ = tell.send(answered);
        });
        super::super::calls::tests::through(step);
        heard.try_recv().expect("the ask settles")
    }

    #[test]
    fn a_terminal_tab_in_an_untrusted_folder_opens_once_without_a_terminal_and_does_not_start() {
        let (dir, _hub, client) = crate::testing::served("tabbed-terminal");
        let folder = dir.path().join("work");
        std::fs::create_dir_all(&folder).unwrap();
        let new = ide_wire::NewWorkspace {
            folder: folder.clone(),
            name: None,
            make_folder: false,
            trust: false,
        };
        let Ok(ide_wire::Reply::Workspace(workspace)) = client.call(ide_wire::Call::CreateWorkspace(new), COMMAND)
        else {
            panic!("the server lists the folder");
        };
        let spec = || ide_wire::TerminalSpec {
            program: ide_wire::TerminalProgram::LoginShell("/bin/sh".into()),
            cwd: folder.clone(),
            columns: 80,
            rows: 24,
            env: Vec::new(),
            shell_integration: false,
            ssh_integration: false,
            scrollback: 1000,
            name: None,
        };
        let open = || TerminalAsk::Open(workspace.id.clone(), spec());
        let Ok(Ok(entry)) = asked(&client, open(), "k1") else {
            panic!("the server answers with the tab");
        };
        assert!(!entry.trusted && entry.terminal.is_none(), "nothing runs there (E441)");
        let Ok(Ok(again)) = asked(&client, open(), "k1") else {
            panic!("the server answers the same key again");
        };
        assert_eq!(again.id, entry.id, "asking again under the key opens no second tab");
        let started = asked(&client, TerminalAsk::Start(entry.id.clone()), "k2");
        assert!(
            matches!(started, Ok(Err(LaunchError::Untrusted(_)))),
            "a tab in an untrusted folder does not start"
        );
    }

    #[test]
    fn a_new_tab_is_opened_under_the_same_key_at_every_try() {
        let cx = crate::testing::TestHost::default();
        let open = TabStart::Open {
            workspace: "w".into(),
            agent: "claude",
            title: None,
        };
        let first = start_key(&cx, Some("t-1"), Some(&open));
        assert_eq!(start_key(&cx, Some("t-1"), Some(&open)), first, "asked again");
        assert_ne!(start_key(&cx, Some("t-2"), Some(&open)), first, "another tab");
        let kept = TabStart::Kept("tab-1".into());
        let again = start_key(&cx, Some("t-1"), Some(&kept));
        assert_ne!(
            start_key(&cx, Some("t-1"), Some(&kept)),
            again,
            "each start of a kept tab is its own"
        );
    }

    #[test]
    fn a_refused_open_keeps_the_servers_reason_and_one_still_made_is_asked_again() {
        assert_eq!(
            settled(SessionOutcome::Refused("no".into())),
            Some(Ok(Err(LaunchError::Start("no".into()))))
        );
        assert!(settled(SessionOutcome::Running).is_none());
        assert!(settled(SessionOutcome::Unanswered).is_none());
        assert!(
            settled(SessionOutcome::Busy("full".into())).is_none(),
            "it did not run now (E473)"
        );
        assert_eq!(settled(SessionOutcome::NotSent), Some(Err(Unreached::Unreachable)));
        assert!(matches!(Start::from(Unreached::Unanswered), Start::Unclear));
        assert!(matches!(Start::from(Unreached::Gone), Start::NotTaken));
    }
}
