//! A look at a stopped program: a thread's call stack and the variables of one of its frames, asked of the adapter on a
//! worker.

use std::path::Path;
use std::sync::Arc;

use ide_core::explain::Explain;
use ide_dap::{Evaluation, FrameId, Session, StackFrame, ThreadId, Variable, VariablesRef, wait};

use super::Refusal;

/// The most frames an answer lists.
const FRAMES: usize = 30;
/// The most variables an answer lists, over all levels.
const VARIABLES: usize = 150;
/// The most characters of one value.
const VALUE: usize = 300;

pub(super) struct Look {
    pub(super) session: Session,
    pub(super) thread: ThreadId,
    pub(super) frame: usize,
    pub(super) depth: usize,
    pub(super) shown: Arc<dyn Fn(&Path) -> String + Send + Sync>,
}

fn refused(error: &ide_dap::Error) -> Refusal {
    Refusal::quoting(error.explain())
}

impl Look {
    /// The call stack and the variables of the frame. Blocks for the adapter.
    pub(super) fn told(&self) -> Result<String, Refusal> {
        let threads = wait(|reply| self.session.threads(reply)).map_err(|error| refused(&error))?;
        let frames = wait(|reply| self.session.stack_trace(self.thread, reply)).map_err(|error| refused(&error))?;
        let frame = frames
            .get(self.frame)
            .ok_or_else(|| Refusal::quoting(format!("The call stack has only {} frames.", frames.len())))?;
        let mut lines = Vec::new();
        if threads.len() > 1 {
            let names = threads.iter().map(|thread| format!("{} {}", thread.id.0, thread.name));
            lines.push(format!("Threads: {}", names.collect::<Vec<_>>().join(", ")));
        }
        lines.push(format!("Call stack of thread {}:", self.thread.0));
        lines.extend(stack(&frames, self.frame, &*self.shown));
        if self.depth > 0 {
            lines.push(format!("Variables of frame {}:", self.frame));
            self.variables(frame.id, &mut lines)?;
        }
        Ok(lines.join("\n"))
    }

    fn variables(&self, frame: FrameId, lines: &mut Vec<String>) -> Result<(), Refusal> {
        let scopes = wait(|reply| self.session.scopes(frame, reply)).map_err(|error| refused(&error))?;
        let mut tree = Tree::new(&self.session);
        for scope in scopes {
            // Such as the registers or every global.
            if scope.expensive {
                lines.push(format!("{}: left out", scope.name));
                continue;
            }
            lines.push(format!("{}:", scope.name));
            tree.below(scope.variables, self.depth, 1, lines);
        }
        Ok(())
    }
}

fn stack(frames: &[StackFrame], chosen: usize, shown: &dyn Fn(&Path) -> String) -> Vec<String> {
    let mut lines: Vec<String> = (frames.iter().enumerate())
        .take(FRAMES)
        .map(|(at, frame)| {
            let mark = if at == chosen { "→" } else { " " };
            let path = frame.source.as_ref().and_then(|source| source.path.as_deref());
            let place = path.map_or_else(String::new, |path| format!(" {}:{}", shown(path), frame.line));
            format!("{mark} #{at} {}{place}", frame.name)
        })
        .collect();
    if frames.len() > FRAMES {
        lines.push(format!("  … and {} more", frames.len() - FRAMES));
    }
    lines
}

/// Asks for variables level by level until the room is used up.
struct Tree<'a> {
    session: &'a Session,
    room: usize,
}

impl Tree<'_> {
    fn new(session: &Session) -> Tree<'_> {
        Tree {
            session,
            room: VARIABLES,
        }
    }

    fn below(&mut self, of: VariablesRef, depth: usize, indent: usize, lines: &mut Vec<String>) {
        if depth == 0 || of.0 <= 0 {
            return;
        }
        let space = "  ".repeat(indent);
        let found = match wait(|reply| self.session.variables(of, reply)) {
            Ok(found) => found,
            Err(error) => return lines.push(format!("{space}(cannot be read: {})", error.explain())),
        };
        for (at, variable) in found.iter().enumerate() {
            if self.room == 0 {
                lines.push(format!(
                    "{space}… and {} more; evaluate what you need by name",
                    found.len() - at
                ));
                return;
            }
            self.room -= 1;
            lines.push(format!("{space}{}", written(variable)));
            self.below(variable.children, depth - 1, indent + 1, lines);
        }
    }
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(VALUE) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn typed(kind: Option<&str>) -> String {
    kind.map_or_else(String::new, |kind| format!(": {}", cut(kind)))
}

fn written(variable: &Variable) -> String {
    let more = if variable.children.0 > 0 { " {…}" } else { "" };
    let (kind, value) = (typed(variable.type_name.as_deref()), cut(&variable.value));
    format!("{}{kind} = {value}{more}", variable.name)
}

/// A value and `depth` levels of what it holds. Blocks for the adapter.
pub(super) fn value(session: &Session, value: &Evaluation, depth: usize) -> String {
    let mut lines = vec![format!("{}{}", value.result, typed(value.type_name.as_deref()))];
    Tree::new(session).below(value.children, depth, 1, &mut lines);
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variable(value: &str, children: i64) -> Variable {
        Variable {
            name: "n".into(),
            value: value.into(),
            type_name: Some("u32".into()),
            children: VariablesRef(children),
            evaluate_name: None,
        }
    }

    #[test]
    fn a_variable_says_its_type_its_value_and_whether_it_holds_more() {
        assert_eq!(written(&variable("4", 0)), "n: u32 = 4");
        assert_eq!(written(&variable("Vec", 7)), "n: u32 = Vec {…}");
        let long = written(&variable(&"ö".repeat(VALUE + 1), 0));
        assert!(long.ends_with("ö…"), "{long}");
    }
}
