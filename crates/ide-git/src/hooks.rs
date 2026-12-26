//! Which hook made a git command fail. git exits with 1 whatever refused, so its trace2 event stream, which records
//! every hook it starts and how each ended, tells.
#![deny(clippy::indexing_slicing)]

use std::collections::HashMap;

use serde_json::Value;

use ide_core::diag::unless_missing;

use crate::error::Result;
use crate::run::{Call, Git, Output};

const TRACE: &str = "reading which of git's hooks failed";

/// Runs `call` with a trace of its hooks; the second value names the first hook that failed.
pub(crate) fn run(git: &Git, call: Call<'_>) -> Result<(Output, Option<String>)> {
    if git.is_there() {
        // The trace file lies on the server, beside the job, and comes back with its output.
        let output = git.run(call.traced())?;
        let failed = output
            .trace
            .as_deref()
            .and_then(|trace| failed_hook(&String::from_utf8_lossy(trace)));
        return Ok((output, failed));
    }
    let dir = ide_process::private_dir::PrivateDir::new("ide-git-trace")?;
    let trace = dir.path().join("trace.json");
    let output = git.run(call.env("GIT_TRACE2_EVENT", &trace))?;
    let text = unless_missing(TRACE, &trace, std::fs::read(&trace));
    let failed = text.and_then(|text| failed_hook(&String::from_utf8_lossy(&text)));
    Ok((output, failed))
}

/// The first hook of the top git process that exited with anything but 0.
fn failed_hook(trace: &str) -> Option<String> {
    let mut started: HashMap<i64, String> = HashMap::new();
    for line in trace.lines() {
        let event = match serde_json::from_str::<Value>(line) {
            Ok(event) => event,
            Err(error) => {
                ide_core::diag::report(TRACE, error);
                continue;
            }
        };
        // git processes started by hooks write to the same file; their session ids continue the parent's after a slash.
        let field = |name: &str| event.get(name);
        if field("sid").and_then(Value::as_str).is_none_or(|sid| sid.contains('/')) {
            continue;
        }
        let Some(child) = field("child_id").and_then(Value::as_i64) else {
            continue;
        };
        match field("event").and_then(Value::as_str) {
            Some("child_start") if field("child_class").is_some_and(|class| class == "hook") => {
                let name = field("hook_name").and_then(Value::as_str).unwrap_or("hook");
                started.insert(child, name.to_string());
            }
            Some("child_exit") if field("code").and_then(Value::as_i64) != Some(0) => {
                if let Some(hook) = started.remove(&child) {
                    return Some(hook);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_failing_hook_of_the_top_process_is_named() {
        let trace = r#"{"event":"version","sid":"A"}
{"event":"child_start","sid":"A","child_id":0,"child_class":"hook","hook_name":"pre-commit"}
{"event":"child_start","sid":"A/B","child_id":0,"child_class":"hook","hook_name":"nested"}
{"event":"child_exit","sid":"A/B","child_id":0,"code":1}
{"event":"child_exit","sid":"A","child_id":0,"code":0}
not json
{"event":"child_start","sid":"A","child_id":1,"child_class":"hook","hook_name":"commit-msg"}
{"event":"child_exit","sid":"A","child_id":1,"code":3}"#;
        assert_eq!(failed_hook(trace).as_deref(), Some("commit-msg"));
    }

    #[test]
    fn hooks_that_succeed_and_other_children_are_no_failure() {
        let trace = r#"{"event":"child_start","sid":"A","child_id":0,"child_class":"?"}
{"event":"child_exit","sid":"A","child_id":0,"code":1}
{"event":"child_start","sid":"A","child_id":1,"child_class":"hook","hook_name":"pre-commit"}
{"event":"child_exit","sid":"A","child_id":1,"code":0}"#;
        assert_eq!(failed_hook(trace), None);
    }
}
