//! The language servers as agents' tools (E582). A worker waits for each answer and reads the lines it names, so the
//! main thread only hands the request on.

use std::rc::Rc;
use std::sync::Arc;

use ide_agent_core::language::LanguageTools;
use ide_mcp::code::{self, Folders};

use super::errands::{Call, Job, path};
use crate::window::AppContext;

/// How many agents' tools are kept; the ids of code actions an agent listed go with them.
const KEPT: usize = 32;

pub(super) fn run(cx: &Rc<AppContext>, call: Call, job: &Job) {
    let tools = tools(cx, job);
    let job = job.clone();
    let started = crate::util::spawn("mcp-code", move || {
        let folders = Folders::new(&job.cwd, &job.project);
        let asked = code::Call {
            tool: call.tool.name,
            arguments: &call.arguments,
            cancel: &call.cancel,
        };
        match code::run(&*tools, &asked, |named| path(&job, named), &folders) {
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
