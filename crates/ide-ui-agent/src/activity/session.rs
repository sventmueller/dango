//! A session's own lists, which the buttons in its head open: its subagents, or its background processes, each with
//! what runs above what ended.

use std::time::{Duration, SystemTime};

use ide_thread::{BackgroundItem, Subagent, TaskStatus, Thread};
use ide_ui_activity::model::{Action, Line, Tint};
use splat_i18n::{t, tf};

use super::{On, background_symbol, task_status};
use crate::format::{elapsed, tokens};
use crate::work::Part;

/// The lines of `part` of the session in tab `key`, what runs first.
pub(super) fn lines(key: &On, thread: &Thread, part: Part, now: SystemTime) -> Vec<Line> {
    let mut lines: Vec<(bool, Line)> = Vec::new();
    if part == Part::Subagents {
        for sub in thread.subagents() {
            lines.push((sub.status.is_final(), subagent_line(key, sub, now, false)));
        }
    }
    for item in thread.background().iter().filter(|b| part.holds(&b.kind)) {
        lines.push((item.status.is_final(), background_line(key, item, now, false)));
    }
    lines.sort_by_key(|(ended, _)| *ended);
    lines.into_iter().map(|(_, line)| line).collect()
}

/// A subagent's line: its sort, how it stands, how long it ran, its tokens and its last tool.
pub(super) fn subagent_line(key: &On, sub: &Subagent, now: SystemTime, indent: bool) -> Line {
    let ran = match (sub.status.is_final(), sub.ended) {
        (false, _) => now.duration_since(sub.started).unwrap_or_default(),
        (true, Some(ended)) => ended.duration_since(sub.started).unwrap_or_default(),
        (true, None) => Duration::ZERO,
    };
    let mut parts: Vec<String> = Vec::new();
    parts.extend(sub.agent_type.clone());
    if sub.status != TaskStatus::Running {
        parts.push(task_status(sub.status).to_string());
    }
    parts.push(elapsed(ran.max(sub.elapsed)));
    if sub.tokens > 0 {
        parts.push(tf("{} Tokens", &[&tokens(sub.tokens)]));
    }
    if let Some(tool) = &sub.last_tool {
        parts.push(tf("zuletzt {}", &[tool]));
    }
    let tint = if sub.status.is_final() {
        Tint::Tertiary
    } else {
        Tint::Secondary
    };
    let line = Line::new("person.2", tint, &sub.description, parts.join(" · "))
        .indented(indent)
        .button(t("Zeigen"), reveal(key, sub.key.clone()));
    match sub
        .task_id
        .clone()
        .filter(|_| sub.cancellable && !sub.status.is_final())
    {
        Some(task) => line.button(t("Stopp"), stop_task(key, task)),
        None => line,
    }
}

/// A background item's line: how it stands, how long it ran and its last line of output.
pub(super) fn background_line(key: &On, item: &BackgroundItem, now: SystemTime, indent: bool) -> Line {
    let ended = item.status.is_final();
    let mut parts = vec![task_status(item.status).to_string()];
    let until = if ended { item.ended } else { Some(now) };
    if let Some((started, until)) = item.started.zip(until) {
        parts.push(elapsed(until.duration_since(started).unwrap_or_default()));
    }
    if let Some(last) = item
        .output
        .text
        .as_deref()
        .and_then(|t| t.lines().rev().find(|l| !l.trim().is_empty()))
    {
        parts.push(last.trim().to_string());
    }
    let tint = if item.ambient || ended {
        Tint::Tertiary
    } else {
        Tint::Secondary
    };
    let line = Line::new(background_symbol(&item.kind), tint, &item.label, parts.join(" · "))
        .indented(indent)
        .button(t("Ausgabe zeigen"), show_output(key, item.id.clone()));
    if ended {
        line
    } else {
        line.button(t("Stopp"), stop_task(key, item.id.clone()))
    }
}

fn reveal(key: &On, sub: String) -> Action {
    let on = key.clone();
    Action::new(format!("reveal:{}:{sub}", key.key.get()), move || {
        on.tab(|tab| {
            tab.select();
            tab.conversation().reveal(&sub);
        });
    })
}

fn stop_task(key: &On, task: String) -> Action {
    let on = key.clone();
    Action::new(format!("stop-task:{}:{task}", key.key.get()), move || {
        on.tab(|tab| tab.stop_task(&task));
    })
}

fn show_output(key: &On, task: String) -> Action {
    let on = key.clone();
    Action::new(format!("show-output:{}:{task}", key.key.get()), move || {
        on.tab(|tab| tab.show_background_output(&task));
    })
}
