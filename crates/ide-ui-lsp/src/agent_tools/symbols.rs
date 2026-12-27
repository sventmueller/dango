//! The project's symbols for an agent. Open Quickly keeps one search per folder that a new query ends, so the agent asks
//! the servers on its own and leaves the user's search alone; it shares only the servers and the survey that finds them.
//! The files TypeScript's server needs open stay open there, as those of the agent's other requests do.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_agent_core::language::{Cancellation, LanguageError, Reply, Symbol};
use ide_lsp::lsp_types::{Position, SymbolKind};
use ide_lsp::symbol_search::{is_dependency, rank};
use ide_lsp::{ProjectSymbol, Server, uri};
use ide_ui_common::util::spawn_with;

use super::gather::Gather;
use super::ready::{self, Project, still_starting, text_of};
use super::{Inner, failed, place};
use crate::LspState;
use crate::held::symbols::FoundSymbol;

/// Symbols one answer lists at most.
const LIMIT: usize = 100;

/// A file to open on a server, with its language id.
type Seed = (Server, PathBuf, String);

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
    let mut seeds: Vec<Seed> = Vec::new();
    let mut servers = Vec::new();
    for (slot, server) in ready.servers {
        if !server.offers("workspaceSymbolProvider", "workspace/symbol") {
            continue;
        }
        let planned = plan
            .iter()
            .find(|planned| planned.language == slot.language && planned.root == slot.root);
        for (path, id) in planned.into_iter().flat_map(|planned| &planned.seeds) {
            if !server.is_open(&uri::from_path(path)) {
                seeds.push((server.clone(), path.clone(), id.clone()));
            }
        }
        servers.push(server);
    }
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
    if seeds.is_empty() {
        search.ask(reply);
        return;
    }
    let way = state.way();
    let started = spawn_with("lsp-agent-seed", (search, reply), move |(search, reply)| {
        let read: Vec<(Seed, String)> = seeds
            .into_iter()
            .filter_map(|seed| text_of(&seed.1).map(|text| (seed, text)))
            .collect();
        way.soon(move |_| {
            for ((server, path, id), text) in &read {
                server.open_borrowed(&uri::from_path(path), id, text);
            }
            search.ask(reply);
        });
    });
    if let Err(((_, reply), why)) = started {
        reply(Err(LanguageError::Failed(why.0)));
    }
}

type Answer = Result<Vec<FoundSymbol>, ide_lsp::Error>;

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
        let mut texts = BTreeMap::new();
        found
            .into_iter()
            .filter_map(|found| {
                let symbol = found.symbol;
                let start = symbol.range.map_or(Position::new(0, 0), |range| range.start);
                Some(Symbol {
                    place: place(&self.inner.paths, &self.servers, &mut texts, &symbol.uri, start)?,
                    name: symbol.name,
                    kind: kind_name(symbol.kind).to_string(),
                    container: symbol.container.filter(|name| !name.is_empty()),
                    dependency: found.dependency,
                })
            })
            .collect()
    }
}

/// The `symbols` that `server` found and that lie in files, for a search in `folder`.
fn of_server(server: &Server, folder: &Path, symbols: Vec<ProjectSymbol>) -> Vec<FoundSymbol> {
    symbols
        .into_iter()
        .filter_map(|symbol| {
            let path = uri::to_path(&symbol.uri)?;
            Some(FoundSymbol {
                dependency: is_dependency(&path, folder),
                path,
                symbol,
                server: server.clone(),
            })
        })
        .collect()
}

/// All that `answers` hold; the first error where they hold nothing.
fn merged(answers: Vec<Answer>) -> Result<Vec<FoundSymbol>, LanguageError> {
    let mut found = Vec::new();
    let mut first_error = None;
    for answer in answers {
        match answer {
            Ok(symbols) => found.extend(symbols),
            Err(error) => first_error = first_error.or(Some(error)),
        }
    }
    match first_error {
        Some(error) if found.is_empty() => Err(failed(&error)),
        _ => Ok(found),
    }
}

/// The best matches for `query` among `found`, each once, the project's own before those of its dependencies.
fn best(mut found: Vec<FoundSymbol>, query: &str) -> Vec<FoundSymbol> {
    let mut seen = HashSet::new();
    found.retain(|found| {
        let start = found
            .symbol
            .range
            .map(|range| (range.start.line, range.start.character));
        seen.insert((found.path.clone(), start, found.symbol.name.clone()))
    });
    let lowered = query.to_lowercase();
    found.sort_by_cached_key(|found| order(&found.symbol.name, found.dependency, query, &lowered));
    found.truncate(LIMIT);
    found
}

/// Where a symbol `name` stands among the matches for `query`, which is `lowered` without capitals.
fn order(name: &str, dependency: bool, query: &str, lowered: &str) -> (bool, u8, usize) {
    (dependency, rank(name, query, lowered), name.len())
}

fn kind_name(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::FILE => "file",
        SymbolKind::MODULE => "module",
        SymbolKind::NAMESPACE => "namespace",
        SymbolKind::PACKAGE => "package",
        SymbolKind::CLASS => "class",
        SymbolKind::METHOD => "method",
        SymbolKind::PROPERTY => "property",
        SymbolKind::FIELD => "field",
        SymbolKind::CONSTRUCTOR => "constructor",
        SymbolKind::ENUM => "enum",
        SymbolKind::INTERFACE => "interface",
        SymbolKind::FUNCTION => "function",
        SymbolKind::VARIABLE => "variable",
        SymbolKind::CONSTANT => "constant",
        SymbolKind::STRUCT => "struct",
        SymbolKind::ENUM_MEMBER => "enum member",
        SymbolKind::EVENT => "event",
        SymbolKind::OPERATOR => "operator",
        SymbolKind::TYPE_PARAMETER => "type parameter",
        SymbolKind::STRING => "string",
        SymbolKind::NUMBER => "number",
        SymbolKind::BOOLEAN => "boolean",
        SymbolKind::ARRAY => "array",
        SymbolKind::OBJECT => "object",
        SymbolKind::KEY => "key",
        SymbolKind::NULL => "null",
        _ => "symbol",
    }
}

#[cfg(test)]
mod tests;
