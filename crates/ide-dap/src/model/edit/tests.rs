use std::path::PathBuf;

use crate::model::session::{Caps, Frame, Origin, Session};
use crate::model::variables::{Node, Path};
use crate::persisted::Debugging;

use super::*;

fn caps(set_variable: bool, set_expression: bool) -> Caps {
    Caps {
        set_variable,
        set_expression,
        completions: true,
        ..Caps::default()
    }
}

fn node(name: &str, value: &str, reference: i64, evaluate: Option<&str>) -> Node {
    let mut node = Node::new(name, value, reference);
    node.evaluate_name = evaluate.map(str::to_string);
    node
}

fn locals() -> Path {
    Path::Scope(vec!["Locals".into()])
}

/// A model stopped in frame 1000 of session 1, with `n` and an open `point { x }` among its locals and the watch `n`.
fn stopped(caps: Caps) -> Model {
    let mut model = Model::new(Debugging {
        watches: vec!["n".into()],
        ..Debugging::default()
    });
    model.started(Session::new(1, "shop", Origin::Launched));
    model.capabilities(1, caps);
    model.stopped(1, 1, "breakpoint");
    let frame = Frame {
        id: 1000,
        name: "main".into(),
        path: Some(PathBuf::from("/p/src/main.rs")),
        line: 3,
        column: 0,
    };
    model.stack(1, 1, vec![frame]);
    let generation = model.variables.generation;
    model.scopes(generation, vec![Node::new("Locals", "", 7)]);
    let point = locals().child("point");
    model.variables.set_children(
        generation,
        &locals(),
        vec![node("n", "3", 0, Some("n")), node("point", "Point", 9, Some("point"))],
    );
    model
        .variables
        .set_children(generation, &point, vec![node("x", "1", 0, Some("point.x"))]);
    model.variables.set_watch(generation, "n", Ok(Node::new("", "3", 0)));
    model
}

#[test]
fn a_variable_changes_by_its_name_below_its_parent_where_the_adapter_can() {
    let model = stopped(caps(true, true));
    assert_eq!(
        model.edit_target(&locals().child("point").child("x")),
        Some(Target::Variable {
            parent: 9,
            name: "x".into()
        })
    );
    assert_eq!(
        model.edit_target(&locals().child("n")),
        Some(Target::Variable {
            parent: 7,
            name: "n".into()
        })
    );
    assert_eq!(model.edit_target(&locals()), None, "a scope has no value");
    assert_eq!(
        model.edit_target(&Path::Watch(0, Vec::new())),
        Some(Target::Expression("n".into())),
        "a watch is assigned to by its expression"
    );
}

#[test]
fn without_set_variable_the_expression_the_adapter_named_is_assigned_to() {
    let model = stopped(caps(false, true));
    assert_eq!(
        model.edit_target(&locals().child("point").child("x")),
        Some(Target::Expression("point.x".into()))
    );
    let model = stopped(caps(false, false));
    assert_eq!(model.edit_target(&locals().child("n")), None);
}

#[test]
fn nothing_changes_while_the_program_runs() {
    let mut model = stopped(caps(true, true));
    model.continued(1);
    assert_eq!(model.edit_target(&locals().child("n")), None);
    assert!(model.set_value(&locals().child("n"), "4").is_empty());
}

#[test]
fn a_changed_value_reloads_what_is_open_and_drops_answers_about_the_old_values() {
    let mut model = stopped(caps(true, true));
    let asked = model.set_value(&locals().child("point").child("x"), "41");
    let [
        Effect::SetValue {
            session: 1,
            frame: 1000,
            generation,
            ..
        },
    ] = asked.as_slice()
    else {
        panic!("{asked:?}");
    };
    let generation = *generation;
    let effects = model.value_set(generation);
    let point = locals().child("point");
    let reloaded: Vec<(Path, i64)> = effects
        .iter()
        .filter_map(|e| match e {
            Effect::Children { path, reference, .. } => Some((path.clone(), *reference)),
            _ => None,
        })
        .collect();
    assert_eq!(reloaded, [(point.clone(), 9), (locals(), 7)]);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Watch { expression, .. } if expression == "n"))
    );
    assert!(
        !model
            .variables
            .set_children(generation, &point, vec![Node::new("x", "stale", 0)]),
        "an answer asked before the change is dropped"
    );
    let now = model.variables.generation;
    model.variables.set_children(
        now,
        &locals(),
        vec![Node::new("n", "3", 0), Node::new("point", "Point", 9)],
    );
    assert_eq!(
        model.variables.node(&point.child("x")).map(|n| n.value.as_str()),
        Some("1"),
        "the open row keeps its children while they are fetched again"
    );
    model.variables.set_children(now, &point, vec![Node::new("x", "41", 0)]);
    assert_eq!(
        model.variables.node(&point.child("x")).map(|n| n.value.as_str()),
        Some("41")
    );
    assert!(
        model.value_set(generation).is_empty(),
        "a change of an older generation"
    );
}

fn completion(label: &str, start: Option<u32>, length: Option<u32>) -> Completion {
    Completion {
        label: label.into(),
        text: None,
        start,
        length,
        kind: None,
    }
}

#[test]
fn a_completion_replaces_the_word_before_the_caret_or_the_range_it_names() {
    assert_eq!(
        complete("1 + po", 6, &completion("point", None, None)),
        ("1 + point".into(), 9)
    );
    assert_eq!(
        complete("point.i + 2", 7, &completion("inner", None, None)),
        ("point.inner + 2".into(), 11)
    );
    assert_eq!(
        complete("xs.le", 5, &completion("length", Some(4), Some(2))),
        ("xs.length".into(), 9)
    );
    assert_eq!(
        complete("ä + b", 5, &completion("bar", None, None)),
        ("ä + bar".into(), 7),
        "positions count UTF-16 code units"
    );
    let mut with_text = completion("print(…)", None, None);
    with_text.text = Some("print(".into());
    assert_eq!(complete("pr", 2, &with_text), ("print(".into(), 6));
}

#[test]
fn a_console_completes_only_where_its_adapter_can() {
    let model = stopped(caps(true, true));
    assert!(model.completes(1));
    assert!(!model.completes(2));
    let mut without = stopped(Caps::default());
    assert!(!without.completes(1));
    without.ended(1, Some(0), None);
    assert!(!without.completes(1));
}
