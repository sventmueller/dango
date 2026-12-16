//! The language servers' diagnostics as the own agent and the Problems panel (E369) read them: kept per file as the
//! servers publish them, also for files no editor shows, so the agent's worker threads can read them without the main
//! thread.

use ide_agent_core::diagnostics as agent;
use ide_core::{LockIgnoringPoison, LockRepairing};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ide_lsp::Language;
use ide_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString};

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
    /// The project roots and languages of the servers that run, by their real path.
    served: Mutex<Vec<(PathBuf, Language)>>,
    listeners: Mutex<Vec<Listener>>,
}

fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

impl AgentDiagnostics {
    /// A server for `language` runs in `root`.
    pub(super) fn started(&self, root: &Path, language: Language) {
        self.served.lock_ignoring_poison().push((real(root), language));
    }

    /// The server for `language` in `root` stopped: what it published goes, since nothing keeps it current any more.
    pub(super) fn stopped(&self, root: &Path, language: &Language) {
        let root = real(root);
        let served_here = |s: &(PathBuf, Language)| s.0 == root && s.1 == *language;
        let mut served = self.served.lock_ignoring_poison();
        if let Some(at) = served.iter().position(served_here) {
            served.remove(at);
        }
        if served.iter().any(served_here) {
            return;
        }
        drop(served);
        self.published
            .lock_ignoring_poison()
            .retain(|path, _| !path.starts_with(&root) || super::language_of(path).is_none_or(|(l, _)| l != *language));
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
    fn below(&self, root: &Path) -> Vec<agent::Diagnostic> {
        let real_root = real(root);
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
    pub(super) fn publish(&self, path: &Path, diagnostics: &[Diagnostic]) {
        let number = self.issued.fetch_add(1, Ordering::Relaxed);
        self.publish_as(number, path, 0, diagnostics.into());
    }

    /// `publish` of the server of slot `source`, pushed or pulled, on a worker, as a long list converts for a while
    /// and the path is looked up on disk; a list published later still wins, and the lists of other servers stay.
    pub(super) fn publish_soon(self: &Arc<Self>, path: &Path, source: u64, diagnostics: Arc<[Diagnostic]>) {
        let number = self.issued.fetch_add(1, Ordering::Relaxed);
        let (shared, path) = (self.clone(), path.to_path_buf());
        let job = {
            let (path, diagnostics) = (path.clone(), diagnostics.clone());
            move || shared.publish_as(number, &path, source, diagnostics)
        };
        if ide_core::lane::WORK.try_run(job).is_err() {
            self.publish_as(number, &path, source, diagnostics);
        }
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

    fn publish_as(&self, number: u64, path: &Path, source: u64, diagnostics: Arc<[Diagnostic]>) {
        // The agent's tools name files by their real path, which a server started in a linked folder does not.
        let path = &real(path);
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
        let file = published.entry(path.clone()).or_default();
        if file.get(&source).is_some_and(|(held, _, _)| *held > number) {
            return;
        }
        file.insert(source, (number, converted, diagnostics));
        drop(published);
        self.changed();
    }
}

/// The diagnostics of the files below one project folder.
struct Published<S> {
    shared: S,
    root: PathBuf,
}

impl<S: std::ops::Deref<Target = AgentDiagnostics>> Published<S> {
    fn read(&self, path: Option<&Path>) -> Option<Vec<agent::Diagnostic>> {
        let served = self.shared.served.lock_ignoring_poison();
        if !served
            .iter()
            .any(|(root, _)| root.starts_with(&self.root) || self.root.starts_with(root))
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

impl agent::Diagnostics for Published<Arc<AgentDiagnostics>> {
    fn diagnostics(&self, path: Option<&Path>) -> Option<Vec<agent::Diagnostic>> {
        self.read(path)
    }
}

/// The diagnostics of the project at `root` in `shared`, for the own agent's diagnostics tool.
fn below(shared: &Arc<AgentDiagnostics>, root: &Path) -> Arc<dyn agent::Diagnostics> {
    Arc::new(Published {
        shared: shared.clone(),
        root: real(root),
    })
}

/// The diagnostics of the project at `root`, for the own agent's diagnostics tool; asked on the main thread, read on
/// any.
pub fn agent_diagnostics(root: &Path) -> Arc<dyn agent::Diagnostics> {
    below(&crate::host::state().lsp_diagnostics, root)
}

/// What the running servers of `state` published for the files below `root`, named below `root` as given, for the
/// Problems panel (E369); empty while no server runs there.
pub fn published_below(state: &crate::LspState, root: &Path) -> Vec<agent::Diagnostic> {
    state.lsp_diagnostics.below(root)
}

/// Calls `changed`, on any thread, whenever what the servers of `state` published changes.
pub fn on_published(state: &crate::LspState, changed: impl Fn() + Send + Sync + 'static) {
    state
        .lsp_diagnostics
        .listeners
        .lock_or_reset("diagnostics listeners")
        .push(Arc::new(changed));
}

#[cfg(test)]
mod tests {
    use ide_lsp::lsp_types::{Position, Range};

    use super::*;

    #[test]
    fn the_agent_reads_what_the_running_servers_published_below_its_project() {
        let root = std::env::temp_dir().join(format!("ide-lsp-agent-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        let file = root.join("src/lib.rs");
        std::fs::write(&file, "fn x() {}\n").unwrap();
        let problem = Diagnostic {
            range: Range::new(Position::new(0, 3), Position::new(0, 4)),
            severity: Some(DiagnosticSeverity::WARNING),
            code: Some(NumberOrString::String("dead_code".into())),
            source: Some("rustc".into()),
            message: "function `x` is never used".into(),
            ..Diagnostic::default()
        };
        let shared = Arc::new(AgentDiagnostics::default());
        let source = below(&shared, &root);
        assert!(source.diagnostics(None).is_none(), "no server runs yet");
        shared.started(&root, Language::Rust);
        shared.publish(&file, std::slice::from_ref(&problem));
        let found = source.diagnostics(None).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (
                found[0].line,
                found[0].column,
                found[0].severity,
                found[0].message.as_str()
            ),
            (1, 4, agent::Severity::Warning, "function `x` is never used [dead_code]")
        );
        assert!(source.diagnostics(Some(&root.join("src/other.rs"))).unwrap().is_empty());
        assert!(
            below(&shared, &std::env::temp_dir().join("elsewhere"))
                .diagnostics(None)
                .is_none()
        );
        shared.publish(&file, &[]);
        assert!(source.diagnostics(None).unwrap().is_empty());

        shared.publish(&file, &[problem]);
        shared.started(&root, Language::TypeScript);
        shared.stopped(&root, &Language::TypeScript);
        assert_eq!(
            source.diagnostics(None).unwrap().len(),
            1,
            "another language's server stopped"
        );
        shared.stopped(&root, &Language::Rust);
        assert!(source.diagnostics(None).is_none(), "the server stopped");
        shared.started(&root, Language::Rust);
        assert!(
            source.diagnostics(None).unwrap().is_empty(),
            "what the stopped server said is gone"
        );
        shared.stopped(&root, &Language::Rust);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_problems_panel_reads_below_its_root_and_hears_of_every_change() {
        use std::sync::atomic::AtomicUsize;
        let root = std::env::temp_dir().join(format!("ide-lsp-problems-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("main.rs");
        std::fs::write(&file, "fn main() {}\n").unwrap();
        let shared = Arc::new(AgentDiagnostics::default());
        let heard = Arc::new(AtomicUsize::new(0));
        let counter = heard.clone();
        shared.listeners.lock_ignoring_poison().push(Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        }));
        assert!(shared.below(&root).is_empty(), "no server runs");
        shared.started(&root, Language::Rust);
        shared.publish(
            &file,
            &[Diagnostic {
                message: "oops".into(),
                ..Diagnostic::default()
            }],
        );
        let found = shared.below(&root);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, file, "named below the root as given");
        assert_eq!(heard.load(Ordering::Relaxed), 1);
        shared.stopped(&root, &Language::Rust);
        assert_eq!(heard.load(Ordering::Relaxed), 2, "the stop takes them away");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_lists_of_two_servers_for_one_file_stay_side_by_side() {
        let root = std::env::temp_dir().join(format!("ide-lsp-two-servers-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("a.ts");
        std::fs::write(&file, "let a = 1;\n").unwrap();
        let shared = Arc::new(AgentDiagnostics::default());
        shared.started(&root, Language::TypeScript);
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
        shared.publish_as(3, &file, 7, vec![].into());
        assert_eq!(shared.below(&root)[0].message, "lint");
        let _ = std::fs::remove_dir_all(root);
    }
}
