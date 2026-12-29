//! What a session in the server asks the editors of the Mac clients (E291): the diagnostics they know, of which there
//! are none when no client answers, and before the own agent writes a file, whether one of them holds it with changes
//! not saved yet. The editor's selection comes with each prompt as data (attachments).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use ide_agent_core::buffers::Buffers;
use ide_agent_core::diagnostics::{Diagnostic, Diagnostics};
use ide_companion::wire::WindowEvent;
use ide_process::Supervisor;
use ide_server_common::clients::Client;
use ide_session::{Launch, LaunchError, PortableLaunch};
use ide_wire::{Content, capability};

use super::Host;
use super::account::RunsWith;
use super::git::LoginGit;

/// How long one client may take to answer.
const WAIT: Duration = Duration::from_secs(2);

/// The language servers' diagnostics of a project as the editor of a Mac client knows them.
struct ClientDiagnostics {
    host: Weak<dyn Host>,
    root: PathBuf,
}

impl Diagnostics for ClientDiagnostics {
    fn diagnostics(&self, path: Option<&Path>) -> Option<Vec<Diagnostic>> {
        let host = self.host.upgrade()?;
        let asked = Content::of(&WindowEvent::Diagnostics {
            root: self.root.clone(),
            path: path.map(Path::to_path_buf),
        });
        let answer = (host.connected()).ask_windows(capability::WINDOW, &asked.ok()?, WAIT)?;
        answer.read::<Option<Vec<Diagnostic>>>().ok().flatten()
    }
}

/// The unsaved documents of the editors of all Mac clients; a session of the workspace of `root` asks.
struct ClientBuffers {
    host: Weak<dyn Host>,
    root: PathBuf,
}

/// What a client said of a file its editor may hold unsaved.
enum Said {
    Unsaved(bool),
    /// It does not know the question or is gone.
    Nothing,
    /// No answer came in time.
    Late,
}

fn ask(client: &dyn Client, asked: Content) -> Said {
    let (tell, heard) = std::sync::mpsc::channel();
    let started = Instant::now();
    let answered = Box::new(move |answer| {
        drop(tell.send(answer));
    });
    client.ask(capability::WINDOW, asked, WAIT, answered);
    let answer: Option<Content> = heard.recv().ok().flatten();
    match answer.and_then(|answer| answer.read::<bool>().ok()) {
        Some(unsaved) => Said::Unsaved(unsaved),
        None if started.elapsed() >= WAIT => Said::Late,
        None => Said::Nothing,
    }
}

impl ClientBuffers {
    /// Whether the client that shows the session's workspace reported the file at `path` as unsaved.
    fn reported(&self, host: &dyn Host, path: &Path) -> bool {
        (host.tabs().unsaved(&self.root).unwrap_or_default().iter())
            .any(|held| held == path || held.canonicalize().is_ok_and(|real| real == path))
    }
}

impl Buffers for ClientBuffers {
    fn unsaved(&self, path: &Path) -> Option<bool> {
        let Some(host) = self.host.upgrade() else {
            return Some(false);
        };
        let asked = Content::of(&WindowEvent::Unsaved {
            path: path.to_path_buf(),
        })
        .inspect_err(|error| ide_core::diag::report("server: asking for unsaved files", error))
        .ok()?;
        let mut is_late = false;
        for client in host.connected().with_windows() {
            match ask(&*client, asked.clone()) {
                Said::Unsaved(true) => return Some(true),
                Said::Unsaved(false) => {}
                Said::Nothing if self.reported(&*host, path) => return Some(true),
                Said::Nothing => {}
                Said::Late => is_late = true,
            }
        }
        (!is_late).then_some(false)
    }
}

/// The launch `portable` describes, its own agent asking the editors of the clients of `host`; a remote workspace's
/// session takes this machine's login environment, which `git` holds, with the active account, the programs found
/// there and, where it is to have tools, the server's own.
pub(super) fn launch(
    mut portable: PortableLaunch,
    host: &Weak<dyn Host>,
    git: &LoginGit,
) -> Result<(Launch, Option<RunsWith>), LaunchError> {
    if let Some(host) = host.upgrade() {
        let thread = portable.thread_id();
        host.begins(&thread, portable.resume.as_deref());
    }
    let account = if portable.there.is_some() {
        portable.settle(&git.environment());
        if portable.tools.is_some() {
            let thread = portable.thread_id();
            portable.tools = host.upgrade().and_then(|host| host.tools(&thread, &portable.folder));
        }
        super::account::ready(&mut portable, host)?
    } else {
        None
    };
    let diagnostics = Arc::new(ClientDiagnostics {
        host: Weak::clone(host),
        root: portable.folder.clone(),
    });
    let buffers = Arc::new(ClientBuffers {
        host: Weak::clone(host),
        root: portable.folder.clone(),
    });
    // The tools' program names the thread it speaks for last; the server believes it only below that thread's agent.
    let owner = (portable.tools.as_ref()).and_then(|tools| tools.args.last().cloned());
    if matches!(portable.path, ide_session::PortablePath::Codex { shared: true, .. })
        && let (Some(tools), Some(owner)) = (&mut portable.tools, &owner)
    {
        tools.proof = host.upgrade().and_then(|host| host.proof(owner));
    }
    let mut launch = portable.into_launch_with(Supervisor::global(), diagnostics, buffers)?;
    if let Some(owner) = owner {
        launch.belong_to(owner);
    }
    Ok((launch, account))
}

#[cfg(test)]
mod tests {
    use ide_agent_core::diagnostics::Severity;
    use ide_server_common::clients::Heard;
    use ide_server_common::origin::Origin;
    use ide_wire::{ClientInfo, Event};

    use super::*;
    use crate::testing::Server;

    /// A Mac client that gives every question about the diagnostics of `/w` the same answer.
    struct Editor(Option<Content>);

    impl Client for Editor {
        fn origin(&self) -> &Origin {
            &Origin::Local
        }

        fn info(&self) -> Option<ClientInfo> {
            None
        }

        fn can(&self, _addon: &str) -> bool {
            true
        }

        fn has_windows(&self) -> bool {
            true
        }

        fn send_event(&self, _: Event) {}

        fn ask(&self, addon: &str, call: Content, _: Duration, heard: Heard) {
            let asked = call.read::<WindowEvent>().expect("a question");
            assert!(matches!(asked, WindowEvent::Diagnostics { root, .. } if root == Path::new("/w")));
            assert_eq!(addon, capability::WINDOW);
            heard(self.0.clone());
        }
    }

    /// A Mac client that says of `/w/a.rs` what it holds, at once or, where it is `late`, not in time.
    struct Holding {
        answer: Option<bool>,
        late: bool,
    }

    impl Client for Holding {
        fn origin(&self) -> &Origin {
            &Origin::Local
        }

        fn info(&self) -> Option<ClientInfo> {
            None
        }

        fn can(&self, _addon: &str) -> bool {
            true
        }

        fn has_windows(&self) -> bool {
            true
        }

        fn send_event(&self, _: Event) {}

        fn ask(&self, _: &str, call: Content, wait: Duration, heard: Heard) {
            let asked = call.read::<WindowEvent>().expect("a question");
            assert!(matches!(asked, WindowEvent::Unsaved { path } if path == Path::new("/w/a.rs")));
            let (_open, never) = std::sync::mpsc::channel::<()>();
            if self.late {
                assert!(never.recv_timeout(wait).is_err());
            }
            heard(self.answer.map(|unsaved| Content::of(&unsaved).expect("serializes")));
        }
    }

    /// What the own agent hears of `/w/a.rs` while `clients` are connected.
    fn unsaved(clients: Vec<Holding>) -> Option<bool> {
        let server = Server::new();
        for client in clients {
            server.connected().add(Arc::new(client));
        }
        let buffers = ClientBuffers {
            host: Arc::downgrade(&server) as Weak<dyn Host>,
            root: "/w".into(),
        };
        buffers.unsaved(Path::new("/w/a.rs"))
    }

    #[test]
    fn a_file_is_unsaved_where_the_editor_of_any_client_says_so() {
        let holding = |answer| Holding { answer, late: false };
        assert_eq!(unsaved(Vec::new()), Some(false), "nobody edits without a client");
        assert_eq!(unsaved(vec![holding(Some(false))]), Some(false));
        assert_eq!(unsaved(vec![holding(Some(true)), holding(Some(false))]), Some(true));
        assert_eq!(unsaved(vec![holding(None)]), Some(false), "an older client");
    }

    #[test]
    fn a_client_that_is_too_late_leaves_open_whether_the_file_is_unsaved() {
        let late = Holding {
            answer: None,
            late: true,
        };
        assert_eq!(unsaved(vec![late]), None);
    }

    fn diagnostics(server: &Arc<Server>) -> ClientDiagnostics {
        ClientDiagnostics {
            host: Arc::downgrade(server) as Weak<dyn Host>,
            root: "/w".into(),
        }
    }

    #[test]
    fn without_a_client_the_own_agent_reads_no_diagnostics() {
        assert_eq!(diagnostics(&Server::new()).diagnostics(None), None);
    }

    #[test]
    fn a_client_answers_with_the_diagnostics_its_editor_knows() {
        let server = Server::new();
        let problem = Diagnostic {
            path: "/w/src/main.rs".into(),
            line: 3,
            column: 7,
            severity: Severity::Error,
            message: "mismatched types".into(),
            source: Some("rustc".into()),
        };
        let known = Content::of(&[&problem]).expect("serializes");
        server.connected().add(Arc::new(Editor(Some(known))));
        assert_eq!(
            diagnostics(&server).diagnostics(Some(Path::new("/w/src/main.rs"))),
            Some(vec![problem])
        );
    }

    #[test]
    fn a_client_that_does_not_answer_leaves_the_fallback() {
        let server = Server::new();
        server.connected().add(Arc::new(Editor(None)));
        assert_eq!(diagnostics(&server).diagnostics(None), None);
    }
}
