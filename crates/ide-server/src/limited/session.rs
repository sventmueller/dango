//! An automation whose agent works in a session of its own (docs/phase-42.md, E665): the entries it is there for and
//! the services it may use without a question go into its prompt, and the server does the fixed steps once it ended.

use ide_automations::{Automation, Ending, Work, asking};
use ide_connectors::desk::Desk;
use ide_connectors::rights::Marks;
use ide_mcp::reading::foreign;
use serde_json::Value;

use super::files::start;
use super::news::Given;
use super::run::{ANSWER, Failed, Task, finish};
use crate::automation_book::RunId;
use crate::hub::Hub;

/// What the server does once the agent ended.
pub(crate) struct After {
    task: Task,
    given: Option<Given>,
}

/// What an agent begins with.
pub(crate) struct Before {
    pub(crate) prompt: String,
    /// Whose content the prompt holds.
    pub(crate) marks: Marks,
    pub(crate) after: After,
}

/// What the agent of `task` begins `run` with; none where nothing is new.
pub(crate) fn begin(hub: &Hub, run: &RunId, task: Task) -> Result<Option<Before>, Failed> {
    let given = match task.watched() {
        Some(_) if !task.trial => match Given::take(hub, &run.automation, &task)? {
            Some(given) => Some(given),
            None => return Ok(None),
        },
        _ => None,
    };
    let mut services = task.services(hub)?;
    let mut parts = vec![asking(&task.work.text)];
    parts.extend(described(services.desk, &task));
    if let Some((at, _)) = task.watched() {
        let entries = match &given {
            Some(given) => {
                services.heard(at)?;
                (given.batch.entries.iter()).map(|entry| entry.text.clone()).collect()
            }
            None => services.entries(at)?.0,
        };
        parts.push("What is new:".to_owned());
        parts.push(foreign("a connected service", &start(&entries.join("\n"), ANSWER)));
    }
    let marks = services.context;
    Ok(Some(Before {
        prompt: parts.join("\n\n"),
        marks,
        after: After { task, given },
    }))
}

/// What the agent has to know of the services the user chose; none where it is nothing.
fn described(desk: &Desk, task: &Task) -> Option<String> {
    let sources = task.work.sources.iter().filter(|source| !source.news);
    let sources = sources.filter_map(|source| {
        let connection = desk.get(&source.connection)?.name;
        let fixed = if source.arguments.is_empty() {
            String::new()
        } else {
            format!(", always with {}", Value::Object(source.arguments.clone()))
        };
        Some(format!("- `{}` of the connection `{connection}`{fixed}", source.action))
    });
    let sources: Vec<String> = sources.collect();
    let mut parts = Vec::new();
    if !sources.is_empty() {
        parts.push(format!(
            "The user chose these actions for this task; `use_connector` carries them out without asking them:\n{}",
            sources.join("\n")
        ));
    }
    if !task.work.steps.is_empty() {
        parts.push(
            "What your last message says before its result line is then sent on by the server to where the user decided. Write it for those readers and do not send it yourself."
                .to_owned(),
        );
    }
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// How `run` ended after its agent `said` its last words with content of `context` before it: the steps are carried
/// out, each once.
pub(crate) fn end(hub: &Hub, run: &RunId, after: &After, (said, context): (&str, Marks)) -> Ending {
    let attempt = || -> Result<Ending, Failed> {
        let mut services = after.task.services(hub)?;
        services.context = context;
        Ok(finish(
            hub,
            (run, after.task.trial),
            (&services, after.given.as_ref()),
            said,
        ))
    };
    attempt().unwrap_or_else(Failed::ending)
}

/// Whether `automation` is one whose agent works in a session.
pub(crate) fn is_one(automation: &Automation) -> bool {
    matches!(automation.work, Work::Session(_))
}
