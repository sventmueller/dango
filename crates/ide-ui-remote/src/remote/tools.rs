//! What a remote workspace's tools need of it (E216, stage 6): whether they may run on its server, a port there
//! forwarded to this Mac's loopback, and the paths in their output turned into paths of the copy (E214).

use std::rc::Rc;

use ide_core::explain::Explained;
use ide_core::main_soon;
use ide_remote::State;

use super::Remote;
use crate::host::remotes_host;

/// Turns the paths there in a tool's output into paths of the copy, so that clicking one opens the copy's file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathsHere {
    /// The folder there as the connection resolved it and as the user typed it, the longest first.
    from: Vec<String>,
    /// The copy's folder.
    to: String,
}

impl PathsHere {
    /// The paths below one of the folders `from` there turned into paths below `to`.
    pub fn new(from: impl IntoIterator<Item = String>, to: &std::path::Path) -> PathsHere {
        let mut from: Vec<String> = from
            .into_iter()
            .map(|folder| folder.trim_end_matches('/').to_string())
            .filter(|folder| !folder.is_empty())
            .collect();
        from.sort_by_key(|folder| std::cmp::Reverse(folder.len()));
        from.dedup();
        PathsHere {
            from,
            to: to.to_string_lossy().trim_end_matches('/').to_string(),
        }
    }

    /// `text` with every path below the folder there named as the copy's.
    pub fn line(&self, text: &str) -> String {
        let mut text = text.to_string();
        for from in &self.from {
            if from == &self.to {
                continue;
            }
            text = text.replace(&format!("{from}/"), &format!("{}/", self.to));
        }
        text
    }
}

impl Remote {
    /// Whether the user let the workspace run programs on its server (E209), which its tools wait for.
    pub fn runs_there(&self) -> bool {
        self.mirror().runs_there() == Some(true)
    }

    /// What turns the paths there in a tool's output into paths of the copy below `to`, its folder as the window
    /// holds it, which may be named with its links resolved.
    pub fn paths_here(&self, to: &std::path::Path) -> PathsHere {
        let resolved = self.mirror().there(&self.base);
        let typed = ide_remote::registry::path_map(&self.base).and_then(|map| map.to_there(&self.base));
        let from = [resolved, typed]
            .into_iter()
            .flatten()
            .map(|folder| folder.to_string_lossy().into_owned());
        PathsHere::new(from, to)
    }

    /// Forwards the port `there` of the server's loopback to one of this Mac's loopback (E216) and gives `done` that
    /// port, on the main thread; a port forwarded before is given again at once. Only 127.0.0.1 listens.
    pub fn forward(self: &Rc<Self>, there: u16, done: impl FnOnce(Result<u16, Explained>) + Send + 'static) {
        if let Some(local) = self.forwarded_to(there) {
            done(Ok(local));
            return;
        }
        if self.state() != State::Connected {
            done(Err(Explained(
                splat_i18n::t("Keine Verbindung zum Server.").to_string(),
            )));
            return;
        }
        let (mirror, token) = (self.mirror(), self.token.clone());
        let name = "forwarding a port of a remote workspace";
        let work = move |done: Box<dyn FnOnce(Result<u16, Explained>) + Send>| {
            let forwarded = mirror.forward_port(there).map_err(|error| Explained(error.to_string()));
            main_soon(move || {
                if let (Ok(local), Some(remote)) = (&forwarded, remotes_host().by_token(&token)) {
                    remote.forwards.borrow_mut().push((there, *local));
                }
                done(forwarded);
            });
        };
        ide_core::thread::detach_answering(name, Box::new(done) as Box<_>, work, |done, error| {
            done(Err(Explained(error.to_string())));
        });
    }

    /// The port of this Mac that reaches the port `there`, while the connection that forwards it is open.
    pub fn forwarded_to(&self, there: u16) -> Option<u16> {
        self.forwards
            .borrow()
            .iter()
            .find(|(port, _)| *port == there)
            .map(|(_, local)| *local)
    }

    /// The ports forwarded now, each there with its port here.
    pub fn forwards(&self) -> Vec<(u16, u16)> {
        self.forwards.borrow().clone()
    }

    /// The forwards ended with the connection that held them.
    pub(super) fn forwards_ended(&self) {
        self.forwards.borrow_mut().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::PathsHere;

    #[test]
    fn paths_there_in_output_become_paths_of_the_copy() {
        let map = PathsHere::new(
            [
                "/home/sven/app/".to_string(),
                "/srv/real/app".to_string(),
                String::new(),
            ],
            std::path::Path::new("/Caches/remote/k/app"),
        );
        assert_eq!(
            map.line("--- FAIL: TestA (0.00s)\n    /srv/real/app/pkg/a_test.go:12: want 1"),
            "--- FAIL: TestA (0.00s)\n    /Caches/remote/k/app/pkg/a_test.go:12: want 1"
        );
        assert_eq!(
            map.line("at /home/sven/app/src/a.ts:3:1 and /home/sven/application/x"),
            "at /Caches/remote/k/app/src/a.ts:3:1 and /home/sven/application/x"
        );
        assert_eq!(PathsHere::default().line("/a/b"), "/a/b");
    }
}
