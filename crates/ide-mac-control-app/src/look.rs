//! What an agent sees of an app's front window: its elements in the order they are read.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ide_mac_control::tree::Node;
use objc2_core_foundation::CGRect;

use crate::ax::{Element, Facts, SECURE};

/// The most elements read at once, how deep they lie and how long reading may take.
const MOST: usize = 4000;
const DEEPEST: usize = 80;
const TIME: Duration = Duration::from_secs(8);
/// The most characters of one element's value.
const LONGEST: usize = 2000;

/// One an agent was told of.
#[derive(Debug, Clone)]
pub(crate) struct Known {
    pub(crate) element: Element,
    /// As the user knows it, to see whether it is still the same.
    pub(crate) described: String,
}

/// What an agent saw last of an app.
#[derive(Debug, Clone)]
pub(crate) struct Look {
    /// Tells it from every other, those of an earlier run of the program included.
    pub(crate) number: u64,
    pub(crate) window: Element,
    pub(crate) frame: CGRect,
    /// How many pixels of the picture are a point of the screen; none without a picture.
    pub(crate) scale: Option<f64>,
    pub(crate) known: HashMap<String, Known>,
}

/// Roles that only hold others; one without a label says nothing.
const HOLDS: &[&str] = &[
    "Group",
    "SplitGroup",
    "LayoutArea",
    "LayoutItem",
    "Unknown",
    "Cell",
    "Row",
    "Column",
    "Section",
    "GenericElement",
];
/// Roles that tell an agent nothing at all.
const NOTHING: &[&str] = &["ScrollBar", "Splitter", "GrowArea", "ValueIndicator", "Matte", "Ruler"];
/// Actions every element has or that only move the view.
const USUAL: &[&str] = &[
    "AXPress",
    "AXScrollToVisible",
    "AXShowDefaultUI",
    "AXShowAlternateUI",
    "AXRaise",
];

/// The element as the user knows it, such as `Taste „Sichern“`.
pub(crate) fn described(facts: &Facts) -> String {
    let label = facts.label.split_whitespace().collect::<Vec<_>>().join(" ");
    let called = if facts.called.is_empty() {
        plain(&facts.role).to_owned()
    } else {
        facts.called.clone()
    };
    if label.is_empty() {
        called
    } else {
        format!("{called} „{}“", short(&label, 120))
    }
}

fn plain(role: &str) -> &str {
    role.strip_prefix("AX").unwrap_or(role)
}

fn short(text: &str, most: usize) -> &str {
    text.char_indices()
        .nth(most)
        .and_then(|(end, _)| text.get(..end))
        .unwrap_or(text)
}

pub(crate) struct Reading {
    pub(crate) nodes: Vec<Node>,
    pub(crate) known: HashMap<String, Known>,
    pub(crate) cut: bool,
    /// Where the ids go on, as none is ever used twice.
    next: u64,
    end: Instant,
}

impl Reading {
    pub(crate) fn from(next: u64) -> Reading {
        Reading {
            nodes: Vec::new(),
            known: HashMap::new(),
            cut: false,
            next,
            end: Instant::now() + TIME,
        }
    }

    pub(crate) fn next(&self) -> u64 {
        self.next
    }

    /// Reads `window` of `app` and the menus of the app, those that are open with what is in them.
    pub(crate) fn read(&mut self, app: &Element, window: &Element) {
        self.walk(window, 0, 0);
        let Some(bar) = app.element("AXMenuBar") else {
            return;
        };
        for item in bar.list("AXChildren") {
            let Some(facts) = item.facts() else { continue };
            let children = facts.children.clone();
            let is_open = facts.selected;
            self.tell(&item, &facts, 0);
            if is_open {
                for child in &children {
                    self.walk(child, 1, 1);
                }
            }
        }
    }

    fn walk(&mut self, element: &Element, depth: u16, deep: usize) {
        if self.nodes.len() >= MOST || deep > DEEPEST || Instant::now() >= self.end {
            self.cut = true;
            return;
        }
        let Some(facts) = element.facts() else { return };
        let role = plain(&facts.role);
        if NOTHING.contains(&role) {
            return;
        }
        let is_silent = HOLDS.contains(&role) && facts.label.trim().is_empty() && !facts.selected;
        let depth = if is_silent {
            depth
        } else {
            self.tell(element, &facts, depth);
            depth.saturating_add(1)
        };
        // A long table names the rows on screen by themselves.
        let children = match role {
            "Table" | "Outline" => Some(element.list("AXVisibleRows")).filter(|rows| !rows.is_empty()),
            "List" => Some(element.list("AXVisibleChildren")).filter(|items| !items.is_empty()),
            // Its items show only while it is open.
            "MenuItem" | "PopUpButton" | "MenuButton" if facts.children.is_empty() => Some(Vec::new()),
            _ => None,
        };
        for child in children.unwrap_or(facts.children) {
            self.walk(&child, depth, deep + 1);
        }
    }

    fn tell(&mut self, element: &Element, facts: &Facts, depth: u16) {
        self.next += 1;
        let id = format!("e{}", self.next);
        let is_secret = facts.subrole == SECURE;
        let role = plain(&facts.role);
        let mut states = Vec::new();
        let mut value = short(&facts.value, LONGEST).to_owned();
        if matches!(role, "CheckBox" | "RadioButton" | "DisclosureTriangle") {
            let state = match value.as_str() {
                "0" => "off",
                "1" => "on",
                "2" => "mixed",
                _ => "",
            };
            if !state.is_empty() {
                states.push(state);
                value.clear();
            }
        }
        for (holds, state) in [
            (!facts.enabled, "disabled"),
            (facts.focused, "focused"),
            (facts.selected, "selected"),
            (facts.expanded == Some(true), "expanded"),
            (facts.expanded == Some(false), "collapsed"),
        ] {
            if holds {
                states.push(state);
            }
        }
        let actions = if role == "StaticText" {
            Vec::new()
        } else {
            element.actions()
        };
        let actions = actions
            .into_iter()
            .filter(|action| action.starts_with("AX") && !USUAL.contains(&action.as_str()));
        self.nodes.push(Node {
            id: id.clone(),
            depth,
            role: if is_secret { plain(SECURE) } else { role }.to_owned(),
            label: if facts.label == value {
                String::new()
            } else {
                facts.label.clone()
            },
            value,
            states: states.into_iter().map(str::to_owned).collect(),
            actions: actions.map(|action| plain(&action).to_owned()).collect(),
        });
        let known = Known {
            element: element.clone(),
            described: described(facts),
        };
        self.known.insert(id, known);
    }
}
