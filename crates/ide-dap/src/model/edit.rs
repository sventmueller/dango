//! Changing a value in the inspector while the program is stopped (E377), and completing in the debug console.

use super::variables::Path;
use super::{Effect, Model};
use crate::types::Completion;

/// How the adapter is asked to change a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// By its name below its parent (`setVariable`).
    Variable {
        /// The parent's handle for its children.
        parent: i64,
        name: String,
    },
    /// By an assignable expression (`setExpression`).
    Expression(String),
}

impl Model {
    /// How the value of the row at `path` can change now; `None` unless its session is stopped and its adapter can
    /// change it. A scope itself has no value.
    pub fn edit_target(&self, path: &Path) -> Option<Target> {
        let (session, _) = self.variables.frame?;
        let caps = &self.session(session).filter(|s| s.is_paused())?.caps;
        let node = self.variables.node(path)?;
        let parent = match path {
            Path::Scope(names) if names.len() < 2 => return None,
            _ => path.parent().and_then(|parent| self.variables.node(&parent)),
        };
        let expression = match path {
            Path::Watch(index, below) if below.is_empty() => {
                self.variables.watches.get(*index).map(|w| w.expression.clone())
            }
            _ => node.evaluate_name.clone(),
        };
        match (parent.filter(|p| p.has_children()), expression) {
            (Some(parent), _) if caps.set_variable => Some(Target::Variable {
                parent: parent.reference,
                name: node.name.clone(),
            }),
            (_, Some(expression)) if caps.set_expression => Some(Target::Expression(expression)),
            _ => None,
        }
    }

    /// The user typed `value` for the row at `path`.
    pub fn set_value(&mut self, path: &Path, value: &str) -> Vec<Effect> {
        let (Some(target), Some((session, frame))) = (self.edit_target(path), self.variables.frame) else {
            return Vec::new();
        };
        vec![Effect::SetValue {
            session,
            frame,
            target,
            value: value.to_string(),
            generation: self.variables.generation,
        }]
    }

    /// The adapter changed a value asked for in `generation`: what the inspector shows is fetched again, keeping the
    /// open rows open; nothing once another frame shows.
    pub fn value_set(&mut self, generation: u64) -> Vec<Effect> {
        let Some((session, frame)) = self.variables.frame.filter(|_| generation == self.variables.generation) else {
            return Vec::new();
        };
        let (generation, loaded) = self.variables.reload();
        let mut effects: Vec<Effect> = loaded
            .into_iter()
            .map(|(path, reference)| Effect::Children {
                session,
                reference,
                path,
                generation,
            })
            .collect();
        effects.extend(self.variables.watches.iter().map(|watch| Effect::Watch {
            session,
            frame,
            expression: watch.expression.clone(),
            generation,
        }));
        effects
    }

    /// Whether the console of session `id` can ask its adapter for completions.
    pub fn completes(&self, id: u64) -> bool {
        self.session(id).is_some_and(|s| !s.is_over() && s.caps.completions)
    }
}

/// `text` with `completion` put in for the caret at `caret`, in UTF-16 code units from 0, and the caret after it.
/// Without a start the completion replaces the word before the caret.
pub fn complete(text: &str, caret: usize, completion: &Completion) -> (String, usize) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let caret = caret.min(units.len());
    let start = match completion.start {
        Some(start) => usize::try_from(start.saturating_sub(1)).unwrap_or(caret).min(caret),
        None => word_start(&units[..caret]),
    };
    let end = match completion.length {
        Some(length) => start
            .saturating_add(usize::try_from(length).unwrap_or(0))
            .clamp(caret, units.len()),
        None => caret,
    };
    let insert: Vec<u16> = completion.insert().encode_utf16().collect();
    let mut joined = units[..start].to_vec();
    joined.extend_from_slice(&insert);
    let after = joined.len();
    joined.extend_from_slice(&units[end..]);
    (String::from_utf16_lossy(&joined), after)
}

/// Where the word ending at the end of `units` starts: after the last character that is no letter, digit or `_`.
fn word_start(units: &[u16]) -> usize {
    let text = String::from_utf16_lossy(units);
    let start = text
        .char_indices()
        .rev()
        .find(|(_, c)| !c.is_alphanumeric() && *c != '_')
        .map_or(0, |(at, c)| at + c.len_utf8());
    text[..start].encode_utf16().count()
}

#[cfg(test)]
mod tests;
