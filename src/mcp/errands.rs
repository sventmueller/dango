//! What a server has this app do for an agent, since only the app has the browser, the editor and the language servers:
//! the call comes with the project it is about, which is mapped to this Mac's copy where the server is on another
//! machine, and the server has asked the user already where that was needed.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use ide_agent_core::language::Cancellation;
use ide_mcp::catalog::{self, Group, Tool};
use ide_mcp::link::{Outcome, Reason};
use ide_mcp::reading::{foreign, transcript};
use ide_mcp::wire::{Ask, Carry, Errand, Verdict};
use ide_server::{Client, Question};
use ide_ui_agent::AgentTab;
use ide_ui_browser::agent::Who;
use ide_ui_common::disk;
use ide_ui_common::workbench::window_of;
use ide_ui_common::workspace_host::{AsWorkspace, Trust, Workspace, WorkspaceId};
use ide_wire::{Content, Event, capability};
use serde_json::Value;

use super::{asking, browsing, code, editing, running};
use crate::window::{AppContext, WindowController};

/// How many of the last errands can be taken back.
const KEPT: usize = 256;

/// A call on its way through the app.
pub(super) struct Call {
    pub(super) tool: &'static Tool,
    pub(super) arguments: Value,
    pub(super) cancel: Cancellation,
    pub(super) reply: Reply,
}

/// Who called, and where, by the folders of this Mac.
#[derive(Clone)]
pub(super) struct Job {
    /// The server that carries the agent, whose word on what is allowed counts.
    pub(super) client: Arc<Client>,
    /// The agent and its workspace, by the machine of that server.
    pub(super) who: Who,
    /// The id of the errand, by which the server knows what is asked for it.
    pub(super) errand: String,
    pub(super) cwd: PathBuf,
    pub(super) project: PathBuf,
}

impl Job {
    /// Whether the agent works on another machine, and here is its read-only copy.
    pub(super) fn is_remote(&self) -> bool {
        self.who.machine.is_some()
    }
}

/// Where a call's outcome goes; one that is dropped says so, so that no agent waits in vain.
pub(super) struct Reply {
    to: Option<(Arc<Client>, Question)>,
    /// What it says where it is dropped.
    unfinished: &'static str,
}

impl Reply {
    fn new(client: Arc<Client>, question: Question) -> Reply {
        Reply {
            to: Some((client, question)),
            unfinished: "The app could not finish this.",
        }
    }

    /// Says `unfinished` where nothing else is answered.
    fn or_else(mut self, unfinished: &'static str) -> Reply {
        self.unfinished = unfinished;
        self
    }

    pub(super) fn done(mut self, outcome: Outcome) {
        self.send(&outcome);
    }

    fn send(&mut self, answer: &impl serde::Serialize) {
        let Some((client, question)) = self.to.take() else {
            return;
        };
        let answer = Content::of(answer)
            .inspect_err(|error| ide_core::diag::report("answering for an agent", error))
            .ok();
        crate::server_agents::off_main(move || client.answer(&question, answer));
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.send(&Outcome::failed(self.unfinished));
    }
}

impl Call {
    pub(super) fn text(&self, name: &str) -> &str {
        self.arguments[name].as_str().unwrap_or_default()
    }

    pub(super) fn number(&self, name: &str) -> Option<u64> {
        self.arguments[name].as_u64()
    }

    pub(super) fn flag(&self, name: &str) -> Option<bool> {
        self.arguments[name].as_bool()
    }

    pub(super) fn texts(&self, name: &str) -> Vec<String> {
        let texts = self.arguments[name].as_array().into_iter().flatten();
        texts.filter_map(|text| Some(text.as_str()?.to_owned())).collect()
    }

    pub(super) fn done(self, text: impl Into<String>) {
        self.reply.done(Outcome::text(text));
    }

    pub(super) fn fail(self, why: impl Into<String>) {
        self.reply.done(Outcome::failed(why));
    }
}

/// Every open workspace.
fn workspaces(cx: &AppContext) -> Vec<Workspace> {
    let mut found: Vec<Workspace> = Vec::new();
    let is_shown = |window: &WindowController| !window.is_closed() && !window.workspace().is_central();
    for controller in cx.windows().all().iter().filter(|controller| is_shown(controller)) {
        let members = crate::window::workspaces::members(controller);
        let members = (members.iter().filter(|member| is_shown(member))).map(|member| member.as_workspace());
        for workspace in members.chain([controller.as_workspace()]) {
            if !found.contains(&workspace) {
                found.push(workspace);
            }
        }
    }
    found
}

/// The agent tab of `thread` in `workspace`.
fn tab_of(cx: &AppContext, workspace: &Workspace, thread: &str) -> Option<Rc<AgentTab>> {
    (ide_ui_agent::of_workspace(cx.agent(), workspace).into_iter()).find(|tab| tab.thread_id().as_str() == thread)
}

/// The trusted open workspace of `project`, a folder of the machine whose stand-ins are in `bin` or of this Mac, with
/// where `path` there is here.
fn place(cx: &AppContext, bin: Option<&Path>, project: &Path, path: &Path) -> Option<(Workspace, PathBuf, PathBuf)> {
    workspaces(cx).into_iter().find_map(|workspace| {
        let root = workspace.project_root().filter(|_| workspace.is_trusted())?;
        let hosted = ide_remote::registry::bin_for(&root);
        if hosted.as_deref() != bin {
            return None;
        }
        if bin.is_none() {
            let same = root == project || disk::real_path(&root) == disk::real_path(project);
            return same.then(|| (workspace, root, path.to_path_buf()));
        }
        let map = ide_remote::registry::path_map(&root)?;
        (map.to_there(&root).as_deref() == Some(project)).then(|| {
            let here = map.to_here(path).unwrap_or_else(|| root.clone());
            (workspace, root, here)
        })
    })
}

/// Takes `question` of this Mac's server.
pub(crate) fn asked(cx: &AppContext, question: Question) {
    if let Some(client) = cx.server().client() {
        take(cx, None, &client, question);
    }
}

/// Takes `question` of the server of the machine whose stand-ins are in `bin`; none but these are asked of the app from
/// there.
pub(crate) fn asked_there(cx: &AppContext, bin: &Path, client: &Arc<Client>, question: Question) {
    if question.addon == capability::TOOLS {
        take(cx, Some(bin), client, question);
    } else {
        let client = Arc::clone(client);
        crate::server_agents::off_main(move || client.answer(&question, None));
    }
}

/// Handles `event` if it takes an errand back, and says whether it was about one.
pub(crate) fn heard(cx: &AppContext, event: Option<&Event>) -> bool {
    match event {
        Some(Event::Addon { addon, event }) => told(cx, addon, event),
        _ => false,
    }
}

/// [`heard`] for the news `event` of `addon`.
pub(crate) fn told(cx: &AppContext, addon: &str, event: &Content) -> bool {
    if addon != capability::TOOLS {
        return false;
    }
    if let Ok(Errand::Drop { id }) = event.read() {
        let cancel = {
            let running = cx.tool_server().running.borrow();
            (running.iter())
                .find(|(running, _)| *running == id)
                .map(|(_, cancel)| cancel.clone())
        };
        if let Some(cancel) = cancel {
            cancel.cancel();
        }
    }
    true
}

fn take(cx: &AppContext, bin: Option<&Path>, client: &Arc<Client>, question: Question) {
    let errand = question.call.read::<Errand>();
    let mut reply = Reply::new(Arc::clone(client), question);
    match errand {
        Ok(Errand::Carry(errand)) => carry(cx, bin, client, (errand, reply)),
        Ok(Errand::Ask(ask)) => ask_user(cx, bin, ask, reply),
        Ok(Errand::Drop { .. }) => reply.send(&()),
        Err(why) => reply.done(Outcome::failed(why.to_string())),
    }
}

/// Keeps how errand `id` is taken back, among those of the last that ran.
fn begun(cx: &AppContext, id: &str) -> Cancellation {
    let cancel = Cancellation::new();
    let mut running = cx.tool_server().running.borrow_mut();
    running.push_back((id.to_owned(), cancel.clone()));
    if running.len() > KEPT {
        running.pop_front();
    }
    cancel
}

fn ask_user(cx: &AppContext, bin: Option<&Path>, ask: Ask, mut reply: Reply) {
    let cancel = begun(cx, &ask.id);
    let workspace = place(cx, bin, &ask.project, &ask.project).map(|(workspace, ..)| workspace);
    let workspace = workspace.or_else(|| workspaces(cx).into_iter().next()).map(|w| w.id());
    let Some(workspace) = workspace else {
        return reply.send(&Verdict::No);
    };
    let back = cx.back();
    back.with(|cx| {
        asking::ask(cx, workspace, ask, &cancel, move |verdict| reply.send(&verdict));
    });
}

fn carry(cx: &AppContext, bin: Option<&Path>, client: &Arc<Client>, (errand, reply): (Carry, Reply)) {
    let Some(tool) = catalog::find(&errand.tool) else {
        return reply.done(Outcome::failed("The app does not know this tool."));
    };
    let call = Call {
        tool,
        arguments: errand.arguments,
        cancel: begun(cx, &errand.id),
        reply,
    };
    let Some((workspace, project, cwd)) = place(cx, bin, &errand.project, &errand.cwd) else {
        return call.fail("The project is in no open window; ask the user to open it.");
    };
    if tool.name == "read_thread" {
        return read_thread(cx, &workspace, call);
    }
    let job = Job {
        client: Arc::clone(client),
        who: Who {
            machine: bin.map(Path::to_path_buf),
            workspace: workspace.id(),
            agent: errand.agent,
        },
        errand: errand.id,
        cwd,
        project,
    };
    let back = cx.back();
    back.with(|cx| run(cx, call, &job));
}

fn run(cx: &Rc<AppContext>, call: Call, job: &Job) {
    match call.tool.group {
        Group::Code | Group::CodeChanges => code::run(cx, call, job),
        Group::Browser => browsing::run(cx, call, job),
        Group::Running => running::run(cx, call, job),
        _ => show(cx, call, job),
    }
}

/// The path `named` in a call of `job`'s agent, absolute or from where it works, on this Mac.
pub(super) fn path(job: &Job, named: &str) -> PathBuf {
    let named = Path::new(named);
    let map = ide_remote::registry::path_map(&job.project).filter(|_| named.is_absolute());
    map.and_then(|map| map.to_here(named))
        .unwrap_or_else(|| job.cwd.join(named))
}

/// `path` of this Mac as `job`'s agent names it: from where it works, else as its machine has it.
pub(super) fn named(job: &Job, path: &Path) -> String {
    if let Ok(below) = path.strip_prefix(&job.cwd) {
        return below.display().to_string();
    }
    let there = ide_remote::registry::path_map(&job.project).and_then(|map| map.to_there(path));
    there.as_deref().unwrap_or(path).display().to_string()
}

fn show(cx: &Rc<AppContext>, call: Call, job: &Job) {
    let file = path(job, call.text("path"));
    match call.tool.name {
        "show_file" => {
            let (cwd, project, workspace) = (job.cwd.clone(), job.project.clone(), job.who.workspace);
            let back = cx.back();
            let open = crate::server_agents::on_main(move |found: Result<PathBuf, Reason>| match found {
                Ok(file) => {
                    back.with(|cx| show_file(cx, workspace, &file, call));
                }
                Err(why) => call.fail(why),
            });
            crate::server_agents::off_main(move || open(ide_mcp::code::shown(&cwd, &project, &file)));
        }
        "show_changes" => match Workspace::open(job.who.workspace) {
            Some(workspace) if ide_ui_git::show_changes_of(cx.git(), &workspace, &file) => {
                call.done("The user sees the changes.");
            }
            _ => call.fail("The file has no uncommitted changes in this project."),
        },
        "editor_state" => editing::state(cx, call, job),
        _ => call.fail("The app does not know this tool."),
    }
}

/// Opens `file` in `workspace` at the line of `call`, which is answered once the file shows.
fn show_file(cx: &AppContext, workspace: WorkspaceId, file: &Path, call: Call) {
    if call.cancel.is_cancelled() {
        return call.fail("Cancelled.");
    }
    let Some(controller) = cx.windows().get(window_of(workspace).get()) else {
        return call.fail("The window of the project was closed meanwhile.");
    };
    let line = call.number("line").unwrap_or(1).saturating_sub(1);
    crate::window::reveal_line_in(&controller, file, usize::try_from(line).unwrap_or(usize::MAX));
    if ide_ui_preview::is_document(file) && controller.tabs().with_key(&file.to_string_lossy()).is_some() {
        return call.done("The user sees the file.");
    }
    let call = Call {
        reply: call.reply.or_else("The file could not be opened."),
        ..call
    };
    crate::editor::with_opened(cx.editor(), &controller, file, move |_| {
        call.done("The user sees the file.");
    });
}

/// Reads a thread of `workspace` only the app holds, as one of its own agent.
fn read_thread(cx: &AppContext, workspace: &Workspace, call: Call) {
    let Some(tab) = tab_of(cx, workspace, call.text("thread")) else {
        return call.fail("This project has no open thread with this id.");
    };
    let messages = call.number("messages").unwrap_or(20).clamp(1, 200);
    let text = transcript(&tab.view_snapshot(), usize::try_from(messages).unwrap_or(20));
    call.done(foreign("the thread", &text));
}
