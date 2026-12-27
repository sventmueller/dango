//! The language servers as agents' tools (E582). A worker waits for each answer and reads the lines it names, so the
//! main thread only hands the request on.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use ide_agent_core::language::{
    self, At, Call as Caller, Cancellation, Changed, CodeAction, LanguageError, LanguageTools, Location, Reply, Symbol,
};
use ide_core::small_file::{self, Links};
use ide_mcp::link::Reason;
use ide_mcp::reading::foreign;

use super::errands::{Call, Job, path};
use crate::window::AppContext;

/// How long a call waits for a server, which may have to start and index the project first.
const WAIT: Duration = Duration::from_secs(120);

/// The most places, symbols or problems one answer lists.
const MOST: usize = 200;

/// The largest file read for the line of a place.
const LARGEST: u64 = 16 << 20;

/// How long a change that already began may take to end once the wait is over.
const ENDING: Duration = Duration::from_secs(5);

/// How many agents' tools are kept; the ids of code actions an agent listed go with them.
const KEPT: usize = 32;

pub(super) fn run(cx: &Rc<AppContext>, call: Call, job: &Job) {
    let tools = tools(cx, job);
    let (cwd, project) = (job.cwd.clone(), job.project.clone());
    let file = Some(call.text("path"))
        .filter(|path| !path.is_empty())
        .map(|named| path(job, named));
    let started = crate::util::spawn("mcp-code", move || {
        let told = answer(&*tools, &call, file, &Folders::new(&cwd, &project));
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

/// Where the agent works, and the project it is in, by their real paths; they differ for one with a worktree of its own.
struct Folders {
    cwd: PathBuf,
    project: PathBuf,
}

/// The existing file `file` as the window of `project` names it, if it lies there or in `cwd`, where the agent works.
pub(super) fn shown(cwd: &Path, project: &Path, file: &Path) -> Result<PathBuf, Reason> {
    let folders = Folders::new(cwd, project);
    let real = folders.inside(file)?;
    if !real.is_file() {
        return Err(Reason::from(format!("{} is no file.", file.display())));
    }
    let named = [(&folders.project, project), (&folders.cwd, cwd)]
        .into_iter()
        .find_map(|(folder, named)| Some(named.join(real.strip_prefix(folder).ok()?)));
    Ok(named.unwrap_or(real))
}

impl Folders {
    fn new(cwd: &Path, project: &Path) -> Folders {
        ide_core::main_guard::blocking("resolving the folders of an agent");
        let real = |folder: &Path| folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
        Folders {
            cwd: real(cwd),
            project: real(project),
        }
    }

    /// The real path of `file`, if it lies in one of them.
    fn inside(&self, file: &Path) -> Result<PathBuf, Reason> {
        ide_core::main_guard::blocking("resolving a path an agent named");
        let real = file
            .canonicalize()
            .map_err(|_| format!("There is no file {}.", file.display()))?;
        if real.starts_with(&self.cwd) || real.starts_with(&self.project) {
            Ok(real)
        } else {
            Err(Reason::from(format!("{} is outside your project.", file.display())))
        }
    }

    /// `path` as the agent names it: from where it works, if it lies there.
    fn display(&self, path: &Path) -> String {
        path.strip_prefix(&self.cwd).unwrap_or(path).display().to_string()
    }
}

fn answer(tools: &dyn LanguageTools, call: &Call, file: Option<PathBuf>, folders: &Folders) -> Result<String, Reason> {
    let cancel = &call.cancel;
    let file = file.map(|file| folders.inside(&file)).transpose()?;
    let at = file.clone().map(|path| at(call, path));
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
            Ok(told(
                found.iter().map(|symbol| line_of_symbol(symbol, folders)).collect(),
                "No symbols.",
            ))
        }
        "apply_code_action" => {
            let id = call.number("id").ok_or("`id` is missing.")?;
            let changed = wait(cancel, folders, |reply| {
                tools.apply_code_action(id, false, cancel, reply)
            })?;
            Ok(applied(&changed, folders))
        }
        name => {
            let at = at.ok_or("`path` is missing.")?;
            match name {
                "definition" => {
                    let found = wait(cancel, folders, |reply| tools.definition(at, cancel, reply))?;
                    Ok(places(found, folders))
                }
                "references" => {
                    let found = wait(cancel, folders, |reply| tools.references(at, cancel, reply))?;
                    Ok(places(found, folders))
                }
                "callers" => {
                    let outgoing = call.arguments["outgoing"].as_bool().unwrap_or_default();
                    let found = wait(cancel, folders, |reply| tools.calls(at, outgoing, cancel, reply))?;
                    Ok(told(
                        found.iter().map(|other| line_of_call(other, folders)).collect(),
                        "No calls.",
                    ))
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

/// `lines` as one answer, at most [`MOST`], or `none`.
fn told(lines: Vec<String>, none: &str) -> String {
    if lines.is_empty() {
        return none.to_owned();
    }
    let more = lines.len().saturating_sub(MOST);
    let mut text = lines.into_iter().take(MOST).collect::<Vec<_>>().join("\n");
    if more > 0 {
        text.push_str(&format!("\n({more} more)"));
    }
    foreign("the project's code", &text)
}

/// `path:line:column: text` for each place, in order and without repeats.
fn places(mut found: Vec<Location>, folders: &Folders) -> String {
    found.sort_by(|a, b| (&a.path, a.line, a.utf16).cmp(&(&b.path, b.line, b.utf16)));
    found.dedup_by(|a, b| (&a.path, a.line, a.utf16) == (&b.path, b.line, b.utf16));
    let mut read = Lines::default();
    // Lines beyond the cut are only counted, not read.
    let lines = found.iter().enumerate().map(|(n, place)| {
        let inside = n < MOST && read.is_inside(&place.path, folders);
        if !inside {
            return format!(
                "{}:{}: (outside your project)",
                folders.display(&place.path),
                place.line
            );
        }
        let text = place.text.clone().or_else(|| read.line(&place.path, place.line));
        let text = text.unwrap_or_default();
        format!("{}: {}", position(place, &text, folders), text.trim())
    });
    told(lines.collect(), "No places.")
}

fn position(place: &Location, text: &str, folders: &Folders) -> String {
    let column = language::column(text, place.utf16);
    format!("{}:{}:{column}", folders.display(&place.path), place.line)
}

/// The files read for places the servers do not hold, each read once.
#[derive(Default)]
struct Lines {
    files: HashMap<PathBuf, Option<String>>,
    inside: HashMap<PathBuf, bool>,
}

impl Lines {
    /// Whether `path` lies where the agent may read, its links followed: a server also names the code of packages and of
    /// other projects.
    fn is_inside(&mut self, path: &Path, folders: &Folders) -> bool {
        if let Some(inside) = self.inside.get(path) {
            return *inside;
        }
        let inside = folders.inside(path).is_ok();
        self.inside.insert(path.to_path_buf(), inside);
        inside
    }

    fn line(&mut self, path: &Path, line: u32) -> Option<String> {
        let text = self
            .files
            .entry(path.to_path_buf())
            // The place is told without its text where the file cannot be read.
            .or_insert_with(|| {
                small_file::read_to_string(path, LARGEST, Links::Refuse)
                    .inspect_err(|error| ide_core::diag::report("reading a line for an agent", error))
                    .ok()
            });
        let at = usize::try_from(line.checked_sub(1)?).ok()?;
        text.as_deref()?.lines().nth(at).map(str::to_owned)
    }
}

fn line_of_symbol(symbol: &Symbol, folders: &Folders) -> String {
    let within = symbol.container.as_deref().map(|container| format!(" in {container}"));
    let place = format!("{}:{}", folders.display(&symbol.place.path), symbol.place.line);
    let foreign = if symbol.dependency { " (dependency)" } else { "" };
    format!(
        "{place}: {} {}{}{foreign}",
        symbol.kind,
        symbol.name,
        within.unwrap_or_default()
    )
}

fn line_of_call(other: &Caller, folders: &Folders) -> String {
    let lines: Vec<String> = other.calls.iter().map(ToString::to_string).collect();
    format!(
        "{}:{}: {} (calls at line {})",
        folders.display(&other.place.path),
        other.place.line,
        other.name,
        lines.join(", ")
    )
}

fn line_of_action(action: &CodeAction) -> String {
    let kind = action
        .kind
        .as_deref()
        .map(|kind| format!(" [{kind}]"))
        .unwrap_or_default();
    let note = if action.command.is_some() && !action.edits {
        " (needs a server command, so it cannot be applied here)"
    } else {
        ""
    };
    format!("{}: {}{kind}{note}", action.id, action.title)
}

fn applied(changed: &Changed, folders: &Folders) -> String {
    let mut lines: Vec<String> = (changed.files.iter())
        .map(|(path, edits)| format!("{}: {edits} changed", folders.display(path)))
        .collect();
    if lines.is_empty() {
        lines.push("No file changed.".to_owned());
    }
    if let Some(command) = &changed.skipped {
        lines.push(format!(
            "Its server command `{command}` did not run; it is not allowed here."
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(name: &str) -> (PathBuf, Folders) {
        let base = ide_core::testing::scratch(name).canonicalize().unwrap();
        let project = base.join("project");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("a.rs"), "fn a() {}\n    let 😀 = a();\n").unwrap();
        std::fs::write(base.join("secret"), "x").unwrap();
        let folders = Folders {
            cwd: project.clone(),
            project,
        };
        (base, folders)
    }

    #[test]
    fn a_link_does_not_lead_out_of_the_project() {
        let (base, folders) = folders("mcp-code-inside");
        let project = &folders.project;
        std::os::unix::fs::symlink(base.join("secret"), project.join("link")).unwrap();
        assert_eq!(folders.inside(&project.join("a.rs")), Ok(project.join("a.rs")));
        assert!(folders.inside(&project.join("link")).is_err());
        assert!(folders.inside(&project.join("../secret")).is_err());
        assert!(folders.inside(&project.join("none")).is_err());
    }

    #[test]
    fn places_come_once_and_in_order_with_their_lines() {
        let (_, folders) = folders("mcp-code-places");
        let place = |line, utf16| Location {
            path: folders.project.join("a.rs"),
            line,
            utf16,
            text: None,
        };
        let text = places(vec![place(2, 13), place(1, 3), place(2, 13)], &folders);
        assert!(
            text.contains("a.rs:1:4: fn a() {}\na.rs:2:13: let 😀 = a();\n"),
            "{text}"
        );
    }

    #[test]
    fn a_place_outside_the_project_is_named_without_its_text() {
        let (base, folders) = folders("mcp-code-outside");
        let link = folders.project.join("link");
        std::os::unix::fs::symlink(base.join("secret"), &link).unwrap();
        let place = |path| Location {
            path,
            line: 1,
            utf16: 0,
            text: Some("the secret".into()),
        };
        let text = places(vec![place(base.join("secret")), place(link)], &folders);
        assert_eq!(text.matches("(outside your project)").count(), 2, "{text}");
        assert!(!text.contains("the secret"), "{text}");
    }

    #[test]
    fn a_file_is_shown_by_the_name_its_window_has_for_it() {
        let (base, folders) = folders("mcp-code-shown");
        let named = base.join("named");
        std::os::unix::fs::symlink(&folders.project, &named).unwrap();
        let shown = |file: PathBuf| shown(&named, &named, &file);
        assert_eq!(shown(folders.project.join("a.rs")), Ok(named.join("a.rs")));
        assert_eq!(shown(named.join("./a.rs")), Ok(named.join("a.rs")));
        assert!(shown(named.join("../secret")).is_err());
        assert!(shown(named.clone()).is_err());
    }

    #[test]
    fn a_long_answer_says_how_much_is_missing() {
        let lines = (0..MOST + 5).map(|n| n.to_string()).collect();
        assert!(told(lines, "none").contains("(5 more)"));
        assert_eq!(told(Vec::new(), "none"), "none");
    }
}
