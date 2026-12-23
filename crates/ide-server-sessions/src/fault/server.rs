//! The harness's server: a real hub on a socket of its own over a state folder of its own. A restart is a kill: the
//! hub writes out what it holds, its folder is copied as it is then, and the next hub starts over the copy, while the
//! old one ends its agents into the folder nobody reads again; between the copy and the start a test may change the
//! files as a crash at another moment would have left them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_server::Hub;
use ide_server_client::Client;
use ide_session::{Command, Reply};
use ide_thread::Thread;
use ide_wire::{Call, ClientKind, Endpoint};

use super::super::way::Way;
use super::WAIT;

/// One run of the server, with the harness's own connection, which no fault touches.
pub(super) struct Server {
    pub(super) hub: Arc<Hub>,
    pub(super) endpoint: Endpoint,
    pub(super) direct: Client,
    pub(super) state: PathBuf,
}

impl Server {
    /// The server's run `run` in `root`, over the state folder `state`.
    pub(super) fn start(root: &Path, run: usize, state: PathBuf) -> Server {
        std::fs::create_dir_all(&state).expect("the state folder");
        let endpoint = Endpoint::new(&root.join(format!("s{run}")), &root.join(format!("f{run}")));
        let hub = Hub::new("9.9.9", |_| {});
        hub.keep_tabs(state.join("server-state.json"));
        ide_server::serve(endpoint.listen().expect("the server listens"), Arc::clone(&hub)).expect("serves");
        let direct = Client::connect(&endpoint, ClientKind::Mac, "1").expect("the harness connects");
        Server {
            hub,
            endpoint,
            direct,
            state,
        }
    }

    /// The server is killed: what it holds is on the disk as `into`, a copy of its folder now, and its agents end
    /// into the folder it leaves. The stand-in says of each prompt that it began, which the server has heard by then.
    pub(super) fn kill(self, into: &Path) {
        let until = std::time::Instant::now() + WAIT;
        while handed_over(&self.state.join("server-prompts")) {
            assert!(
                std::time::Instant::now() < until,
                "a prompt whose agent never said that it began"
            );
            let _ = self.direct.session_list(WAIT);
        }
        self.hub.end(ide_server::Ending::Restart);
        copy(&self.state, into);
        self.stop();
    }

    /// The server ends with its agents.
    pub(super) fn stop(self) {
        let list = self.direct.session_list(WAIT);
        for entry in list.map_or_else(|_| Vec::new(), |list| list.sessions) {
            let _ = self.direct.ask(Call::EndSession { id: entry.id }, WAIT);
        }
        for list in self.direct.tabs(None, WAIT).unwrap_or_default() {
            for tab in list.tabs.iter().filter(|tab| tab.terminal.is_some()) {
                let _ = self.direct.ask(
                    Call::CloseTerminal {
                        id: tab.terminal.unwrap_or_default(),
                    },
                    WAIT,
                );
            }
        }
    }

    /// The thread of session `id` as the server holds it.
    pub(super) fn thread(&self, id: u64) -> Option<Thread> {
        match self.direct.plain(id, &Command::Thread, WAIT) {
            Ok(Reply::Thread(thread)) => Some(*thread),
            _ => None,
        }
    }

    /// The server's workspace of `folder`, made and trusted as asked.
    pub(super) fn workspace(&self, folder: &Path, trust: bool) -> String {
        let new = ide_wire::NewWorkspace {
            folder: folder.to_path_buf(),
            name: None,
            make_folder: false,
            trust,
        };
        match self.direct.call(Call::CreateWorkspace(new), WAIT) {
            Ok(ide_wire::Reply::Workspace(workspace)) => workspace.id,
            other => panic!("the server lists the folder: {other:?}"),
        }
    }
}

/// Whether a prompt the server keeps in `prompts` went to its agent, which has not shown that it took it.
fn handed_over(prompts: &Path) -> bool {
    let files = ide_core::atomic_write::json_files(prompts).unwrap_or_default();
    files.iter().any(|file| {
        let head = ide_core::atomic_write::read_json::<serde_json::Value>(file);
        head.is_ok_and(|head| head.is_some_and(|head| !head["handed"].is_null()))
    })
}

/// Copies the folder `from` into `to`, as it is now.
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("the copy's folder");
    for entry in std::fs::read_dir(from).expect("the state folder reads").flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            let _ = std::fs::copy(entry.path(), target);
        }
    }
}
