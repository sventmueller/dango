//! The problems of one file or of the whole project, once the servers had time to check the present text. A server does
//! not say when it is done, so its silence does. Rust's checks with the compiler only on a save, so it is told of one.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use ide_agent_core::diagnostics::Diagnostic;
use ide_agent_core::language::LanguageError;
use ide_lsp::agent::{Found, Silence};
use ide_lsp::{Language, Server, uri};

use crate::Tools;
use crate::host::LOOK;
use crate::servers::{Origin, Slot, Stands};

/// How many files are opened at most on a server that checks only open ones.
const CHECKED: usize = 100;

/// Whether the servers of `language` check the whole project by themselves.
fn checks_all(language: &Language) -> bool {
    matches!(language, Language::Rust | Language::Go | Language::Java)
}

impl Tools {
    pub(crate) fn problems_of(&self, path: &Path) -> Result<Vec<Diagnostic>, LanguageError> {
        let (slot, server, id) = self.serving(path)?;
        self.open(&slot, &server, path, &id)?;
        self.save(&slot, &server, Some(path));
        self.pull(&slot, &server, path)?;
        if !self.is_done(&slot, Some(path))? {
            return Err(still_checking());
        }
        Ok(slot.heard().problems(path, Some(path)))
    }

    pub(crate) fn problems_everywhere(&self) -> Result<Vec<Diagnostic>, LanguageError> {
        let mut found = Vec::new();
        let mut late = false;
        for ready in self.everywhere()? {
            let (slot, server) = (ready.slot, ready.server);
            if !checks_all(&slot.language) {
                self.open_sources(&slot, &server)?;
            }
            self.save(&slot, &server, None);
            if !self.is_done(&slot, None)? {
                late = true;
                self.note(format!(
                    "{} is still checking, so problems may be missing; ask again in a moment.",
                    slot.named()
                ));
            }
            let below = if self.cwd.starts_with(&self.place.folder) {
                &self.cwd
            } else {
                &self.place.folder
            };
            found.extend(slot.heard().problems(below, None));
        }
        if found.is_empty() && late {
            return Err(still_checking());
        }
        // A server does not always take back what it said of a file that is gone.
        found.retain(|problem| problem.path.exists());
        found.sort_by(|a, b| (&a.path, a.line, a.column).cmp(&(&b.path, b.line, b.column)));
        Ok(found)
    }

    /// Opens the files of `slot`, those written last first, on its server, which checks only what is open.
    fn open_sources(&self, slot: &Arc<Slot>, server: &Server) -> Result<(), LanguageError> {
        let sources = slot
            .disk()
            .as_ref()
            .map(|disk| disk.latest(|path| self.id_for(&slot.language, path)));
        let sources = sources.unwrap_or_default();
        if sources.len() > CHECKED {
            self.note(format!(
                "{} checks only the files opened on it: the {CHECKED} written last of {} were checked. Name a `path` \
                 for another file.",
                slot.named(),
                sources.len()
            ));
        }
        for (path, id) in sources.iter().take(CHECKED) {
            self.go_on()?;
            // One that cannot be read has no problems to tell.
            if self.open(slot, server, path, id).is_ok() {
                self.pull(slot, server, path)?;
            }
        }
        Ok(())
    }

    /// Tells `server` that `file` was saved, or where none is named and something changed, one of its files; Rust's then
    /// has the compiler check the workspace.
    fn save(&self, slot: &Slot, server: &Server, file: Option<&Path>) {
        let is_due = {
            let heard = slot.heard();
            heard.saved < heard.changed
        };
        let file = match file {
            Some(file) => file.to_path_buf(),
            None if slot.language == Language::Rust && is_due => match self.first_source(slot) {
                Some((file, id)) if self.open(slot, server, &file, &id).is_ok() => file,
                _ => return,
            },
            None => return,
        };
        server.save(&uri::from_path(&file));
        let mut heard = slot.heard();
        heard.saved = heard.changed;
    }

    fn first_source(&self, slot: &Slot) -> Option<(PathBuf, String)> {
        let disk = slot.disk();
        let sources = disk.as_ref()?.latest(|path| self.id_for(&slot.language, path));
        sources.into_iter().next()
    }

    /// Asks a server that sends no lists by itself for that of `path`.
    fn pull(&self, slot: &Slot, server: &Server, path: &Path) -> Result<(), LanguageError> {
        if !server.offers("diagnosticProvider", "textDocument/diagnostic") {
            return Ok(());
        }
        let uri = uri::from_path(path);
        let found = self.ask(|done| server.pull_diagnostics(&uri, done))?;
        slot.heard().publish(path.to_path_buf(), Origin::Pulled, &found);
        Ok(())
    }

    /// Waits until the server of `slot` had time to check `file`, or all it checks; whether it is done.
    fn is_done(&self, slot: &Slot, file: Option<&Path>) -> Result<bool, LanguageError> {
        let about = file.unwrap_or(&slot.root).to_path_buf();
        let (mut silence, told) = {
            let heard = slot.heard();
            let silence = Silence::new(heard.since(&about), heard.newest(file), Instant::now());
            (silence, heard.told)
        };
        loop {
            self.go_on()?;
            let starts = match slot.stands(Instant::now()) {
                Stands::Ready(_) => false,
                Stands::Starting => true,
                Stands::Absent(why) => return Err(LanguageError::Failed(why)),
                Stands::Ended => return Err(LanguageError::Cancelled),
            };
            let (newest, works) = {
                let heard = slot.heard();
                (heard.newest(file), heard.is_working())
            };
            match silence.over(newest, starts || works, Instant::now()) {
                Some(Found::Checked) => {
                    let done = !starts && !works;
                    if done {
                        slot.heard().checked.insert(about, told);
                    }
                    return Ok(done || file.is_some());
                }
                Some(Found::Late) => return Ok(false),
                None => std::thread::sleep(LOOK),
            }
        }
    }
}

fn still_checking() -> LanguageError {
    LanguageError::Failed("the language server is still checking; try again in a moment".into())
}
