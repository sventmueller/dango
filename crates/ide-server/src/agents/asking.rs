//! What a session in the server asks the editor of a Mac client (E291), with the fixed fallback when no client
//! answers: no diagnostics. The editor's selection and unsaved buffers already come with each prompt as data
//! (attachments, `Prompt::buffers`), so nothing else is asked.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak, mpsc};
use std::time::Duration;

use ide_agent_core::diagnostics::{Diagnostic, Diagnostics};
use ide_process::Supervisor;
use ide_session::{Launch, LaunchError, PortableLaunch};
use ide_wire::Ask;

use crate::hub::Hub;

/// How long one client may take to answer.
const WAIT: Duration = Duration::from_secs(2);

/// Asks the Mac clients `ask`, the newest first, until one answers; `None` when none did in time.
pub(super) fn ask(hub: &Hub, ask: &Ask) -> Option<String> {
    for connection in hub.mac_clients() {
        let (tell, heard) = mpsc::channel();
        connection.ask(
            ask.clone(),
            WAIT,
            Box::new(move |answer| {
                let _ = tell.send(answer);
            }),
        );
        if let Ok(Some(answer)) = heard.recv() {
            return Some(answer);
        }
    }
    None
}

/// The language servers' diagnostics of a project as the editor of a Mac client knows them.
struct ClientDiagnostics {
    hub: Weak<Hub>,
    root: PathBuf,
}

impl Diagnostics for ClientDiagnostics {
    fn diagnostics(&self, path: Option<&Path>) -> Option<Vec<Diagnostic>> {
        let hub = self.hub.upgrade()?;
        let asked = Ask::Diagnostics {
            root: self.root.clone(),
            path: path.map(Path::to_path_buf),
        };
        serde_json::from_str::<Option<Vec<Diagnostic>>>(&ask(&hub, &asked)?)
            .ok()
            .flatten()
    }
}

/// How long capturing the login shell's environment may take before the server's own environment is used.
const CAPTURE: Duration = Duration::from_secs(10);

/// The login shell's environment, captured once by the registry's thread; the server's own where that fails.
pub(super) fn login(kept: &mut Option<Vec<(String, String)>>) -> &[(String, String)] {
    kept.get_or_insert_with(|| {
        let home = ide_core::paths::home();
        let shell = ide_core::shell_env::user_shell();
        ide_process::shell_env::capture(Supervisor::global(), &shell, &home, CAPTURE)
            .unwrap_or_else(|_| std::env::vars().collect())
    })
}

/// The launch `portable` describes, its own agent reading diagnostics from the clients of `hub`; a remote workspace's
/// session takes this machine's login environment `login` and the programs found there.
pub(super) fn launch(
    mut portable: PortableLaunch,
    hub: &Weak<Hub>,
    login: &mut Option<Vec<(String, String)>>,
) -> Result<Launch, LaunchError> {
    if portable.there.is_some() {
        portable.settle(self::login(login));
    }
    let diagnostics = Arc::new(ClientDiagnostics {
        hub: hub.clone(),
        root: portable.folder.clone(),
    });
    portable.into_launch_with(Supervisor::global(), diagnostics)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ide_agent_core::diagnostics::Severity;
    use ide_wire::{Call, ClientKind, Endpoint, Event};

    use super::*;
    use crate::{Client, Hub};

    fn server(name: &str) -> (ide_core::testing::Scratch, Endpoint, Arc<Hub>) {
        let dir = ide_core::testing::Scratch::new(name);
        let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let hub = Hub::new("9.9.9", |_| {});
        crate::serve(endpoint.listen().unwrap(), Arc::clone(&hub)).unwrap();
        (dir, endpoint, hub)
    }

    /// A Mac client that answers every question with `answer`, from a thread of its own as the app does.
    fn answering(endpoint: &Endpoint, answer: Option<String>) -> Arc<Client> {
        let client = Arc::new(Client::connect(endpoint, ClientKind::Mac, "1").unwrap());
        let replier = Arc::downgrade(&client);
        client.on_event(move |event| {
            if let Some(Event::Ask { id, .. }) = event {
                let (replier, answer) = (replier.clone(), answer.clone());
                std::thread::spawn(move || {
                    if let Some(client) = replier.upgrade() {
                        let _ = client.call(Call::Answer { id, answer }, WAIT);
                    }
                });
            }
        });
        client
    }

    fn until_greeted(hub: &Hub) {
        let deadline = std::time::Instant::now() + WAIT;
        while hub.mac_clients().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn diagnostics(hub: &Arc<Hub>) -> ClientDiagnostics {
        ClientDiagnostics {
            hub: Arc::downgrade(hub),
            root: "/w".into(),
        }
    }

    #[test]
    fn without_a_client_the_own_agent_reads_no_diagnostics() {
        let (_dir, _endpoint, hub) = server("ask-alone");
        let asked = Ask::Diagnostics {
            root: "/w".into(),
            path: None,
        };
        assert_eq!(ask(&hub, &asked), None);
        assert_eq!(diagnostics(&hub).diagnostics(None), None);
    }

    #[test]
    fn a_client_answers_with_the_diagnostics_its_editor_knows() {
        let (_dir, endpoint, hub) = server("ask-answered");
        let problem = Diagnostic {
            path: "/w/src/main.rs".into(),
            line: 3,
            column: 7,
            severity: Severity::Error,
            message: "mismatched types".into(),
            source: Some("rustc".into()),
        };
        let text = serde_json::to_string(&Some(vec![problem.clone()])).unwrap();
        let _client = answering(&endpoint, Some(text));
        until_greeted(&hub);
        assert_eq!(
            diagnostics(&hub).diagnostics(Some(Path::new("/w/src/main.rs"))),
            Some(vec![problem])
        );
    }

    #[test]
    fn a_client_that_does_not_answer_in_time_leaves_the_fallback() {
        let (_dir, endpoint, hub) = server("ask-silent");
        let _client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
        until_greeted(&hub);
        let started = std::time::Instant::now();
        assert_eq!(diagnostics(&hub).diagnostics(None), None);
        assert!(started.elapsed() >= WAIT, "it waited for the client");
    }

    #[test]
    fn a_client_without_an_answer_passes_the_question_to_the_next() {
        let (_dir, endpoint, hub) = server("ask-next");
        let _first = answering(&endpoint, Some("\"older\"".into()));
        until_greeted(&hub);
        let _second = answering(&endpoint, None);
        let deadline = std::time::Instant::now() + WAIT;
        while hub.mac_clients().len() < 2 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let asked = Ask::Diagnostics {
            root: "/w".into(),
            path: None,
        };
        assert_eq!(ask(&hub, &asked).as_deref(), Some("\"older\""));
    }
}
