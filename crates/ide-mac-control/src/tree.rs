//! What an agent reads of an app's window: its elements, one to a line.

use serde::{Deserialize, Serialize};

/// The most characters of a window's elements an agent gets at once.
const SHOWN: usize = 24_000;
/// The most characters of one text.
const WIDE: usize = 400;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    /// How many of the elements around it are told as well.
    pub depth: u16,
    /// Its role in Apple's words without their prefix, such as `Button`.
    pub role: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    /// What holds of it, such as `disabled` or `focused`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
    /// What it does beside being pressed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
}

impl Node {
    fn line(&self) -> String {
        let mut line = format!("{}{} {}", "  ".repeat(usize::from(self.depth)), self.id, self.role);
        if !self.label.is_empty() {
            line += &format!(" \"{}\"", one_line(&self.label));
        }
        if !self.value.is_empty() {
            line += &format!(" = \"{}\"", one_line(&self.value));
        }
        if !self.states.is_empty() {
            line += &format!(" ({})", self.states.join(", "));
        }
        if !self.actions.is_empty() {
            line += &format!(" [{}]", self.actions.join(", "));
        }
        line
    }
}

fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(WIDE) {
        Some((end, _)) => format!("{}…", line.get(..end).unwrap_or_default()),
        None => line,
    }
}

/// `nodes` as an agent reads them, only the lines with `find` where it is given, and how many were left out for room.
pub fn text(nodes: &[Node], find: &str) -> (String, usize) {
    let find = find.to_lowercase();
    let mut text = String::new();
    let mut left = 0;
    for line in nodes.iter().map(Node::line) {
        if !find.is_empty() && !line.to_lowercase().contains(&find) {
            continue;
        }
        if left > 0 || text.len() + line.len() > SHOWN {
            left += 1;
            continue;
        }
        text += &line;
        text.push('\n');
    }
    (text, left)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, label: &str) -> Node {
        Node {
            id: id.into(),
            depth: 1,
            role: "Button".into(),
            label: label.into(),
            ..Node::default()
        }
    }

    #[test]
    fn an_element_is_one_line_whatever_it_says() {
        let mut one = node("e1", "Two\nlines");
        one.value = "x".repeat(WIDE + 5);
        one.states = vec!["disabled".into()];
        one.actions = vec!["ShowMenu".into()];
        let (text, left) = text(&[one], "");
        assert_eq!((text.lines().count(), left), (1, 0));
        assert!(text.starts_with("  e1 Button \"Two lines\" = \"xxx"));
        assert!(text.ends_with("…\" (disabled) [ShowMenu]\n"));
    }

    #[test]
    fn a_large_window_says_what_it_leaves_out_and_a_search_finds_it() {
        let nodes: Vec<Node> = (0..4000).map(|at| node(&format!("e{at}"), "Name")).collect();
        let (shown, left) = text(&nodes, "");
        assert!(shown.len() <= SHOWN && left > 0);
        assert_eq!(shown.lines().count() + left, 4000);
        assert_eq!(text(&nodes, "E3999 ").0, "  e3999 Button \"Name\"\n");
    }
}
