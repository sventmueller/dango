//! The language servers as agents' tools (E582). A worker waits for each answer and reads the lines it names, so the
//! main thread only hands the request on.

mod folders;
mod words;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use ide_agent_core::language::{At, Cancellation, LanguageError, LanguageTools, Location, Reply};
use ide_mcp::link::Reason;

use self::folders::Folders;
pub(super) use self::folders::shown;
use self::words::{
    applied, hover, line_of_action, line_of_call, line_of_symbol, lines_of_types, outline, places, told,
};
use super::errands::{Call, Job, path};
use crate::window::AppContext;

/// How long a call waits for a server, which may have to start and index the project first.
const WAIT: Duration = Duration::from_secs(120);

/// How long a change that already began may take to end once the wait is over.
const ENDING: Duration = Duration::from_secs(5);

/// How many agents' tools are kept; the ids of code actions an agent listed go with them.
const KEPT: usize = 32;

pub(super) fn run(cx: &Rc<AppContext>, call: Call, job: &Job) {
    let tools = tools(cx, job);
    let (cwd, project) = (job.cwd.clone(), job.project.clone());
    let named = |argument: &str| {
        let named = Some(call.text(argument)).filter(|path| !path.is_empty());
        named.map(|named| path(job, named))
    };
    let (file, to) = (named("path"), named("to"));
    let started = crate::util::spawn("mcp-code", move || {
        let folders = Folders::new(&cwd, &project);
        let told = match (call.tool.name, file, to) {
            ("move_file", Some(file), Some(to)) => moved(&*tools, &call, (file, to), &folders),
            (_, file, _) => answer(&*tools, &call, file, &folders),
        };
        match told {
            Ok(text) => call.done(text),
            Err(why) => call.fail(why),
        }
    });
    if let Err(error) = started {
        ide_core::diag::report("asking the language servers for an agent", error);
    }
}

/// The tools of the agent of `job`, whose code action ids hold from one call to the next.
fn tools(cx: &AppContext, job: &Job) -> Arc<dyn LanguageTools> {
    let mut kept = cx.tool_server().language.borrow_mut();
    let key = (job.who.clone(), job.cwd.clone());
    if kept.len() >= KEPT && !kept.contains_key(&key) {
        kept.clear();
    }
    let tools = kept
        .entry(key)
        .or_insert_with(|| ide_ui_lsp::agent_language(cx.lsp(), &job.cwd));
    Arc::clone(tools)
}

fn moved(
    tools: &dyn LanguageTools,
    call: &Call,
    (file, to): (PathBuf, PathBuf),
    folders: &Folders,
) -> Result<String, Reason> {
    let from = folders.source(&file)?;
    let to = folders.target(&from, &to)?;
    let line = format!("Moved {} to {}.", folders.display(&from), folders.display(&to));
    let changed = wait(&call.cancel, folders, |reply| {
        tools.move_file(from, to, &call.cancel, reply)
    })?;
    if changed.files.is_empty() && changed.notes.is_empty() {
        return Ok(format!("{line} Nothing else had to change."));
    }
    let more = if changed.files.is_empty() {
        changed.notes.join("\n")
    } else {
        applied(&changed, folders)
    };
    Ok(format!("{line}\n{more}"))
}

fn answer(tools: &dyn LanguageTools, call: &Call, file: Option<PathBuf>, folders: &Folders) -> Result<String, Reason> {
    let cancel = &call.cancel;
    let file = file.map(|file| folders.inside(&file)).transpose()?;
    match call.tool.name {
        "diagnostics" => {
            let found = wait(cancel, folders, |reply| tools.problems(file, cancel, reply))?;
            let lines = found.iter().map(|problem| {
                let from = problem.source.as_deref().map(|source| format!(" [{source}]"));
                format!(
                    "{}:{}:{}: {:?}: {}{}",
                    folders.display(&problem.path),
                    problem.line,
                    problem.column,
                    problem.severity,
                    problem.message,
                    from.unwrap_or_default()
                )
            });
            Ok(told(lines.collect(), "No problems."))
        }
        "symbols" => {
            let query = call.text("query").to_owned();
            let found = wait(cancel, folders, |reply| tools.symbols(query, cancel, reply))?;
            let lines = found.iter().map(|symbol| line_of_symbol(symbol, folders));
            Ok(told(lines.collect(), "No symbols."))
        }
        "apply_code_action" => {
            let id = call.number("id").ok_or("`id` is missing.")?;
            let changed = wait(cancel, folders, |reply| {
                tools.apply_code_action(id, false, cancel, reply)
            })?;
            Ok(applied(&changed, folders))
        }
        "outline" => {
            let file = file.ok_or("`path` is missing.")?;
            let entries = wait(cancel, folders, |reply| tools.outline(file, cancel, reply))?;
            Ok(outline(&entries))
        }
        "format_file" => {
            let file = file.ok_or("`path` is missing.")?;
            let changed = wait(cancel, folders, |reply| tools.format(file, cancel, reply))?;
            if changed.files.is_empty() {
                return Ok("The file is formatted already.".to_owned());
            }
            Ok(applied(&changed, folders))
        }
        _ => at_symbol(tools, call, at(call, file.ok_or("`path` is missing.")?), folders),
    }
}

/// Answers a call about the place `at`.
fn at_symbol(tools: &dyn LanguageTools, call: &Call, at: At, folders: &Folders) -> Result<String, Reason> {
    let cancel = &call.cancel;
    let flag = |name: &str| call.arguments[name].as_bool().unwrap_or_default();
    let places_of = |ask: &dyn Fn(Reply<Vec<Location>>)| Ok(places(wait(cancel, folders, ask)?, folders));
    match call.tool.name {
        "definition" => places_of(&|reply| tools.definition(at.clone(), cancel, reply)),
        "references" => places_of(&|reply| tools.references(at.clone(), cancel, reply)),
        "implementations" => places_of(&|reply| tools.implementations(at.clone(), cancel, reply)),
        "type_definition" => places_of(&|reply| tools.type_definition(at.clone(), cancel, reply)),
        "hover" => Ok(hover(wait(cancel, folders, |reply| tools.hover(at, cancel, reply))?)),
        "callers" => {
            let outgoing = flag("outgoing");
            let found = wait(cancel, folders, |reply| tools.calls(at, outgoing, cancel, reply))?;
            let lines = found.iter().map(|other| line_of_call(other, folders));
            Ok(told(lines.collect(), "No calls."))
        }
        "type_hierarchy" => {
            let subtypes = flag("subtypes");
            let found = wait(cancel, folders, |reply| tools.types(at, subtypes, cancel, reply))?;
            let none = if subtypes { "No subtypes." } else { "No supertypes." };
            Ok(told(lines_of_types(&found, folders), none))
        }
        "code_actions" => {
            let found = wait(cancel, folders, |reply| tools.code_actions(at, cancel, reply))?;
            Ok(told(
                found.iter().map(line_of_action).collect(),
                "No code actions here.",
            ))
        }
        "rename_symbol" => {
            let name = call.text("new_name").trim().to_owned();
            if name.is_empty() {
                return Err("`new_name` is empty.".into());
            }
            let changed = wait(cancel, folders, |reply| tools.rename(at, name, cancel, reply))?;
            Ok(applied(&changed, folders))
        }
        _ => Err("The app does not know this tool.".into()),
    }
}

fn at(call: &Call, path: PathBuf) -> At {
    let number = |name: &str| call.number(name).map(|n| u32::try_from(n).unwrap_or(u32::MAX).max(1));
    At {
        path,
        line: number("line").unwrap_or(1),
        symbol: Some(call.text("symbol").trim().to_owned()).filter(|symbol| !symbol.is_empty()),
        occurrence: number("occurrence").unwrap_or(1),
    }
}

/// Starts a request with `ask` and waits for its answer.
fn wait<T: Send + 'static>(cancel: &Cancellation, folders: &Folders, ask: impl FnOnce(Reply<T>)) -> Result<T, Reason> {
    let (sender, answers) = channel();
    ask(Box::new(move |answer| {
        // Nobody waits any longer once the time is up.
        let _ = sender.send(answer);
    }));
    match answers.recv_timeout(WAIT) {
        Ok(answer) => answer.map_err(|error| why(error, folders).into()),
        Err(RecvTimeoutError::Disconnected) => Err(why(LanguageError::NoServer, folders).into()),
        Err(RecvTimeoutError::Timeout) => {
            cancel.cancel();
            // A change that was already being written is told as what it is.
            if let Ok(Ok(late)) = answers.recv_timeout(ENDING) {
                return Ok(late);
            }
            Err("The language server did not answer in time; it may still index the project. Try again later.".into())
        }
    }
}

fn why(error: LanguageError, folders: &Folders) -> String {
    match error {
        LanguageError::NoServer => {
            "No language server serves this file. The user can install one in the settings; search the text meanwhile."
                .to_owned()
        }
        LanguageError::NoSymbol => {
            "The symbol does not occur on this line. Name the line where it is written, counted from 1.".to_owned()
        }
        LanguageError::Stale(path) => format!("{} changed meanwhile; ask again.", folders.display(&path)),
        LanguageError::UnknownAction(id) => format!("There is no code action {id}; list them again."),
        LanguageError::Outside(path) => {
            format!(
                "Nothing changed: it would change {}, outside the project.",
                path.display()
            )
        }
        LanguageError::Cancelled => "Cancelled.".to_owned(),
        LanguageError::Failed(why) => why,
    }
}
