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

use super::Host;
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

/// The launch `portable` describes, its own agent reading diagnostics from the clients of `host`; a remote workspace's
/// session takes this machine's login environment, which `git` holds, and the programs found there.
pub(super) fn launch(
    mut portable: PortableLaunch,
    host: &Weak<dyn Host>,
    git: &LoginGit,
) -> Result<Launch, LaunchError> {
    if portable.there.is_some() {
        portable.settle(&git.environment());
    }
    let diagnostics = Arc::new(ClientDiagnostics {
        host: Weak::clone(host),
        root: portable.folder.clone(),
    });
    portable.into_launch_with(Supervisor::global(), diagnostics)
}

#[cfg(test)]
mod tests {
    use ide_agent_core::diagnostics::Severity;
    use ide_server_common::clients::{Client, Heard};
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
