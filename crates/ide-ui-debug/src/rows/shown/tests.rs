use std::path::PathBuf;

use ide_dap::persisted::{Debugging, ExceptionFilter};

use super::*;
use crate::model::breakpoints::Edit;
use crate::model::session::{Frame, Thread};
use crate::model::variables::{Node, Watch};
use crate::model::{Effect, Model};

fn session(phase: Phase, origin: Origin, waiting: bool) -> Session {
    Session {
        phase,
        origin,
        waiting,
        ..Session::new(1, "app", Origin::Launched)
    }
}

#[test]
fn a_session_says_how_it_stands_and_why_it_stopped() {
    let cases = [
        (
            Phase::Starting,
            Origin::Launched,
            true,
            "Wartet auf Freigabe durch macOS …",
        ),
        (Phase::Starting, Origin::Launched, false, "Startet …"),
        (Phase::Running, Origin::Launched, false, "Läuft"),
        (Phase::Running, Origin::Attached, false, "Angehängt"),
        (
            Phase::Paused {
                thread: 1,
                reason: "function breakpoint".into(),
            },
            Origin::Launched,
            false,
            "Angehalten: Haltepunkt",
        ),
        (
            Phase::Paused {
                thread: 1,
                reason: "goto".into(),
            },
            Origin::Launched,
            false,
            "Angehalten: Sprung",
        ),
        (
            Phase::Paused {
                thread: 1,
                reason: "signal".into(),
            },
            Origin::Launched,
            false,
            "Angehalten: signal",
        ),
        (
            Phase::Ended {
                code: Some(3),
                problem: None,
            },
            Origin::Launched,
            false,
            "Beendet mit Code 3",
        ),
        (
            Phase::Ended {
                code: None,
                problem: Some("lldb-dap fehlt.".into()),
            },
            Origin::Launched,
            false,
            "Beendet: lldb-dap fehlt.",
        ),
        (
            Phase::Ended {
                code: None,
                problem: None,
            },
            Origin::Attached,
            false,
            "Beendet",
        ),
    ];
    for (phase, origin, waiting, words) in cases {
        assert_eq!(phase_words(&session(phase, origin, waiting)), words);
    }
    let reasons: Vec<String> = ["step", "exception", "pause", "entry", "data breakpoint"]
        .into_iter()
        .map(reason_words)
        .collect();
    assert_eq!(reasons, ["Schritt", "Ausnahme", "Pause", "Programmstart", "Haltepunkt"]);
}

#[test]
fn a_place_counts_its_line_from_one_and_a_breakpoint_says_how_it_looks() {
    assert_eq!(place(std::path::Path::new("/p/src/main.rs"), 11), "main.rs:12");
    assert_eq!(place(std::path::Path::new("/"), 0), "/:1");
    let looks = [
        Look::Enabled,
        Look::Disabled,
        Look::Log,
        Look::Conditional,
        Look::Unverified,
    ]
    .map(look_words);
    assert_eq!(
        looks,
        [
            "Haltepunkt",
            "Haltepunkt, ausgeschaltet",
            "Logpunkt",
            "Haltepunkt mit Bedingung",
            "Haltepunkt, nicht gesetzt"
        ]
    );
}

fn main_rs() -> PathBuf {
    PathBuf::from("/p/src/main.rs")
}

fn frame(id: i64, name: &str, path: Option<&str>, line: usize) -> Frame {
    Frame {
        id,
        name: name.into(),
        path: path.map(PathBuf::from),
        line,
        column: 0,
    }
}

/// A model whose session 1 stopped in thread 7, which has two frames, while thread 8's stack is unknown.
fn paused() -> Model {
    let mut model = Model::new(Debugging::default());
    let mut app = Session::new(1, "app", Origin::Launched);
    app.phase = Phase::Paused {
        thread: 7,
        reason: "breakpoint".into(),
    };
    app.threads = vec![
        Thread {
            id: 7,
            name: "main".into(),
            frames: Some(vec![
                frame(10, "main", Some("/p/src/main.rs"), 11),
                frame(11, "start", None, 0),
            ]),
        },
        Thread {
            id: 8,
            name: "worker".into(),
            frames: None,
        },
    ];
    model.sessions.push(app);
    model
}

/// The paused model with its first frame selected and `locals` in the scope "Locals".
fn with_locals(locals: Vec<Node>) -> Model {
    let mut model = paused();
    let generation = model
        .select(1, 7, 0)
        .into_iter()
        .find_map(|effect| match effect {
            Effect::Scopes { generation, .. } => Some(generation),
            _ => None,
        })
        .expect("a paused frame asks for its scopes");
    model.scopes(generation, vec![Node::new("Locals", "", 3)]);
    let scope = Path::Scope(vec!["Locals".into()]);
    assert!(model.variables.set_children(generation, &scope, locals));
    model
}

fn switch(title: &str, on: bool, index: usize, unset: Option<&str>) -> Shown {
    Shown::Switch {
        title: title.into(),
        on,
        index,
        action: Switched::Breakpoint,
        unset: unset.map(String::from),
    }
}

#[test]
fn the_sections_have_titles_and_say_when_they_are_empty() {
    let model = Model::new(Debugging::default());
    let row = |key: Key| panel_row(&model, &key);
    assert_eq!(row(Key::Section(Section::Sessions)), Some(Shown::Section("Sitzungen")));
    assert_eq!(
        row(Key::Section(Section::Breakpoints)),
        Some(Shown::Section("Haltepunkte"))
    );
    assert_eq!(
        row(Key::Empty(Section::Sessions)),
        Some(Shown::Note("Keine Debug-Sitzung"))
    );
    assert_eq!(
        row(Key::Empty(Section::Breakpoints)),
        Some(Shown::Note(
            "Klicke neben eine Zeilennummer, um einen Haltepunkt zu setzen."
        ))
    );
}

#[test]
fn a_session_is_orange_while_paused_accented_while_running_and_grey_once_over() {
    let mut model = paused();
    let row = |model: &Model| panel_row(model, &Key::Session(1));
    let shown = |tint, words: &str| Some(Shown::TwoLines(("ladybug", tint), "app".into(), words.into()));
    assert_eq!(row(&model), shown(Tint::Orange, "Angehalten: Haltepunkt"));
    model.continued(1);
    assert_eq!(row(&model), shown(Tint::Accent, "Läuft"));
    model.ended(1, Some(0), None);
    assert_eq!(row(&model), shown(Tint::Tertiary, "Beendet mit Code 0"));
    assert_eq!(panel_row(&model, &Key::Session(2)), None);
}

#[test]
fn only_the_thread_that_stopped_says_so() {
    let model = paused();
    let symbol = Some(("square.stack.3d.down.right", Tint::Secondary));
    assert_eq!(
        panel_row(&model, &Key::Thread(1, 7)),
        Some(Shown::Line(symbol, "main".into(), "Angehalten".into()))
    );
    assert_eq!(
        panel_row(&model, &Key::Thread(1, 8)),
        Some(Shown::Line(symbol, "worker".into(), String::new()))
    );
    assert_eq!(panel_row(&model, &Key::Thread(1, 9)), None);
    assert_eq!(panel_row(&model, &Key::Thread(2, 7)), None);
}

#[test]
fn the_innermost_frame_of_the_stopped_thread_carries_the_arrow_and_others_a_function_symbol() {
    let model = paused();
    assert_eq!(
        panel_row(&model, &Key::Frame(1, 7, 0)),
        Some(Shown::Line(
            Some(("arrowtriangle.right.fill", Tint::Green)),
            "main".into(),
            "main.rs:12".into()
        ))
    );
    assert_eq!(
        panel_row(&model, &Key::Frame(1, 7, 1)),
        Some(Shown::Line(
            Some(("function", Tint::Secondary)),
            "start".into(),
            String::new()
        ))
    );
}

#[test]
fn a_frame_of_an_unknown_stack_or_beyond_it_has_no_row() {
    let model = paused();
    assert_eq!(panel_row(&model, &Key::Frame(1, 8, 0)), None);
    assert_eq!(panel_row(&model, &Key::Frame(1, 7, 2)), None);
    assert_eq!(panel_row(&model, &Key::Frame(1, 9, 0)), None);
}

#[test]
fn the_innermost_frame_of_a_thread_that_did_not_stop_has_no_arrow() {
    let mut model = paused();
    model.sessions[0].threads[1].frames = Some(vec![frame(20, "spin", Some("/p/src/worker.rs"), 0)]);
    assert_eq!(
        panel_row(&model, &Key::Frame(1, 8, 0)),
        Some(Shown::Line(
            Some(("function", Tint::Secondary)),
            "spin".into(),
            "worker.rs:1".into()
        ))
    );
}

#[test]
fn an_exception_filter_is_a_switch_at_its_place_among_the_filters() {
    let mut model = Model::new(Debugging::default());
    model.filters = vec![
        ExceptionFilter {
            id: "panic".into(),
            label: "Rust panics".into(),
            enabled: true,
        },
        ExceptionFilter {
            id: "throw".into(),
            label: "C++ throw".into(),
            enabled: false,
        },
    ];
    assert_eq!(
        panel_row(&model, &Key::Filter("throw".into())),
        Some(Shown::Switch {
            title: "C++ throw".into(),
            on: false,
            index: 1,
            action: Switched::Filter,
            unset: None,
        })
    );
    assert_eq!(panel_row(&model, &Key::Filter("catch".into())), None);
}

#[test]
fn a_breakpoint_is_a_switch_titled_with_its_place_and_counted_among_all_breakpoints() {
    let mut model = Model::new(Debugging::default());
    model.breakpoints.toggle(&main_rs(), 4);
    model.breakpoints.toggle(std::path::Path::new("/p/src/a.rs"), 9);
    assert_eq!(
        panel_row(&model, &Key::Breakpoint(main_rs(), 4)),
        Some(switch("main.rs:5", true, 1, None))
    );
    assert_eq!(panel_row(&model, &Key::Breakpoint(main_rs(), 5)), None);
    model.breakpoints.change(&main_rs(), 4, Edit::Enable(false));
    assert_eq!(
        breakpoint_row(&model, &main_rs(), 4),
        Some(switch("main.rs:5", false, 1, None))
    );
}

#[test]
fn a_breakpoint_names_its_log_message_before_its_condition_before_its_hit_count() {
    let mut model = Model::new(Debugging::default());
    model.breakpoints.toggle(&main_rs(), 0);
    let title = |model: &Model| match breakpoint_row(model, &main_rs(), 0) {
        Some(Shown::Switch { title, .. }) => title,
        other => panic!("{other:?}"),
    };
    model
        .breakpoints
        .change(&main_rs(), 0, Edit::HitCondition(Some(">= 3".into())));
    assert_eq!(title(&model), "main.rs:1 · Treffer >= 3");
    model
        .breakpoints
        .change(&main_rs(), 0, Edit::Condition(Some("x > 1".into())));
    assert_eq!(title(&model), "main.rs:1 · Wenn x > 1");
    model
        .breakpoints
        .change(&main_rs(), 0, Edit::LogMessage(Some("x = {x}".into())));
    assert_eq!(title(&model), "main.rs:1 · Log: x = {x}");
}

#[test]
fn a_breakpoint_the_adapter_could_not_set_says_so_in_its_title_and_tooltip() {
    let mut model = Model::new(Debugging::default());
    model.breakpoints.toggle(&main_rs(), 4);
    model
        .breakpoints
        .change(&main_rs(), 4, Edit::Condition(Some("ok".into())));
    model.breakpoints_set(&main_rs(), &[5], &[Default::default()]);
    assert_eq!(
        breakpoint_row(&model, &main_rs(), 4),
        Some(switch(
            "main.rs:5 · Wenn ok · nicht gesetzt",
            true,
            0,
            Some("Haltepunkt, nicht gesetzt")
        ))
    );
}

#[test]
fn a_breakpoint_while_all_are_switched_off_is_not_called_unset() {
    let mut model = Model::new(Debugging::default());
    model.breakpoints.toggle(&main_rs(), 4);
    model.breakpoints_set(&main_rs(), &[5], &[Default::default()]);
    model.breakpoints.active = false;
    assert_eq!(
        breakpoint_row(&model, &main_rs(), 4),
        Some(switch("main.rs:5", true, 0, None))
    );
}

#[test]
fn the_inspector_says_why_it_shows_no_variables() {
    let mut model = paused();
    let row = |model: &Model, row: Row| inspector_row(&model.variables, &row);
    assert_eq!(
        row(&model, Row::Empty(Part::Variables)),
        Some(Shown::Note("Variablen zeigen sich, wenn das Programm anhält."))
    );
    model.select(1, 7, 0);
    assert_eq!(
        row(&model, Row::Empty(Part::Variables)),
        Some(Shown::Note("Die Variablen werden gelesen …"))
    );
    assert_eq!(
        row(&model, Row::Empty(Part::Watches)),
        Some(Shown::Note("Keine überwachten Ausdrücke"))
    );
    assert_eq!(
        row(&model, Row::Part(Part::Variables)),
        Some(Shown::Section("Variablen"))
    );
    assert_eq!(
        row(&model, Row::Part(Part::Watches)),
        Some(Shown::Section("Überwachte Ausdrücke"))
    );
}

#[test]
fn a_watch_shows_a_dash_before_it_is_evaluated_then_its_value_or_the_error() {
    let mut model = Model::new(Debugging::default());
    model.variables.watches = vec![
        Watch {
            expression: "x".into(),
            value: None,
        },
        Watch {
            expression: "y".into(),
            value: Some(Ok(Node::new("y", "42", 0))),
        },
        Watch {
            expression: "z".into(),
            value: Some(Err("no such name".into())),
        },
    ];
    let row = |index| inspector_row(&model.variables, &Row::Node(Path::Watch(index, Vec::new())));
    let eye = Some(("eye", Tint::Secondary));
    assert_eq!(row(0), Some(Shown::Line(eye, "x".into(), "–".into())));
    assert_eq!(row(1), Some(Shown::Line(eye, "y".into(), "42".into())));
    assert_eq!(row(2), Some(Shown::Line(eye, "z".into(), "no such name".into())));
    assert_eq!(row(3), None);
    let inner = Path::Watch(1, vec!["inner".into()]);
    assert_eq!(inspector_row(&model.variables, &Row::Node(inner)), None);
}

#[test]
fn a_variable_shows_its_type_after_its_value_but_not_after_nothing() {
    let mut typed = Node::new("n", "3", 0);
    typed.kind = Some("i32".into());
    let mut blank = Node::new("unit", "", 0);
    blank.kind = Some("()".into());
    let model = with_locals(vec![typed, blank, Node::new("s", "hi", 0)]);
    let row = |names: &[&str]| {
        let path = Path::Scope(names.iter().map(|n| (*n).to_string()).collect());
        inspector_row(&model.variables, &Row::Node(path))
    };
    assert_eq!(
        row(&["Locals", "n"]),
        Some(Shown::Line(None, "n".into(), "3 (i32)".into()))
    );
    assert_eq!(
        row(&["Locals", "unit"]),
        Some(Shown::Line(None, "unit".into(), String::new()))
    );
    assert_eq!(row(&["Locals", "s"]), Some(Shown::Line(None, "s".into(), "hi".into())));
    assert_eq!(row(&["Locals", "gone"]), None);
    assert_eq!(
        row(&["Locals"]),
        Some(Shown::Line(None, "Locals".into(), String::new()))
    );
}

#[test]
fn a_place_without_a_file_name_shows_the_whole_path() {
    assert_eq!(place(std::path::Path::new("/p/.."), 0), "/p/..:1");
    assert_eq!(place(std::path::Path::new("lib.rs"), 99), "lib.rs:100");
}
