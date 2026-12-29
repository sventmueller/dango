//! The project's symbols for an agent. Open Quickly keeps one search per folder that a new query ends, so the agent asks
//! the servers on its own and leaves the user's search alone; it shares only the servers and the survey that finds them.
//! The files TypeScript's server needs open stay open there, as those of the agent's other requests do.

use std::path::PathBuf;
use std::sync::Arc;

use ide_agent_core::language::{Cancellation, LanguageError, Reply, Symbol};
use ide_lsp::agent::{Answer, FoundSymbol, Gather, Lines, best, failed, kind_name, merged, of_server};
use ide_lsp::lsp_types::Position;
use ide_lsp::{ProjectSymbol, Server};

use super::ready::{self, Project, still_starting};
use super::{Inner, place};
use crate::LspState;

/// One search of an agent.
struct Search {
    inner: Arc<Inner>,
    folder: PathBuf,
    query: String,
    servers: Vec<Server>,
    /// Whether servers were still starting, so that finding nothing says little.
    starting: bool,
    cancel: Cancellation,
}

/// Searches the project of `inner` for symbols that match `query`.
pub(super) fn search(
    inner: &Arc<Inner>,
    state: &LspState,
    query: &str,
    cancel: &Cancellation,
    reply: Reply<Vec<Symbol>>,
) {
    let query = query.trim().to_string();
    if query.is_empty() {
        reply(Ok(Vec::new()));
        return;
    }
    let (there, cancelled) = (inner.clone(), cancel.clone());
    ready::project(inner, state, cancel, move |state, project| match project {
        Ok(project) => ask_project(there, state, project, query, cancelled, reply),
        Err(error) => reply(Err(error)),
    });
}

/// Asks the servers of `project` that search symbols, once the files they need for it are open on them.
fn ask_project(
    inner: Arc<Inner>,
    state: &LspState,
    project: Project,
    query: String,
    cancel: Cancellation,
    reply: Reply<Vec<Symbol>>,
) {
    let Project { folder, plan, ready } = project;
    let (searching, servers): (Vec<_>, Vec<_>) = ready
        .servers
        .into_iter()
        .filter(|(_, server)| server.offers("workspaceSymbolProvider", "workspace/symbol"))
        .map(|(slot, server)| ((slot, server.clone()), server))
        .unzip();
    if servers.is_empty() {
        let unsupported = ide_lsp::Error::Unsupported("workspace/symbol");
        reply(Err(if ready.starting {
            still_starting()
        } else {
            failed(&unsupported)
        }));
        return;
    }
    let search = Search {
        inner,
        folder,
        query,
        servers,
        starting: ready.starting,
        cancel,
    };
    ready::seeded(state, &plan, &searching, move |_| search.ask(reply));
}

impl Search {
    /// Asks every server for the query.
    fn ask(self, reply: Reply<Vec<Symbol>>) {
        if self.cancel.is_cancelled() {
            reply(Err(LanguageError::Cancelled));
            return;
        }
        let (servers, query) = (self.servers.clone(), self.query.clone());
        let (cancel, folder) = (self.cancel.clone(), self.folder.clone());
        let way = self.inner.way.clone();
        let gather = Gather::new(servers.len(), move |answers: Vec<Answer>| {
            way.soon(move |_| self.answered(answers, reply));
        });
        for server in servers {
            let (answered, from, folder) = (gather.clone(), server.clone(), folder.clone());
            let asked = server.project_symbols(&query, move |answer| {
                answered.add(answer.map(|symbols| of_server(&from, &folder, symbols)));
            });
            match asked {
                Ok(ticket) => cancel.on_cancel(move || ticket.cancel()),
                Err(error) => gather.add(Err(error)),
            }
        }
    }

    /// The servers gave `answers`: the best of them are listed, and those without a range asked for it first.
    fn answered(self, answers: Vec<Answer>, reply: Reply<Vec<Symbol>>) {
        let found = match merged(answers) {
            _ if self.cancel.is_cancelled() => Err(LanguageError::Cancelled),
            Ok(found) if found.is_empty() && self.starting => Err(still_starting()),
            found => found,
        };
        let found = match found {
            Ok(found) => best(found, &self.query),
            Err(error) => {
                reply(Err(error));
                return;
            }
        };
        let open: Vec<usize> = (0..found.len())
            .filter(|at| found[*at].symbol.range.is_none())
            .collect();
        let asked: Vec<(usize, Server, ProjectSymbol)> = open
            .into_iter()
            .map(|at| (at, found[at].server.clone(), found[at].symbol.clone()))
            .collect();
        let (way, cancel) = (self.inner.way.clone(), self.cancel.clone());
        let gather = Gather::new(asked.len(), move |resolved: Vec<(usize, Option<ProjectSymbol>)>| {
            way.soon(move |_| {
                let mut found = found;
                for (at, symbol) in resolved {
                    if let Some(symbol) = symbol {
                        found[at].symbol.range = symbol.range;
                    }
                }
                reply(Ok(self.listed(found)));
            });
        });
        for (at, server, symbol) in asked {
            let answered = gather.clone();
            let resolving = server.resolve_project_symbol(symbol, move |symbol| answered.add((at, symbol.ok())));
            match resolving {
                Ok(ticket) => cancel.on_cancel(move || ticket.cancel()),
                // Its place is then the start of its file.
                Err(_) => gather.add((at, None)),
            }
        }
    }

    /// `found` as the agent reads it.
    fn listed(&self, found: Vec<FoundSymbol>) -> Vec<Symbol> {
        let mut lines = Lines::new(&self.servers);
        found
            .into_iter()
            .filter_map(|found| {
                let symbol = found.symbol;
                let start = symbol.range.map_or(Position::new(0, 0), |range| range.start);
                Some(Symbol {
                    place: place(&self.inner.paths, &mut lines, &symbol.uri, start)?,
                    name: symbol.name,
                    kind: kind_name(symbol.kind).to_string(),
                    container: symbol.container.filter(|name| !name.is_empty()),
                    dependency: found.dependency,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
