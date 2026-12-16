//! The tools that ask the editor's language servers: where a symbol is defined and used, renaming it, and the code
//! actions at a line. They wait for the app's answer as long as the turn runs, and answer "no language server" where
//! the app has none for the project, as on the server.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_agent_core::language::{self as lsp, At, Cancellation, Changed, LanguageError, LanguageTools, Location};
use ide_core::LockRepairing;
use ide_core::small_file::{self, Links};
use ide_thread::ToolOutput;
use serde_json::{Value, json};

use super::{Context, Outcome, number, required, spec, text};
use crate::chat::ToolSpec;
use crate::notes::ToolNote;
use crate::policy::Action;
use crate::workspace::Workspace;

/// How long a call waits for a language server, which may still index the project.
const WAIT: Duration = Duration::from_secs(60);
/// The most places one call lists.
const MAX_PLACES: usize = 200;
/// The largest file read for the line of a place.
const LARGEST: u64 = 16 << 20;

/// The language servers of the workspace and the code actions their last listing offered.
#[derive(Clone)]
pub(crate) struct Language {
    tools: Arc<dyn LanguageTools>,
    listed: Arc<Mutex<Vec<Listed>>>,
}

/// A code action as the policy judges applying it.
#[derive(Debug, Clone)]
struct Listed {
    id: u64,
    path: PathBuf,
    title: String,
    command: Option<String>,
}

impl Language {
    pub(crate) fn new(tools: Arc<dyn LanguageTools>) -> Language {
        Language {
            tools,
            listed: Arc::default(),
        }
    }

    fn listed(&self, id: u64) -> Option<Listed> {
        self.listed
            .lock_or_reset("listed code actions")
            .iter()
            .find(|l| l.id == id)
            .cloned()
    }
}

/// The read tools, offered in every profile.
pub(super) fn read_specs() -> Vec<ToolSpec> {
    let symbol = |what: &str| {
        json!({"type": "object", "properties": {
            "path": {"type": "string"},
            "line": {"type": "integer", "minimum": 1, "description": "The line the symbol is on, from 1."},
            "symbol": {"type": "string", "description": format!("The name {what}, exactly as written on that line.")},
            "occurrence": {"type": "integer", "minimum": 1, "description": "Which occurrence on the line; 1 by default."}
        }, "required": ["path", "line", "symbol"], "additionalProperties": false})
    };
    vec![
        spec(
            "definition",
            "Find where a symbol is defined, with the editor's language server. Name a line where the symbol occurs \
             (find one with grep or read_file). Returns path:line:column: text.",
            symbol("whose definition you want"),
        ),
        spec(
            "references",
            "Find every place a symbol is used, its declaration included, with the editor's language server. Name a \
             line where the symbol occurs. Returns path:line:column: text.",
            symbol("whose uses you want"),
        ),
        spec(
            "code_actions",
            "List the quick fixes and refactorings the editor's language servers offer at a line, or at a symbol on \
             it. Each comes with an id for apply_code_action; a new listing replaces the ids.",
            json!({"type": "object", "properties": {
                "path": {"type": "string"},
                "line": {"type": "integer", "minimum": 1},
                "symbol": {"type": "string", "description": "Narrows the actions to this name on the line."},
                "occurrence": {"type": "integer", "minimum": 1}
            }, "required": ["path", "line"], "additionalProperties": false}),
        ),
    ]
}

/// The tools that change files, offered to a thread that writes.
pub(super) fn write_specs() -> Vec<ToolSpec> {
    vec![
        spec(
            "rename",
            "Rename a symbol in every file of the project with the editor's language server, as one undoable step. \
             Name a line where the symbol occurs.",
            json!({"type": "object", "properties": {
                "path": {"type": "string"},
                "line": {"type": "integer", "minimum": 1},
                "symbol": {"type": "string", "description": "The current name, exactly as written on that line."},
                "occurrence": {"type": "integer", "minimum": 1},
                "new_name": {"type": "string"}
            }, "required": ["path", "line", "symbol", "new_name"], "additionalProperties": false}),
        ),
        spec(
            "apply_code_action",
            "Apply a code action code_actions listed, by its id. One that runs a server command asks the user \
             separately.",
            json!({"type": "object", "properties": {"id": {"type": "integer", "minimum": 0}},
            "required": ["id"], "additionalProperties": false}),
        ),
    ]
}

/// Whether `name` is one of these tools.
pub(super) fn is_language_tool(name: &str) -> bool {
    matches!(
        name,
        "definition" | "references" | "code_actions" | "rename" | "apply_code_action"
    )
}

/// The card's head of a call of these tools: the symbol, the new name or the action's title.
pub(super) fn head(name: &str, input: &Value, workspace: &Workspace) -> String {
    match name {
        "rename" => format!(
            "{} → {}",
            text(input, "symbol").unwrap_or_default(),
            text(input, "new_name").unwrap_or_default()
        ),
        "apply_code_action" => number(input, "id")
            .and_then(|id| workspace.language()?.listed(id))
            .map_or_else(|| name.to_string(), |listed| listed.title),
        "code_actions" => text(input, "path")
            .map(|p| workspace.display(&workspace.resolve(p)))
            .unwrap_or_default(),
        _ => text(input, "symbol").unwrap_or_default().to_string(),
    }
}

/// What a call does, for the policy, with the resolved path a change was judged at.
pub(super) fn checked(name: &str, input: &Value, workspace: &Workspace) -> Result<(Action, Option<PathBuf>), ToolNote> {
    if name == "apply_code_action" {
        let id = number(input, "id").ok_or_else(|| ToolNote::MissingField("id".into()))?;
        let listed = workspace
            .language()
            .and_then(|language| language.listed(id))
            .ok_or(ToolNote::UnknownAction(id))?;
        guard(workspace, &listed.path, true)?;
        let (path, inside) = (workspace.display(&listed.path), workspace.reaches(&listed.path));
        let action = match listed.command {
            Some(command) => Action::ServerCommand { command, path, inside },
            None => Action::Write { path, inside },
        };
        return Ok((action, Some(listed.path)));
    }
    let real = workspace.resolve(required(input, "path")?);
    guard(workspace, &real, name == "rename")?;
    let (path, inside) = (workspace.display(&real), workspace.reaches(&real));
    Ok(match name {
        "rename" => (Action::Write { path, inside }, Some(real)),
        _ => (Action::Read { path, inside }, None),
    })
}

/// Refuses a call at `path`, a resolved path, that the agent's tools never make (E357): a server reads every file it
/// is asked about, and `write` changes it as well.
fn guard(workspace: &Workspace, path: &Path, write: bool) -> Result<(), ToolNote> {
    let refusal = workspace
        .guarded(path, false)
        .or_else(|| if write { workspace.guarded(path, true) } else { None });
    refusal.map_or(Ok(()), |refusal| Err(ToolNote::Refused(refusal)))
}

/// Runs a call the policy allowed.
pub(super) fn run(name: &str, input: &Value, context: &Context<'_>) -> Result<Outcome, ToolNote> {
    let workspace = context.workspace;
    let Some(language) = workspace.language() else {
        return Ok(Outcome::noted(ToolNote::NoLanguageServer));
    };
    let tools = &language.tools;
    match name {
        "definition" | "references" => {
            let at = at(input, context, true)?;
            let (path, line, symbol) = (at.path.clone(), at.line, at.symbol.clone().unwrap_or_default());
            let found = wait(
                context,
                |cancel, reply| {
                    if name == "definition" {
                        tools.definition(at, cancel, reply);
                    } else {
                        tools.references(at, cancel, reply);
                    }
                },
                |e| note(e, workspace, &path, line, &symbol),
            )?;
            Ok(places(&found, workspace))
        }
        "rename" => {
            let at = at(input, context, true)?;
            let new_name = required(input, "new_name")?.trim().to_string();
            if new_name.is_empty() {
                return Err(ToolNote::MissingField("new_name".into()));
            }
            let (path, line, symbol) = (at.path.clone(), at.line, at.symbol.clone().unwrap_or_default());
            let changed = wait(
                context,
                |cancel, reply| tools.rename(at, new_name, cancel, reply),
                |e| note(e, workspace, &path, line, &symbol),
            )?;
            Ok(applied(&changed, workspace))
        }
        "code_actions" => {
            let at = at(input, context, false)?;
            let (path, line, symbol) = (at.path.clone(), at.line, at.symbol.clone().unwrap_or_default());
            let listed = wait(
                context,
                |cancel, reply| tools.code_actions(at, cancel, reply),
                |e| note(e, workspace, &path, line, &symbol),
            )?;
            Ok(actions(language, &path, &listed))
        }
        "apply_code_action" => {
            let id = number(input, "id").ok_or_else(|| ToolNote::MissingField("id".into()))?;
            let listed = language.listed(id).ok_or(ToolNote::UnknownAction(id))?;
            let command = listed.command.is_some();
            let changed = wait(
                context,
                |cancel, reply| tools.apply_code_action(id, command, cancel, reply),
                |e| note(e, workspace, &listed.path, 0, ""),
            )?;
            Ok(applied(&changed, workspace))
        }
        other => Err(ToolNote::UnknownTool(other.to_string())),
    }
}

/// The symbol a call names, at the path the policy judged where it judged one.
fn at(input: &Value, context: &Context<'_>, needs_symbol: bool) -> Result<At, ToolNote> {
    let path = match context.checked {
        Some(path) => path.to_path_buf(),
        None => context.workspace.resolve(required(input, "path")?),
    };
    let line = number(input, "line").ok_or_else(|| ToolNote::MissingField("line".into()))?;
    let symbol = text(input, "symbol").map(str::trim).filter(|s| !s.is_empty());
    if needs_symbol && symbol.is_none() {
        return Err(ToolNote::MissingField("symbol".into()));
    }
    Ok(At {
        path,
        line: u32::try_from(line).unwrap_or(u32::MAX).max(1),
        symbol: symbol.map(str::to_string),
        occurrence: number(input, "occurrence").map_or(1, |n| u32::try_from(n).unwrap_or(u32::MAX)),
    })
}

/// Starts a request with `start` and waits for its answer until the turn is cancelled or `WAIT` passed, either of
/// which cancels it; `failed` words what went wrong.
fn wait<T: Send + 'static>(
    context: &Context<'_>,
    start: impl FnOnce(&Cancellation, lsp::Reply<T>),
    failed: impl Fn(LanguageError) -> ToolNote,
) -> Result<T, ToolNote> {
    let cancellation = Cancellation::new();
    let (sender, receiver) = channel();
    start(
        &cancellation,
        Box::new(move |answer| {
            let _ = sender.send(answer);
        }),
    );
    let until = Instant::now() + WAIT;
    loop {
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(answer) => return answer.map_err(failed),
            Err(RecvTimeoutError::Disconnected) => return Err(ToolNote::NoLanguageServer),
            Err(RecvTimeoutError::Timeout) if context.cancel.is_cancelled() => {
                cancellation.cancel();
                return Err(ToolNote::Withdrawn);
            }
            Err(RecvTimeoutError::Timeout) if Instant::now() >= until => {
                cancellation.cancel();
                return Err(ToolNote::NoAnswer);
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// What the card says for `error` of a call about `symbol` on `line` of `path`.
fn note(error: LanguageError, workspace: &Workspace, path: &Path, line: u32, symbol: &str) -> ToolNote {
    match error {
        LanguageError::NoServer => ToolNote::NoLanguageServer,
        LanguageError::NoSymbol => ToolNote::NoSymbol {
            path: workspace.display(path),
            line,
            symbol: symbol.to_string(),
        },
        LanguageError::Stale(path) => ToolNote::Stale(workspace.display(&path)),
        LanguageError::UnknownAction(id) => ToolNote::UnknownAction(id),
        LanguageError::Outside(path) => ToolNote::OutsideProject(workspace.display(&path)),
        LanguageError::Cancelled => ToolNote::Withdrawn,
        LanguageError::Failed(detail) => ToolNote::LanguageFailed(detail),
    }
}

/// `found` as the model reads it: one place per line with the line's text, in order and without repeats; the text only
/// where `read_file` would read it without asking, in the project or an allowed folder and no credentials.
fn places(found: &[Location], workspace: &Workspace) -> Outcome {
    let mut sorted: Vec<&Location> = found.iter().collect();
    sorted.sort_by(|a, b| (&a.path, a.line, a.utf16).cmp(&(&b.path, b.line, b.utf16)));
    sorted.dedup_by(|a, b| (&a.path, a.line, a.utf16) == (&b.path, b.line, b.utf16));
    if sorted.is_empty() {
        return Outcome {
            results: Some(0),
            ..Outcome::quiet(super::NO_MATCHES)
        };
    }
    let mut read = Lines::default();
    let lines: Vec<String> = sorted
        .iter()
        .take(MAX_PLACES)
        .map(|place| {
            let real = crate::workspace::real(&place.path);
            let readable = workspace.reaches(&real) && workspace.guarded(&real, false).is_none();
            let line = if readable {
                place.text.clone().or_else(|| read.line(&real, place.line))
            } else {
                None
            };
            let line = line.unwrap_or_default();
            let column = lsp::column(&line, place.utf16);
            format!(
                "{}:{}:{column}: {}",
                workspace.display(&place.path),
                place.line,
                line.trim()
            )
        })
        .collect();
    let mut content = lines.join("\n");
    if sorted.len() > MAX_PLACES {
        content.push_str(&format!("\n({} more places)", sorted.len() - MAX_PLACES));
    }
    Outcome {
        content,
        output: Some(ToolOutput::Text(lines.join("\n"))),
        results: u64::try_from(sorted.len()).ok(),
        ..Outcome::default()
    }
}

/// The lines of the files read for places the app does not hold, each file read once.
#[derive(Default)]
struct Lines {
    files: Vec<(PathBuf, Option<String>)>,
}

impl Lines {
    /// Line `line` of the file at `path`, a resolved path.
    fn line(&mut self, path: &Path, line: u32) -> Option<String> {
        let at = match self.files.iter().position(|(p, _)| p == path) {
            Some(at) => at,
            None => {
                let text = small_file::read_to_string(path, LARGEST, Links::Refuse).ok();
                self.files.push((path.to_path_buf(), text));
                self.files.len() - 1
            }
        };
        let text = self.files[at].1.as_deref()?;
        text.lines()
            .nth(usize::try_from(line.checked_sub(1)?).ok()?)
            .map(str::to_string)
    }
}

/// The listed actions as the model reads them; they replace what `language` listed before.
fn actions(language: &Language, path: &Path, listed: &[lsp::CodeAction]) -> Outcome {
    *language.listed.lock_or_reset("listed code actions") = listed
        .iter()
        .map(|action| Listed {
            id: action.id,
            path: path.to_path_buf(),
            title: action.title.clone(),
            command: action.command.clone(),
        })
        .collect();
    if listed.is_empty() {
        return Outcome {
            results: Some(0),
            ..Outcome::quiet("No code actions here.")
        };
    }
    let lines: Vec<String> = listed
        .iter()
        .map(|action| {
            let mut line = format!("{}: {}", action.id, action.title);
            if let Some(kind) = &action.kind {
                line.push_str(&format!(" [{kind}]"));
            }
            if let Some(command) = &action.command {
                line.push_str(&format!(" (runs the server command {command})"));
            } else if !action.edits {
                line.push_str(" (its edit comes when applied)");
            }
            line
        })
        .collect();
    Outcome {
        content: lines.join("\n"),
        output: Some(ToolOutput::Text(lines.join("\n"))),
        results: u64::try_from(listed.len()).ok(),
        ..Outcome::default()
    }
}

/// What a change did, as the model reads it.
fn applied(changed: &Changed, workspace: &Workspace) -> Outcome {
    let mut lines: Vec<String> = changed
        .files
        .iter()
        .map(|(path, edits)| {
            let plural = if *edits == 1 { "" } else { "s" };
            format!("{} ({edits} edit{plural})", workspace.display(path))
        })
        .collect();
    let mut content = if lines.is_empty() {
        "No file changed.".to_string()
    } else {
        format!("Changed {} files:\n{}", lines.len(), lines.join("\n"))
    };
    if let Some(command) = &changed.ran {
        content.push_str(&format!(
            "\nThe server command {command} ran; read the files again for what it changed."
        ));
        lines.push(command.clone());
    }
    if let Some(command) = &changed.skipped {
        content.push_str(&format!(
            "\nThe action also names the server command {command}, which did not run without approval."
        ));
    }
    Outcome {
        content,
        output: (!lines.is_empty()).then(|| ToolOutput::Text(lines.join("\n"))),
        results: u64::try_from(changed.files.len()).ok(),
        ..Outcome::default()
    }
}

#[cfg(test)]
#[path = "language_tests.rs"]
mod tests;
