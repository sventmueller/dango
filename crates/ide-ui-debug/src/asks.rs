//! What the debugger asks a session's adapter for. The answers arrive on other threads and go back to the model on the
//! main thread by the panel's handle; those for a stop that is over carry its generation, by which the model drops them.

use ide_core::explain::Explain;
use ide_dap::persisted::ConsoleKind;
use ide_dap::{EvaluateContext, FrameId, ThreadId, VariablesRef};
use objc2::DefinedClass;

use super::model::session::Frame;
use super::model::variables::{Node, Path};
use super::panel::{DebugPanel, PanelHandle};
use ide_ui_common::util::main_soon;

/// What the adapter of session `id` answered; a failure goes to the session's console, as an empty list would claim
/// that there is nothing. One that comes after the program ran on belongs to a stop that is over.
fn answered<T>(panel: &PanelHandle, id: u64, answer: Result<T, ide_dap::Error>) -> Option<T> {
    answer
        .map_err(|error| {
            let (panel, why) = (panel.clone(), error.explain());
            main_soon(move || {
                panel.with(|p| {
                    let paused = p.read().session(id).is_some_and(|s| s.paused_thread().is_some());
                    if paused {
                        p.note_failure(id, &why);
                    }
                });
            });
        })
        .ok()
}

/// Has a refusal of what session `id` was sent said in its console, unless the session is over.
pub(super) fn taken<T>(panel: PanelHandle, id: u64) -> ide_dap::Reply<T> {
    Box::new(move |answer| {
        let Err(error) = answer else { return };
        let why = error.explain();
        main_soon(move || {
            panel.with(|p| {
                if p.read().session(id).is_some_and(|s| !s.is_over()) {
                    p.note_failure(id, &why);
                }
            });
        });
    })
}

/// The frame of session `id` the user looks at while it is paused.
pub(super) fn selected_frame(panel: &DebugPanel, id: u64) -> Option<FrameId> {
    let model = panel.read();
    let (session, frame) = model.frame()?;
    (session == id).then_some(FrameId(frame.id))
}

pub(super) fn threads(panel: &DebugPanel, id: u64) {
    let Some(session) = panel.ivars().running.get(id) else {
        return;
    };
    let panel = panel.handle();
    session.threads(Box::new(move |answer| {
        let Some(threads) = answered(&panel, id, answer) else {
            return;
        };
        let threads: Vec<(i64, String)> = threads.into_iter().map(|t| (t.id.0, t.name)).collect();
        main_soon(move || {
            panel.with(|p| {
                p.model().threads(id, threads);
                p.refresh_soon(true);
            });
        });
    }));
}

pub(super) fn stack(panel: &DebugPanel, id: u64, thread: i64) {
    let Some(session) = panel.ivars().running.get(id) else {
        return;
    };
    let panel = panel.handle();
    session.stack_trace(
        ThreadId(thread),
        Box::new(move |answer| {
            let Some(frames) = answered(&panel, id, answer) else {
                return;
            };
            let frames: Vec<Frame> = frames
                .into_iter()
                .map(|f| Frame {
                    id: f.id.0,
                    name: f.name,
                    path: f.source.and_then(|s| s.path),
                    line: usize::try_from(f.line.saturating_sub(1)).unwrap_or(0),
                    column: usize::try_from(f.column.saturating_sub(1)).unwrap_or(0),
                })
                .collect();
            main_soon(move || panel.with(|p| p.stack_came(id, thread, frames)));
        }),
    );
}

pub(super) fn scopes(panel: &DebugPanel, id: u64, frame: i64, generation: u64) {
    let Some(session) = panel.ivars().running.get(id) else {
        return;
    };
    let panel = panel.handle();
    session.scopes(
        FrameId(frame),
        Box::new(move |answer| {
            let Some(scopes) = answered(&panel, id, answer) else {
                return;
            };
            let nodes: Vec<Node> = scopes
                .into_iter()
                .map(|s| Node::new(s.name, "", s.variables.0))
                .collect();
            main_soon(move || {
                panel.with(|p| {
                    let effects = p.model().scopes(generation, nodes);
                    p.apply_soon(effects, false);
                });
            });
        }),
    );
}

pub(super) fn children(panel: &DebugPanel, id: u64, reference: i64, path: Path, generation: u64) {
    let Some(session) = panel.ivars().running.get(id) else {
        return;
    };
    let panel = panel.handle();
    session.variables(
        VariablesRef(reference),
        Box::new(move |answer| {
            let Some(variables) = answered(&panel, id, answer) else {
                return;
            };
            let nodes: Vec<Node> = variables
                .into_iter()
                .map(|v| {
                    let mut node = Node::new(v.name, v.value, v.children.0).with_evaluate_name(v.evaluate_name);
                    node.kind = v.type_name;
                    node
                })
                .collect();
            main_soon(move || {
                panel.with(|p| {
                    if p.model().variables.set_children(generation, &path, nodes) {
                        p.refresh_soon(false);
                    }
                });
            });
        }),
    );
}

pub(super) fn watch(panel: &DebugPanel, id: u64, frame: i64, expression: String, generation: u64) {
    let Some(session) = panel.ivars().running.get(id) else {
        return;
    };
    let panel = panel.handle();
    let asked = expression.clone();
    session.evaluate(
        &asked,
        Some(FrameId(frame)),
        EvaluateContext::Watch,
        Box::new(move |answer| {
            let value = answer
                .map(|e| {
                    let mut node = Node::new("", e.result, e.children.0);
                    node.kind = e.type_name;
                    node
                })
                .map_err(|e| e.explain());
            main_soon(move || {
                panel.with(|p| {
                    if p.model().variables.set_watch(generation, &expression, value) {
                        p.refresh_soon(false);
                    }
                });
            });
        }),
    );
}

/// Evaluates `expression` typed into the console of session `id`, in its selected frame while it is paused.
pub(super) fn evaluate(panel: &DebugPanel, id: u64, expression: &str) {
    let Some(session) = panel.ivars().running.get(id) else {
        return;
    };
    let frame = selected_frame(panel, id);
    let panel = panel.handle();
    session.evaluate(
        expression,
        frame,
        EvaluateContext::Repl,
        Box::new(move |answer| {
            main_soon(move || {
                panel.with(|p| {
                    if let Some(console) = p.console_for(id) {
                        match answer {
                            Ok(value) => console.push(ConsoleKind::Result, &value.result),
                            Err(error) => console.push(ConsoleKind::Error, &error.explain()),
                        }
                    }
                });
            });
        }),
    );
}
