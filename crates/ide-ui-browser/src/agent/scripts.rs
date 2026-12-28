//! The scripts of an agent's calls, each with its arguments.

use super::json;
use super::page::{Script, TEXT_LIMIT, element_id};

const READ: &str = include_str!("read.js");
const ACT: &str = concat!(
    include_str!("gestures.js"),
    include_str!("keys.js"),
    include_str!("act.js"),
    include_str!("form.js"),
    include_str!("dispatch.js"),
);
const EVALUATE: &str = include_str!("evaluate.js");

/// Where to scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

/// How an element is clicked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Click {
    /// `left`, `middle` or `right`; left by default.
    pub button: String,
    pub double: bool,
    /// The modifier keys held, such as `Shift`.
    pub modifiers: Vec<String>,
}

/// What the mouse does at a point of the visible part of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mouse {
    /// `move`, `click`, `double`, `down`, `up` or `wheel`.
    pub action: String,
    pub x: u64,
    pub y: u64,
    /// How far the wheel turns, in pixels to the right and down.
    pub wheel: (i64, i64),
}

/// The arguments of the scripts that act on a page.
#[derive(Default)]
struct Act<'a> {
    element: &'a str,
    other: &'a str,
    text: &'a str,
    submit: bool,
    options: String,
    at: (u64, u64),
    wheel: (i64, i64),
}

fn act(action: &str, with: Act<'_>) -> Script {
    let submit = if with.submit { "yes" } else { "no" };
    let arguments = vec![
        ("action", action.to_string()),
        ("element", element_id(with.element)),
        ("other", element_id(with.other)),
        ("text", with.text.to_string()),
        ("submit", submit.to_string()),
        ("options", with.options),
        ("x", with.at.0.to_string()),
        ("y", with.at.1.to_string()),
        ("across", with.wheel.0.to_string()),
        ("along", with.wheel.1.to_string()),
    ];
    Script::new(ACT, arguments)
}

/// Reads the page or the part in `element`; with `find` only the lines that hold it.
pub(super) fn read(element: &str, find: &str) -> Script {
    let arguments = vec![
        ("room", TEXT_LIMIT.to_string()),
        ("start", element_id(element)),
        ("find", find.to_string()),
    ];
    Script::new(READ, arguments)
}

pub(super) fn click(element: &str, how: &Click) -> Script {
    let button = if how.button.is_empty() { "left" } else { &how.button };
    let count = if how.double { "double" } else { "single" };
    let options = [button, count]
        .into_iter()
        .chain(how.modifiers.iter().map(String::as_str));
    act(
        "click",
        Act {
            element,
            options: options.collect::<Vec<_>>().join(","),
            ..Act::default()
        },
    )
}

pub(super) fn type_text(element: &str, text: &str, submit: bool) -> Script {
    act(
        "type",
        Act {
            element,
            text,
            submit,
            ..Act::default()
        },
    )
}

pub(super) fn hover(element: &str) -> Script {
    act(
        "hover",
        Act {
            element,
            ..Act::default()
        },
    )
}

pub(super) fn drag(element: &str, onto: &str) -> Script {
    act(
        "drag",
        Act {
            element,
            other: onto,
            ..Act::default()
        },
    )
}

/// Presses `chord`, such as `Meta+A`, in `element` or, without one, where the focus is.
pub(super) fn key(chord: &str, element: &str) -> Script {
    act(
        "key",
        Act {
            element,
            text: chord,
            ..Act::default()
        },
    )
}

/// Fills in each field with its text, or none where one is missing.
pub(super) fn form(fields: &[(String, String)]) -> Script {
    let entries = fields
        .iter()
        .map(|(element, text)| json::list([json::quoted(&element_id(element)), json::quoted(text)]));
    act(
        "form",
        Act {
            text: &json::list(entries),
            ..Act::default()
        },
    )
}

pub(super) fn mouse(mouse: &Mouse) -> Script {
    act(
        "mouse",
        Act {
            options: mouse.action.clone(),
            at: (mouse.x, mouse.y),
            wheel: mouse.wheel,
            ..Act::default()
        },
    )
}

/// Has `element` ask for files.
pub(super) fn chooser(element: &str) -> Script {
    act(
        "chooser",
        Act {
            element,
            options: "left,single".to_string(),
            ..Act::default()
        },
    )
}

pub(super) fn scroll(direction: Direction) -> Script {
    let direction = match direction {
        Direction::Up => "up",
        Direction::Down => "down",
    };
    Script::new(include_str!("scroll.js"), vec![("direction", direction.to_string())])
}

/// Whether the page shows `text` and no longer `gone`.
pub(super) fn wait(text: &str, gone: &str) -> Script {
    let arguments = vec![("text", text.to_string()), ("gone", gone.to_string())];
    Script::new(include_str!("wait.js"), arguments)
}

/// Runs an agent's `script`, first taken for an expression and, where it is none, for the lines of a function. With an
/// `element`, which only the agent's world knows, it runs there and does not see the page's own variables.
pub(super) fn evaluate(script: &str, element: &str) -> [Script; 2] {
    let forms = [
        format!("(\n{}\n)", script.trim().trim_end_matches(';')),
        format!("await (async (element) => {{\n{script}\n}})(element)"),
    ];
    forms.map(|form| Script {
        source: EVALUATE.replacen("/*SCRIPT*/", &form, 1).into(),
        arguments: vec![("agentElement", element_id(element))],
        in_page: element.is_empty(),
    })
}

/// Marks `element` with `text` for the user, or takes the mark away without one.
pub(super) fn highlight(element: &str, text: &str) -> Script {
    let arguments = vec![("element", element_id(element)), ("text", text.to_string())];
    Script::new(include_str!("highlight.js"), arguments)
}

/// Where `element` shows, or without one how large the whole page is: left, top, width and height.
pub(super) fn measure(element: &str) -> Script {
    Script::new(include_str!("measure.js"), vec![("element", element_id(element))])
}

/// Lists, sets, deletes or clears the entries of the storage `kind`, `local` or `session`.
pub(super) fn storage(kind: &str, action: &str, name: &str, value: &str) -> Script {
    let arguments = vec![
        ("kind", kind.to_string()),
        ("action", action.to_string()),
        ("name", name.to_string()),
        ("value", value.to_string()),
    ];
    Script::new(include_str!("storage.js"), arguments)
}

/// Lists what the page loaded beside the requests of its scripts.
pub(super) fn resources() -> Script {
    Script::new(include_str!("resources.js"), Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argument<'a>(script: &'a Script, name: &str) -> &'a str {
        let found = script.arguments.iter().find(|(key, _)| *key == name);
        found.map_or("", |(_, value)| value)
    }

    #[test]
    fn an_element_is_known_with_and_without_its_brackets() {
        let click = |element| click(element, &Click::default());
        assert_eq!(click(" [e12] "), click("e12"));
        assert_eq!(argument(&click("[e12]"), "element"), "e12");
    }

    #[test]
    fn typed_text_goes_to_the_script_as_it_is() {
        let script = type_text("e1", "a\"b\\\n</script>", true);
        assert_eq!(argument(&script, "text"), "a\"b\\\n</script>");
        assert_eq!(argument(&script, "submit"), "yes");
    }

    #[test]
    fn a_click_names_its_button_count_and_modifiers() {
        assert_eq!(argument(&click("e1", &Click::default()), "options"), "left,single");
        let how = Click {
            button: "right".into(),
            double: true,
            modifiers: vec!["Shift".into(), "Meta".into()],
        };
        assert_eq!(argument(&click("e1", &how), "options"), "right,double,Shift,Meta");
    }

    #[test]
    fn a_form_is_a_list_of_its_fields() {
        let script = form(&[("[e1]".into(), "a \"b\"".into()), ("e2".into(), "true".into())]);
        assert_eq!(argument(&script, "text"), r#"[["e1","a \"b\""],["e2","true"]]"#);
    }

    #[test]
    fn a_script_of_an_agent_runs_in_the_page_unless_it_names_an_element() {
        let [expression, lines] = evaluate("document.title", "");
        assert!(expression.in_page && lines.in_page);
        assert!(expression.source.contains("(\ndocument.title\n)"));
        assert!(lines.source.contains("async (element) => {\ndocument.title\n}"));
        let [of_element, _] = evaluate("(e) => e.id", "e3");
        assert!(!of_element.in_page);
        assert_eq!(argument(&of_element, "agentElement"), "e3");
    }
}
