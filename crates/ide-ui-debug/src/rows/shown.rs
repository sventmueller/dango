//! What the rows of the panel and the inspector show, worked out from the model without AppKit.

use splat_i18n::{t, tf};

use crate::model::Model;
use crate::model::breakpoints::Look;
use crate::model::rows::{Key, Section};
use crate::model::session::{Origin, Phase, Session};
use crate::model::variables::{Part, Path, Row, Variables};

/// How a session stands, in words.
pub(crate) fn phase_words(session: &Session) -> String {
    match &session.phase {
        Phase::Starting if session.waiting => t("Wartet auf Freigabe durch macOS …").to_string(),
        Phase::Starting => t("Startet …").to_string(),
        Phase::Running => match session.origin {
            Origin::Launched => t("Läuft").to_string(),
            Origin::Attached => t("Angehängt").to_string(),
        },
        Phase::Paused { reason, .. } => tf("Angehalten: {}", &[&reason_words(reason)]),
        Phase::Ended { code: Some(code), .. } => tf("Beendet mit Code {}", &[&code.to_string()]),
        Phase::Ended {
            problem: Some(problem), ..
        } => tf("Beendet: {}", &[problem]),
        Phase::Ended { .. } => t("Beendet").to_string(),
    }
}

/// Why a session stopped, in words, from the reason the protocol names.
fn reason_words(reason: &str) -> String {
    match reason {
        "breakpoint" | "function breakpoint" | "data breakpoint" | "instruction breakpoint" => t("Haltepunkt").into(),
        "step" => t("Schritt").into(),
        "exception" => t("Ausnahme").into(),
        "pause" => t("Pause").into(),
        "entry" => t("Programmstart").into(),
        "goto" => t("Sprung").into(),
        other => other.to_string(),
    }
}

/// A place in words, such as `main.rs:12`, its line counted from 1.
pub(crate) fn place(path: &std::path::Path, line: usize) -> String {
    let name = path
        .file_name()
        .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    format!("{name}:{}", line + 1)
}

/// A colour a row's symbol is tinted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Tint {
    Accent,
    Green,
    Orange,
    Secondary,
    Tertiary,
}

/// What a row's checkbox switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Switched {
    Filter,
    Breakpoint,
}

/// What the cell of a row shows, from which it is built.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Shown {
    Section(&'static str),
    Note(&'static str),
    TwoLines((&'static str, Tint), String, String),
    Line(Option<(&'static str, Tint)>, String, String),
    /// A checkbox with its title, whether it is on, its place among its kind, its action and, for a breakpoint the
    /// adapter could not set, why.
    Switch {
        title: String,
        on: bool,
        index: usize,
        action: Switched,
        unset: Option<String>,
    },
}

/// What the panel's row `key` shows.
pub(super) fn panel_row(model: &Model, key: &Key) -> Option<Shown> {
    Some(match key {
        Key::Section(Section::Sessions) => Shown::Section(t("Sitzungen")),
        Key::Section(Section::Breakpoints) => Shown::Section(t("Haltepunkte")),
        Key::Empty(Section::Sessions) => Shown::Note(t("Keine Debug-Sitzung")),
        Key::Empty(Section::Breakpoints) => {
            Shown::Note(t("Klicke neben eine Zeilennummer, um einen Haltepunkt zu setzen."))
        }
        Key::Session(id) => {
            let session = model.session(*id)?;
            let tint = if session.is_paused() {
                Tint::Orange
            } else if session.is_over() {
                Tint::Tertiary
            } else {
                Tint::Accent
            };
            Shown::TwoLines(("ladybug", tint), session.name.clone(), phase_words(session))
        }
        Key::Thread(id, thread) => {
            let session = model.session(*id)?;
            let known = session.thread(*thread)?;
            let detail = if session.paused_thread() == Some(*thread) {
                t("Angehalten")
            } else {
                ""
            };
            Shown::Line(
                Some(("square.stack.3d.down.right", Tint::Secondary)),
                known.name.clone(),
                detail.to_string(),
            )
        }
        Key::Frame(id, thread, index) => {
            let session = model.session(*id)?;
            let frame = session.thread(*thread)?.frames.as_ref()?.get(*index)?;
            let detail = frame.path.as_deref().map(|p| place(p, frame.line)).unwrap_or_default();
            let paused = session.paused_thread() == Some(*thread) && *index == 0;
            // The innermost frame of the stopped thread carries the arrow the editor shows, not only a colour.
            let symbol = if paused {
                ("arrowtriangle.right.fill", Tint::Green)
            } else {
                ("function", Tint::Secondary)
            };
            Shown::Line(Some(symbol), frame.name.clone(), detail)
        }
        Key::Filter(id) => {
            let index = model.filters.iter().position(|f| &f.id == id)?;
            let filter = &model.filters[index];
            Shown::Switch {
                title: filter.label.clone(),
                on: filter.enabled,
                index,
                action: Switched::Filter,
                unset: None,
            }
        }
        Key::Breakpoint(path, line) => breakpoint_row(model, path, *line)?,
    })
}

/// What the inspector's row `row` shows.
pub(super) fn inspector_row(variables: &Variables, row: &Row) -> Option<Shown> {
    Some(match row {
        Row::Part(Part::Variables) => Shown::Section(t("Variablen")),
        Row::Part(Part::Watches) => Shown::Section(t("Überwachte Ausdrücke")),
        Row::Empty(Part::Variables) => Shown::Note(if variables.frame.is_some() {
            t("Die Variablen werden gelesen …")
        } else {
            t("Variablen zeigen sich, wenn das Programm anhält.")
        }),
        Row::Empty(Part::Watches) => Shown::Note(t("Keine überwachten Ausdrücke")),
        Row::Node(Path::Watch(index, names)) if names.is_empty() => {
            let watch = variables.watches.get(*index)?;
            let value = match &watch.value {
                None => "–".to_string(),
                Some(Ok(node)) => node.value.clone(),
                Some(Err(error)) => error.clone(),
            };
            Shown::Line(Some(("eye", Tint::Secondary)), watch.expression.clone(), value)
        }
        Row::Node(path) => {
            let node = variables.node(path)?;
            let detail = match &node.kind {
                Some(kind) if !node.value.is_empty() => format!("{} ({kind})", node.value),
                _ => node.value.clone(),
            };
            Shown::Line(None, node.name.clone(), detail)
        }
    })
}

/// What the row of the breakpoint at `line` of `path` shows: a checkbox with its place and what it does.
fn breakpoint_row(model: &Model, path: &std::path::Path, line: usize) -> Option<Shown> {
    let breakpoint = model.breakpoints.at(path, line)?;
    let index = model.breakpoints.all().iter().position(|b| b == breakpoint)?;
    let mut title = place(path, line);
    let detail = breakpoint
        .log_message
        .as_deref()
        .map(|m| tf("Log: {}", &[m]))
        .or_else(|| breakpoint.condition.as_deref().map(|c| tf("Wenn {}", &[c])))
        .or_else(|| breakpoint.hit_condition.as_deref().map(|h| tf("Treffer {}", &[h])));
    if let Some(detail) = detail {
        title = format!("{title} · {detail}");
    }
    let unverified = model.breakpoints.look(path, line) == Some(Look::Unverified);
    let unset = unverified.then(|| {
        let why = model.breakpoints.check(path, line).and_then(|c| c.message.clone());
        why.map_or_else(
            || t("Haltepunkt, nicht gesetzt").to_string(),
            |why| tf("Der Debugger konnte hier keinen Haltepunkt setzen: {}", &[&why]),
        )
    });
    if unverified {
        title = format!("{title} · {}", t("nicht gesetzt"));
    }
    Some(Shown::Switch {
        title,
        on: breakpoint.enabled,
        index,
        action: Switched::Breakpoint,
        unset,
    })
}

/// How a breakpoint looks, said for VoiceOver.
pub(crate) fn look_words(look: Look) -> &'static str {
    match look {
        Look::Enabled => t("Haltepunkt"),
        Look::Disabled => t("Haltepunkt, ausgeschaltet"),
        Look::Log => t("Logpunkt"),
        Look::Conditional => t("Haltepunkt mit Bedingung"),
        Look::Unverified => t("Haltepunkt, nicht gesetzt"),
    }
}

#[cfg(test)]
mod tests;
