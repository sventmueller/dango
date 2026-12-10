//! What the activity view lists: lines by section with the actions of their buttons, and the lines of processes.

use std::rc::Rc;
use std::time::{Duration, SystemTime};

use ide_process::{Kind, ProcessInfo, Supervisor};
use splat_i18n::{t, tf};

/// The colour of a line's symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    /// Something at work.
    Accent,
    /// Something that waits for the user.
    Orange,
    /// An ordinary entry.
    Secondary,
    /// Something idle or ended.
    Tertiary,
}

/// What a button of the list does. Two actions are the same when their ids are, so an update keeps the row's views;
/// the closure must therefore hold ids only.
#[derive(Clone)]
pub struct Action {
    id: String,
    run: Rc<dyn Fn()>,
}

impl Action {
    /// The action `id`, unique among the list's actions, which runs `run`.
    pub fn new(id: impl Into<String>, run: impl Fn() + 'static) -> Action {
        Action {
            id: id.into(),
            run: Rc::new(run),
        }
    }

    pub(crate) fn run(&self) {
        (self.run)();
    }
}

impl PartialEq for Action {
    fn eq(&self, other: &Action) -> bool {
        self.id == other.id
    }
}

/// One line of the list.
pub struct Line {
    symbol: &'static str,
    tint: Tint,
    title: String,
    detail: String,
    indent: bool,
    buttons: Vec<(&'static str, Action)>,
}

impl Line {
    /// The line of `title` with `detail` below it, without buttons.
    pub fn new(symbol: &'static str, tint: Tint, title: impl Into<String>, detail: impl Into<String>) -> Line {
        Line {
            symbol,
            tint,
            title: title.into(),
            detail: detail.into(),
            indent: false,
            buttons: Vec::new(),
        }
    }

    /// The line, below the one it belongs to if `indent`.
    #[must_use]
    pub fn indented(mut self, indent: bool) -> Line {
        self.indent = indent;
        self
    }

    /// The line with a further button.
    #[must_use]
    pub fn button(mut self, title: &'static str, action: Action) -> Line {
        self.buttons.push((title, action));
        self
    }

    /// The name of the line's SF Symbol.
    pub fn symbol(&self) -> &'static str {
        self.symbol
    }

    /// The colour of the line's symbol.
    pub fn tint(&self) -> Tint {
        self.tint
    }

    /// What the line is about.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// How it stands.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// The titles of the line's buttons.
    pub fn button_titles(&self) -> Vec<&'static str> {
        self.buttons.iter().map(|(title, _)| *title).collect()
    }

    pub(crate) fn is_indented(&self) -> bool {
        self.indent
    }

    pub(crate) fn buttons(&self) -> &[(&'static str, Action)] {
        &self.buttons
    }
}

/// The lines below one heading; without lines it does not show.
pub struct Section {
    title: &'static str,
    lines: Vec<Line>,
}

impl Section {
    /// The section `title` of `lines`.
    pub fn new(title: &'static str, lines: Vec<Line>) -> Section {
        Section { title, lines }
    }

    pub(crate) fn title(&self) -> &'static str {
        self.title
    }

    pub(crate) fn lines(&self) -> &[Line] {
        &self.lines
    }
}

/// What decides the list's rows: its sections and, per line, its symbol, indent and buttons. While it stays, the
/// rows keep their views and only their texts change, so the keyboard focus and VoiceOver's place stay where they are.
#[derive(PartialEq)]
pub(crate) enum Shape {
    Section(&'static str),
    Line {
        symbol: &'static str,
        indent: bool,
        buttons: Vec<(&'static str, Action)>,
    },
}

pub(crate) fn shape_of(sections: &[Section]) -> Vec<Shape> {
    let mut shape = Vec::new();
    for section in sections.iter().filter(|s| !s.lines.is_empty()) {
        shape.push(Shape::Section(section.title));
        shape.extend(section.lines.iter().map(|line| Shape::Line {
            symbol: line.symbol,
            indent: line.indent,
            buttons: line.buttons.clone(),
        }));
    }
    shape
}

/// What tells the rows of `shape` apart, in their order: the action of each one's first button, as a row keeps it
/// while it shows.
pub(crate) fn identities(shape: &[Shape]) -> Vec<Option<Action>> {
    shape
        .iter()
        .filter_map(|shape| match shape {
            Shape::Line { buttons, .. } => Some(buttons.first().map(|(_, action)| action.clone())),
            Shape::Section(_) => None,
        })
        .collect()
}

/// The place in `new` of row `row` of `old`, or of the nearest row after it that is still there, else of the nearest
/// before it.
pub(crate) fn same_or_next<T: PartialEq>(old: &[T], row: usize, new: &[T]) -> Option<usize> {
    let place = |item: &T| new.iter().position(|other| other == item);
    old.get(row..)
        .into_iter()
        .flatten()
        .find_map(place)
        .or_else(|| old.get(..row).into_iter().flatten().rev().find_map(place))
}

/// The line of one of the supervisor's processes, with `show` as the way to its tab.
pub fn process_line(process: &ProcessInfo, now: SystemTime, show: Option<Action>) -> Line {
    let seconds = now.duration_since(process.started).map_or(0, |d| d.as_secs());
    let detail = tf(
        "{} · {} · PID {}",
        &[kind_name(process.kind), &duration(seconds), &process.pid.to_string()],
    );
    let mut line = Line::new(kind_symbol(process.kind), Tint::Secondary, &process.label, detail);
    if let Some(show) = show {
        line = line.button(t("Zeigen"), show);
    }
    let id = process.id;
    line.button(
        t("Stopp"),
        Action::new(format!("stop-process:{id:?}"), move || {
            Supervisor::global().stop(id, Duration::from_secs(2));
        }),
    )
}

/// What a process is there for, as its line says it.
fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Terminal => t("Terminal"),
        Kind::LanguageServer => t("Sprachserver"),
        Kind::Agent => t("Agent"),
        Kind::DevServer => t("Dev-Server"),
        Kind::Git => t("Git"),
        Kind::DebugAdapter => t("Debug-Adapter"),
        Kind::Tool => t("Werkzeug"),
        Kind::Test => t("Test"),
        Kind::AgentCommand => t("Agent-Befehl"),
        Kind::Gate => t("Prüfstation"),
    }
}

fn kind_symbol(kind: Kind) -> &'static str {
    match kind {
        Kind::Terminal => "terminal",
        Kind::LanguageServer => "curlybraces",
        Kind::DevServer => "server.rack",
        Kind::DebugAdapter => "ladybug",
        _ => "gearshape",
    }
}

/// A running time like `12 s`, `3 min` or `2 h`.
pub fn duration(seconds: u64) -> String {
    match seconds {
        0..60 => tf("{} s", &[&seconds.to_string()]),
        60..3600 => tf("{} min", &[&(seconds / 60).to_string()]),
        _ => tf("{} h", &[&(seconds / 3600).to_string()]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(detail: &str, action: &str) -> Line {
        Line::new("terminal", Tint::Secondary, "shell", detail).button("Zeigen", Action::new(action, || {}))
    }

    #[test]
    fn the_focus_keeps_its_row_else_takes_the_next_else_the_one_before() {
        let old = ["session", "subagent", "shell", "server"];
        assert_eq!(same_or_next(&old, 2, &["session", "shell", "server"]), Some(1));
        assert_eq!(same_or_next(&old, 1, &["session", "shell", "server"]), Some(1));
        assert_eq!(same_or_next(&old, 1, &["server", "session"]), Some(0));
        assert_eq!(same_or_next(&old, 3, &["session", "subagent"]), Some(1));
        assert_eq!(same_or_next(&old, 0, &["new"]), None);
    }

    #[test]
    fn rows_stay_while_only_their_texts_change_and_go_with_another_action() {
        let before = shape_of(&[Section::new("Prozesse", vec![line("1 s", "a")])]);
        let texts = shape_of(&[Section::new("Prozesse", vec![line("2 s", "a")])]);
        let other = shape_of(&[Section::new("Prozesse", vec![line("1 s", "b")])]);
        assert!(before == texts);
        assert!(before != other);
        assert!(identities(&before) == identities(&texts) && identities(&before) != identities(&other));
    }

    #[test]
    fn a_section_without_lines_does_not_show() {
        let shape = shape_of(&[
            Section::new("Agenten", Vec::new()),
            Section::new("Prozesse", vec![line("", "a")]),
        ]);
        assert_eq!(shape.len(), 2);
        assert!(shape.first() == Some(&Shape::Section("Prozesse")));
        assert!(shape_of(&[Section::new("Agenten", Vec::new())]).is_empty());
    }

    #[test]
    fn running_times_read_in_the_largest_whole_unit() {
        assert_eq!(duration(5), "5 s");
        assert_eq!(duration(125), "2 min");
        assert_eq!(duration(7300), "2 h");
    }

    #[test]
    fn every_kind_of_process_has_a_name_of_its_own() {
        let kinds = [
            Kind::Terminal,
            Kind::LanguageServer,
            Kind::Agent,
            Kind::DevServer,
            Kind::Git,
            Kind::DebugAdapter,
            Kind::Tool,
            Kind::Test,
            Kind::AgentCommand,
            Kind::Gate,
        ];
        let names: std::collections::BTreeSet<&str> = kinds.into_iter().map(kind_name).collect();
        assert_eq!(names.len(), kinds.len());
        assert_eq!(kind_symbol(Kind::DevServer), "server.rack");
        assert_eq!(kind_symbol(Kind::Gate), "gearshape");
    }

    #[test]
    fn running_times_switch_unit_exactly_at_a_minute_and_an_hour() {
        assert_eq!(duration(0), "0 s");
        assert_eq!(duration(59), "59 s");
        assert_eq!(duration(60), "1 min");
        assert_eq!(duration(3599), "59 min");
        assert_eq!(duration(3600), "1 h");
    }

    #[test]
    fn the_focus_finds_nothing_past_the_end_of_an_empty_list() {
        let old: [&str; 0] = [];
        assert_eq!(same_or_next(&old, 0, &["a"]), None);
        assert_eq!(same_or_next(&["a", "b"], 5, &["a"]), None);
        assert_eq!(same_or_next(&["a", "b"], 0, &[]), None);
    }

    #[test]
    fn identities_skip_headings_and_are_none_for_a_line_without_buttons() {
        let plain = Line::new("gearshape", Tint::Tertiary, "idle", "");
        let shape = shape_of(&[
            Section::new("Agenten", vec![plain]),
            Section::new("Prozesse", vec![line("", "a")]),
        ]);
        let ids = identities(&shape);
        assert_eq!(ids.len(), 2);
        assert!(ids[0].is_none());
        assert!(ids[1] == Some(Action::new("a", || {})));
    }

    #[test]
    fn actions_are_equal_by_id_alone_whatever_they_run() {
        let ran = Rc::new(std::cell::Cell::new(0));
        let counter = Rc::clone(&ran);
        let one = Action::new("x", move || counter.set(counter.get() + 1));
        assert!(one == Action::new("x", || {}));
        assert!(one != Action::new("y", || {}));
        one.run();
        one.clone().run();
        assert_eq!(ran.get(), 2);
    }

    #[test]
    fn indent_belongs_to_the_shape_so_changing_it_rebuilds_the_rows() {
        let flat = shape_of(&[Section::new("Prozesse", vec![line("", "a")])]);
        let deep = shape_of(&[Section::new("Prozesse", vec![line("", "a").indented(true)])]);
        assert!(flat != deep);
        let built = line("d", "a").indented(true).button("Stopp", Action::new("s", || {}));
        assert!(built.is_indented());
        assert_eq!(built.button_titles(), vec!["Zeigen", "Stopp"]);
        assert_eq!(
            (built.title(), built.detail(), built.tint()),
            ("shell", "d", Tint::Secondary)
        );
    }
}
