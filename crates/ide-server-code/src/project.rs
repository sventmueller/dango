//! What an agent asks about the whole project: its symbols, from every server its files need.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ide_agent_core::language::{LanguageError, Symbol};
use ide_lsp::Server;
use ide_lsp::agent::{Answer, Lines, best, kind_name, merged, of_server};
use ide_lsp::lsp_types::Position;
use ide_lsp::symbol_search::{Planned, survey};

use crate::Tools;
use crate::place::meets;
use crate::servers::Slot;
use crate::tools::still_starting;

/// How long a call waits for all servers of the project together.
const LIMIT: Duration = Duration::from_secs(60);

/// A ready server of the project with what the survey found for it.
pub(crate) struct Ready {
    pub(crate) slot: Arc<Slot>,
    pub(crate) server: Server,
}

impl Tools {
    /// The servers the project's files need, those started that may be, ready and told of the present files; the agent
    /// reads in the notes which are left out. The error says why there is none.
    pub(crate) fn everywhere(&self) -> Result<Vec<Ready>, LanguageError> {
        let folder = &self.place.folder;
        let mut plan = survey(folder, &self.custom);
        plan.retain(|planned| meets(&planned.root, &self.cwd));
        if plan.is_empty() {
            return Err(LanguageError::Failed(
                "No language server serves the files of this project; search the text instead.".into(),
            ));
        }
        self.host.sort(&self.place, &mut plan);
        let mut why = None;
        let mut started = Vec::new();
        for planned in plan {
            self.go_on()?;
            match self
                .host
                .slot(&self.place, (&planned.language, &planned.root), self.over())
            {
                Ok(slot) => started.push((planned, slot)),
                Err(error) => self.left_out(&planned, error, &mut why)?,
            }
        }
        let until = Instant::now() + LIMIT;
        let mut ready = Vec::new();
        for (planned, slot) in started {
            let settled = self.settled(&slot, until);
            match settled.and_then(|server| self.caught_up(&slot, server, until)) {
                Ok(server) => {
                    for (path, id) in &planned.seeds {
                        self.seed(&slot, &server, path, id);
                    }
                    ready.push(Ready { slot, server });
                }
                Err(error) => self.left_out(&planned, error, &mut why)?,
            }
        }
        if ready.is_empty() {
            // The one reason is the answer, so it needs no note.
            self.forget_notes();
            return Err(why.unwrap_or_else(still_starting));
        }
        Ok(ready)
    }

    /// Notes that `error` keeps the server `planned` from answering, and keeps the first such error in `why`.
    fn left_out(
        &self,
        planned: &Planned,
        error: LanguageError,
        why: &mut Option<LanguageError>,
    ) -> Result<(), LanguageError> {
        let LanguageError::Failed(words) = &error else {
            return Err(error);
        };
        let root = planned.root.strip_prefix(&self.place.folder).unwrap_or(&planned.root);
        let root = if root == Path::new("") { Path::new(".") } else { root };
        self.note(format!(
            "Left out: {} in {}. {words}",
            planned.language.name(),
            root.display()
        ));
        why.get_or_insert(error);
        Ok(())
    }

    fn seed(&self, slot: &Slot, server: &Server, path: &Path, id: &str) {
        if let Err(LanguageError::Failed(why)) = self.open(slot, server, path, id) {
            ide_core::diag::report("opening a file for the language server", why);
        }
    }

    /// The symbols of the project whose names match `query`.
    pub(crate) fn search(&self, query: &str) -> Result<Vec<Symbol>, LanguageError> {
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let ready = self.everywhere()?;
        let mut answers: Vec<Answer> = Vec::new();
        for ready in &ready {
            self.go_on()?;
            let found = self.ask(|done| ready.server.project_symbols(query, done));
            match found {
                Ok(found) => answers.push(Ok(of_server(&ready.server, &self.place.folder, found))),
                Err(LanguageError::Failed(why)) => self.note(format!("{}: {why}", ready.slot.named())),
                Err(error) => return Err(error),
            }
        }
        if answers.is_empty() {
            let why = self.notes().join("\n");
            self.forget_notes();
            return Err(LanguageError::Failed(why));
        }
        let mut found = best(merged(answers)?, query);
        for found in found.iter_mut().filter(|found| found.symbol.range.is_none()) {
            let symbol = found.symbol.clone();
            // Without an answer its place is the start of its file.
            if let Ok(resolved) = self.ask(|done| found.server.resolve_project_symbol(symbol.clone(), done)) {
                found.symbol.range = resolved.range;
            }
        }
        let servers: Vec<Server> = ready.into_iter().map(|ready| ready.server).collect();
        let mut lines = Lines::new(&servers);
        let listed = found.into_iter().filter_map(|found| {
            let symbol = found.symbol;
            let start = symbol.range.map_or(Position::new(0, 0), |range| range.start);
            Some(Symbol {
                place: lines.place(&symbol.uri, start)?,
                name: symbol.name,
                kind: kind_name(symbol.kind).to_string(),
                container: symbol.container.filter(|name| !name.is_empty()),
                dependency: found.dependency,
            })
        });
        Ok(listed.collect())
    }
}
