//! The editors' unsaved documents for the own agent's writes (E360), which its worker threads ask the main thread for.

use std::path::{Path, PathBuf};
use std::time::Duration;

use objc2::MainThreadMarker;

/// How long a write waits for the main thread's answer before it is refused.
const ANSWER: Duration = Duration::from_secs(2);

/// The app's editors as the own agent's tools see them.
pub struct EditorBuffers;

impl ide_agent::Buffers for EditorBuffers {
    fn unsaved(&self, path: &Path) -> Option<bool> {
        if MainThreadMarker::new().is_some() {
            return Some(ide_ui_common::disk::same_place(path, &crate::host::host().unsaved_documents()).is_some());
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        ide_ui_common::util::main_soon(move || {
            let _ = sender.send(crate::host::host().unsaved_documents());
        });
        let open = receiver.recv_timeout(ANSWER).ok()?;
        Some(holds(&open, path))
    }
}

/// Whether one of `open` names the file at `path`, a resolved path; reads the disk, so never on the main thread.
pub fn holds(open: &[PathBuf], path: &Path) -> bool {
    ide_core::main_guard::blocking("resolving the paths of the open editors");
    open.iter()
        .any(|open| open == path || open.canonicalize().is_ok_and(|real| real == path))
}

#[cfg(test)]
mod tests {
    use ide_agent::Buffers;

    use super::*;

    #[test]
    fn an_editor_holds_a_file_by_its_path_or_by_the_real_path_behind_a_link() {
        let scratch = ide_core::testing::scratch("own-agent-buffers");
        std::fs::create_dir_all(scratch.join("real")).unwrap();
        std::fs::write(scratch.join("real/a.rs"), "").unwrap();
        std::os::unix::fs::symlink(scratch.join("real"), scratch.join("linked")).unwrap();
        let real = scratch.join("real/a.rs").canonicalize().unwrap();
        assert!(holds(std::slice::from_ref(&real), &real));
        assert!(holds(&[scratch.join("b.rs"), scratch.join("linked/a.rs")], &real));
        assert!(!holds(&[scratch.join("b.rs")], &real), "a file that is not there");
        assert!(!holds(&[], &real));
    }

    #[test]
    fn a_write_off_the_main_thread_is_refused_when_the_main_thread_does_not_answer_in_time() {
        assert_eq!(EditorBuffers.unsaved(std::path::Path::new("/tmp/a.rs")), None);
    }
}
