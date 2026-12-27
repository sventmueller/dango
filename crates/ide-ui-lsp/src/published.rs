//! The diagnostics the language servers publish, kept per file, also for files no editor shows, so that the agent's
//! worker threads can read them without the main thread.

use ide_agent_core::diagnostics as agent;
use ide_core::{LockIgnoringPoison, LockRepairing};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ide_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString};
use ide_ui_common::disk::{asked_within, real_path};

/// Told on any thread that what the servers published changed.
type Listener = Arc<dyn Fn() + Send + Sync>;

/// A file's lists by the slot of the server that published each, with the number of the list.
type BySource = BTreeMap<u64, (u64, Vec<agent::Diagnostic>, Arc<[Diagnostic]>)>;

/// What the running servers published, shared with the own agent's worker threads.
#[derive(Default)]
pub(crate) struct AgentDiagnostics {
    /// Per file and server slot the number of the list it holds, which a list published before never replaces, the
    /// list as the agent reads it and as the server sent it, which code actions are asked with.
    published: Mutex<BTreeMap<PathBuf, BySource>>,
    /// The number of the latest list.
    issued: AtomicU64,
    /// The number the next list had when a server or checker stopped, by its slot: a smaller one is of the server that
    /// ended, as the slot's next server takes its place under the same number.
    ended: Mutex<BTreeMap<u64, u64>>,
    /// The project roots of the servers that run and the checkers that found something, as given and by their real path.
    served: Mutex<Vec<Served>>,
    pub(crate) listeners: Mutex<Vec<Listener>>,
}

struct Served {
    /// The server's slot, or the checker's number.
    source: u64,
    root: PathBuf,
    real_root: PathBuf,
}

pub(crate) fn real(path: &Path) -> PathBuf {
    ide_core::main_guard::blocking("resolving the path of a file with diagnostics");
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

impl AgentDiagnostics {
    /// The server or checker `source` publishes for the files below `root` from now on.
    pub(crate) fn started(self: &Arc<Self>, source: u64, root: &Path) {
        {
            let mut served = self.served.lock_ignoring_poison();
            if served.iter().any(|s| s.source == source) {
                return;
            }
            served.push(Served {
                source,
                root: root.to_path_buf(),
                real_root: root.to_path_buf(),
            });
        }
        let (shared, root) = (Arc::downgrade(self), root.to_path_buf());
        // An answer after the wait still puts the real path in place.
        asked_within(&ide_core::lane::READS, move || {
            let (Some(shared), Ok(real_root)) = (shared.upgrade(), root.canonicalize()) else {
                return;
            };
            for served in shared
                .served
                .lock_repairing("the folders of the language servers", |_| {})
                .iter_mut()
            {
                if served.root == root {
                    served.real_root = real_root.clone();
                }
            }
        });
    }

    /// The server or checker `source` stopped: what it published goes, since nothing keeps it current any more.
    pub(crate) fn stopped(&self, source: u64) {
        self.ended
            .lock_repairing("the ends of the language servers", |_| {})
            .insert(source, self.issued.load(Ordering::Relaxed));
        {
            let mut served = self.served.lock_ignoring_poison();
            let before = served.len();
            served.retain(|s| s.source != source);
            if served.len() == before {
                return;
            }
        }
        self.published.lock_ignoring_poison().retain(|_, sources| {
            sources.remove(&source);
            !sources.is_empty()
        });
        self.changed();
    }

    fn changed(&self) {
        let listeners = self.listeners.lock_or_reset("diagnostics listeners").clone();
        for listener in listeners {
            listener();
        }
    }

    /// What was published for the files below `root`, by their path below `root` as given; empty while no server runs
    /// there.
    pub(crate) fn below(&self, root: &Path) -> Vec<agent::Diagnostic> {
        let real_root = real_path(root);
        let found = Published {
            shared: self,
            root: real_root.clone(),
        }
        .read(None)
        .unwrap_or_default();
        found
            .into_iter()
            .map(|mut diagnostic| {
                if let Ok(inside) = diagnostic.path.strip_prefix(&real_root) {
                    diagnostic.path = root.join(inside);
                }
                diagnostic
            })
            .collect()
    }

    /// The server published `diagnostics` for `path`, in place of what it said before.
    #[cfg(test)]
    pub(crate) fn publish(&self, path: &Path, diagnostics: &[Diagnostic]) {
        let number = self.issued.fetch_add(1, Ordering::Relaxed);
        self.publish_as(number, &real(path), 0, diagnostics.into());
    }

    /// `publish` of the server of slot `source`, pushed or pulled, on a worker, as a long list converts for a while
    /// and the path is looked up on disk; a list published later still wins, and the lists of other servers stay.
    pub(crate) fn publish_soon(self: &Arc<Self>, path: &Path, source: u64, diagnostics: Arc<[Diagnostic]>) {
        let number = self.issued.fetch_add(1, Ordering::Relaxed);
        let (shared, path) = (self.clone(), path.to_path_buf());
        let job = {
            let (path, diagnostics) = (path.clone(), diagnostics.clone());
            move || shared.publish_as(number, &real(&path), source, diagnostics)
        };
        if ide_core::lane::WORK.try_run(job).is_err() {
            self.publish_as(number, &real_path(&path), source, diagnostics);
        }
    }

    /// The number the next list gets.
    pub(crate) fn next_number(&self) -> u64 {
        self.issued.load(Ordering::Relaxed)
    }

    /// The number of the latest list published for `path`, a real path.
    pub(crate) fn newest(&self, path: &Path) -> Option<u64> {
        let published = self.published.lock_or_reset("diagnostics for the own agent");
        published.get(path)?.values().map(|(number, ..)| *number).max()
    }

    /// The problems published for `path`, a real path.
    pub(crate) fn about(&self, path: &Path) -> Vec<agent::Diagnostic> {
        let published = self.published.lock_or_reset("diagnostics for the own agent");
        let sources = published.get(path).into_iter().flat_map(BTreeMap::values);
        sources.flat_map(|(_, found, _)| found.iter().cloned()).collect()
    }

    /// What the servers published for `path`, a real path, as they sent it.
    pub(crate) fn sent(&self, path: &Path) -> Arc<[Diagnostic]> {
        self.published
            .lock_or_reset("diagnostics for the own agent")
            .get(path)
            .map_or_else(
                || Arc::from([]),
                |sources| sources.values().flat_map(|(_, _, sent)| sent.iter().cloned()).collect(),
            )
    }

    /// Notes `diagnostics` for `path`, a real path, as the agent's tools name files, which a server started in a linked
    /// folder does not.
    pub(crate) fn publish_as(&self, number: u64, path: &Path, source: u64, diagnostics: Arc<[Diagnostic]>) {
        let converted = diagnostics
            .iter()
            .map(|d| {
                let code = match &d.code {
                    Some(NumberOrString::String(code)) => format!(" [{code}]"),
                    Some(NumberOrString::Number(code)) => format!(" [{code}]"),
                    None => String::new(),
                };
                agent::Diagnostic {
                    path: path.to_path_buf(),
                    line: d.range.start.line.saturating_add(1),
                    column: d.range.start.character.saturating_add(1),
                    severity: match d.severity {
                        Some(DiagnosticSeverity::WARNING) => agent::Severity::Warning,
                        Some(DiagnosticSeverity::INFORMATION) => agent::Severity::Info,
                        Some(DiagnosticSeverity::HINT) => agent::Severity::Hint,
                        _ => agent::Severity::Error,
                    },
                    message: format!("{}{code}", d.message),
                    source: d.source.clone(),
                }
            })
            .collect();
        let mut published = self.published.lock_ignoring_poison();
        let ended = self
            .ended
            .lock_repairing("the ends of the language servers", |_| {})
            .get(&source)
            .copied();
        if ended.is_some_and(|ended| number < ended) {
            return;
        }
        let file = published.entry(path.to_path_buf()).or_default();
        if file.get(&source).is_some_and(|(held, _, _)| *held > number) {
            return;
        }
        file.insert(source, (number, converted, diagnostics));
        drop(published);
        self.changed();
    }
}

/// The diagnostics of the files below one project folder, named by its real path.
pub(crate) struct Published<'a> {
    pub(crate) shared: &'a AgentDiagnostics,
    pub(crate) root: PathBuf,
}

impl Published<'_> {
    pub(crate) fn read(&self, path: Option<&Path>) -> Option<Vec<agent::Diagnostic>> {
        let served = self.shared.served.lock_ignoring_poison();
        if !served
            .iter()
            .any(|s| s.real_root.starts_with(&self.root) || self.root.starts_with(&s.real_root))
        {
            return None;
        }
        let published = self.shared.published.lock_ignoring_poison();
        let found = published
            .iter()
            .filter(|(file, _)| path.map_or_else(|| file.starts_with(&self.root), |p| *file == p))
            .flat_map(|(_, sources)| sources.values().flat_map(|(_, found, _)| found.iter().cloned()))
            .collect();
        Some(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_of_two_servers_for_one_file_stay_side_by_side() {
        let root = std::env::temp_dir().join(format!("ide-lsp-two-servers-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.ts");
        std::fs::write(&file, "let a = 1;\n").unwrap();
        let (root, file) = (real(&root), real(&file));
        let shared = Arc::new(AgentDiagnostics::default());
        shared.started(7, &root);
        shared.started(8, &root);
        let said = |message: &str| Diagnostic {
            message: message.into(),
            ..Diagnostic::default()
        };
        shared.publish_as(1, &file, 7, vec![said("types")].into());
        shared.publish_as(2, &file, 8, vec![said("lint")].into());
        let mut found: Vec<String> = shared.below(&root).into_iter().map(|d| d.message).collect();
        found.sort();
        assert_eq!(found, ["lint", "types"]);
        shared.publish_as(0, &file, 7, vec![].into());
        assert_eq!(shared.below(&root).len(), 2, "an older list replaces nothing");
        assert_eq!((shared.newest(&file), shared.about(&file).len()), (Some(2), 2));
        assert_eq!(shared.newest(&root), None);
        shared.publish_as(3, &file, 7, vec![].into());
        assert_eq!(shared.below(&root)[0].message, "lint");
        shared.publish_as(4, &file, 7, vec![said("types")].into());
        shared.stopped(8);
        let left: Vec<String> = shared.below(&root).into_iter().map(|d| d.message).collect();
        assert_eq!(left, ["types"], "only what the stopped one said goes");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_list_still_on_its_way_when_its_server_ends_is_dropped() {
        let root = std::env::temp_dir().join(format!("ide-lsp-late-list-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.ts");
        std::fs::write(&file, "let a = 1;\n").unwrap();
        let (root, file) = (real(&root), real(&file));
        let shared = Arc::new(AgentDiagnostics::default());
        shared.started(1, &root);
        shared.started(2, &root);
        let said = Diagnostic {
            message: "old".into(),
            ..Diagnostic::default()
        };
        let number = shared.issued.fetch_add(1, Ordering::Relaxed);
        shared.stopped(1);
        shared.publish_as(number, &file, 1, vec![said.clone()].into());
        assert!(shared.below(&root).is_empty(), "the server that said it is gone");

        shared.started(1, &root);
        let number = shared.issued.fetch_add(1, Ordering::Relaxed);
        shared.publish_as(number, &file, 1, vec![said].into());
        assert_eq!(shared.below(&root).len(), 1, "the slot's next server is heard");
        let _ = std::fs::remove_dir_all(root);
    }
}
