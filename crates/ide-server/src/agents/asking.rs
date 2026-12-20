//! What a session in the server asks the editor of a Mac client (E291), with the fixed fallback when no client
//! answers: no diagnostics. The editor's selection and unsaved buffers already come with each prompt as data
//! (attachments, `Prompt::buffers`), so nothing else is asked.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::Duration;

use ide_agent_core::diagnostics::{Diagnostic, Diagnostics};
use ide_companion::wire::WindowEvent;
use ide_process::Supervisor;
use ide_session::{Launch, LaunchError, PortableLaunch};
use ide_wire::{Content, capability};

use crate::hub::Hub;

/// How long one client may take to answer.
const WAIT: Duration = Duration::from_secs(2);

/// The language servers' diagnostics of a project as the editor of a Mac client knows them.
struct ClientDiagnostics {
    hub: Weak<Hub>,
    root: PathBuf,
}

impl Diagnostics for ClientDiagnostics {
    fn diagnostics(&self, path: Option<&Path>) -> Option<Vec<Diagnostic>> {
        let hub = self.hub.upgrade()?;
        let asked = Content::of(&WindowEvent::Diagnostics {
            root: self.root.clone(),
            path: path.map(Path::to_path_buf),
        });
        let answer = hub.ask_windows(capability::WINDOW, &asked.ok()?, WAIT)?;
        answer.read::<Option<Vec<Diagnostic>>>().ok().flatten()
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
    use ide_wire::{ClientKind, Endpoint};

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
    fn answering(endpoint: &Endpoint, answer: Option<Content>) -> Arc<Client> {
        let client = Arc::new(Client::connect(endpoint, ClientKind::Mac, "1").unwrap());
        let replier = Arc::downgrade(&client);
        client.on_question(move |question| {
            if let Some(client) = replier.upgrade() {
                client.answer(&question, answer.clone());
            }
        });
        client
    }

    fn until_greeted(hub: &Hub, macs: usize) {
        let deadline = std::time::Instant::now() + WAIT;
        while hub.window_clients().len() < macs && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn diagnostics(hub: &Arc<Hub>) -> ClientDiagnostics {
        ClientDiagnostics {
            hub: Arc::downgrade(hub),
            root: "/w".into(),
        }
    }

    fn asked() -> Content {
        let asked = WindowEvent::Diagnostics {
            root: "/w".into(),
            path: None,
        };
        Content::of(&asked).unwrap()
    }

    #[test]
    fn without_a_client_the_own_agent_reads_no_diagnostics() {
        let (_dir, _endpoint, hub) = server("ask-alone");
        assert_eq!(hub.ask_windows(capability::WINDOW, &asked(), WAIT), None);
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
        let known = Content::of(&[&problem]).unwrap();
        let _client = answering(&endpoint, Some(known));
        until_greeted(&hub, 1);
        assert_eq!(
            diagnostics(&hub).diagnostics(Some(Path::new("/w/src/main.rs"))),
            Some(vec![problem])
        );
    }

    #[test]
    fn a_client_that_does_not_answer_in_time_leaves_the_fallback() {
        let (_dir, endpoint, hub) = server("ask-silent");
        let _client = Client::connect(&endpoint, ClientKind::Mac, "1").unwrap();
        until_greeted(&hub, 1);
        let started = std::time::Instant::now();
        assert_eq!(diagnostics(&hub).diagnostics(None), None);
        assert!(started.elapsed() >= WAIT, "it waited for the client");
    }

    #[test]
    fn a_client_without_an_answer_passes_the_question_to_the_next() {
        let (_dir, endpoint, hub) = server("ask-next");
        let _first = answering(&endpoint, Some(Content::of("older").unwrap()));
        until_greeted(&hub, 1);
        let _second = answering(&endpoint, None);
        until_greeted(&hub, 2);
        let answer = hub.ask_windows(capability::WINDOW, &asked(), WAIT);
        assert_eq!(answer, Some(Content::of("older").unwrap()));
    }
}
