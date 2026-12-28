//! Calls of an agent one after the other, each with what its answer has to hold.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use serde_json::Value;

use super::{Stage, call};
use crate::selftest::{check, helpers};

/// The ids of the page's elements by their names, as the agent read them last.
pub(crate) type Ids = HashMap<String, String>;

pub(crate) struct Step {
    says: &'static str,
    tool: &'static str,
    arguments: Box<dyn Fn(&Ids) -> Value>,
    /// What the answer holds.
    expected: Vec<&'static str>,
    fails: bool,
}

impl Step {
    /// The tool has to refuse, saying what is expected.
    pub(crate) fn refused(mut self) -> Step {
        self.fails = true;
        self
    }
}

pub(crate) fn step(
    says: &'static str,
    tool: &'static str,
    arguments: impl Fn(&Ids) -> Value + 'static,
    expected: &[&'static str],
) -> Step {
    Step {
        says,
        tool,
        arguments: Box::new(arguments),
        expected: expected.to_vec(),
        fails: false,
    }
}

pub(crate) fn plain(says: &'static str, tool: &'static str, arguments: Value, expected: &[&'static str]) -> Step {
    step(says, tool, move |_| arguments.clone(), expected)
}

/// Takes `steps` one after the other, then goes on with `end`.
pub(crate) fn take(stage: Stage, steps: Vec<Step>, end: impl FnOnce(Stage, Rc<RefCell<Ids>>) + 'static) {
    go_on(stage, steps, Rc::default(), end);
}

/// [`take`] with the elements read before.
pub(crate) fn go_on(
    stage: Stage,
    steps: Vec<Step>,
    ids: Rc<RefCell<Ids>>,
    end: impl FnOnce(Stage, Rc<RefCell<Ids>>) + 'static,
) {
    next(stage, steps.into_iter(), ids, Box::new(end));
}

type End = Box<dyn FnOnce(Stage, Rc<RefCell<Ids>>)>;

fn next(stage: Stage, mut steps: std::vec::IntoIter<Step>, ids: Rc<RefCell<Ids>>, end: End) {
    let Some(step) = steps.next() else {
        return end(stage, ids);
    };
    let arguments = (step.arguments)(&ids.borrow());
    let then = stage.clone();
    call(&stage, step.tool, arguments, move |fine, text| {
        let holds = step.expected.iter().all(|part| text.contains(part));
        check(step.says, fine != step.fails && holds && helpers::no_alert(), &text);
        if step.tool == "browser_read" {
            ids.borrow_mut().extend(text.lines().filter_map(element));
        }
        next(then, steps, ids, end);
    });
}

/// The name and id of an element's line, such as `[e2] button "Save"`.
fn element(line: &str) -> Option<(String, String)> {
    let (id, rest) = line.split_once("[e")?.1.split_once(']')?;
    let (name, _) = rest.split_once('"')?.1.split_once('"')?;
    Some((name.to_owned(), format!("e{id}")))
}
