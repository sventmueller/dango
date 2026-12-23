//! The language servers' diagnostics as the own agent and the Problems panel (E369) read them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_agent_core::diagnostics as agent;
use ide_core::LockRepairing;
use ide_ui_common::disk::real_path;

use crate::published::{AgentDiagnostics, Published, real};

/// The diagnostics of the files below the project folder `root` as given, for the own agent's diagnostics tool.
struct OfProject {
    shared: Arc<AgentDiagnostics>,
    root: PathBuf,
}

impl agent::Diagnostics for OfProject {
    fn diagnostics(&self, path: Option<&Path>) -> Option<Vec<agent::Diagnostic>> {
        let root = if objc2::MainThreadMarker::new().is_some() {
            real_path(&self.root)
        } else {
            real(&self.root)
        };
        Published {
            shared: &self.shared,
            root,
        }
        .read(path)
    }
}

/// The diagnostics of the project at `root` in `shared`, for the own agent's diagnostics tool.
fn below(shared: &Arc<AgentDiagnostics>, root: &Path) -> Arc<dyn agent::Diagnostics> {
    Arc::new(OfProject {
        shared: shared.clone(),
        root: root.to_path_buf(),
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
    use std::sync::atomic::Ordering;

    use ide_core::LockIgnoringPoison;
    use ide_lsp::Language;
    use ide_lsp::lsp_types::{Diagnostic, DiagnosticSeverity, NumberOrString, Position, Range};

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
}
