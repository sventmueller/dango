//! What the server asks the program that uses the apps, and what it answers.

use std::fmt;

use ide_core::explain::Explain;
use serde::{Deserialize, Serialize};
use splat_i18n::{t, tf};

use crate::tree::Node;

/// The agent that looks or acts, as the server knows it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct By {
    /// Tells it from every other.
    pub key: String,
    /// What the user reads of it.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Request {
    /// Which rights the program has.
    State {},
    /// Has macOS ask the user for a right.
    Access { right: Right },
    /// The apps there are.
    Apps {},
    /// The app an agent calls `named`, by its name or identifier.
    App { named: String },
    /// The front window of `app`, which is started if it does not run.
    Look { by: By, app: String, picture: bool },
    /// What `act` would meet, for the question to the user.
    Before { by: By, app: String, act: Act },
    /// Carries `act` out if it still meets `target`.
    Carry {
        by: By,
        app: String,
        act: Act,
        target: Target,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "is", rename_all = "snake_case")]
pub enum Answer {
    State(Rights),
    Apps(Vec<App>),
    App(App),
    Seen(Box<Seen>),
    Target(Target),
    Done {},
}

/// How an answer travels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Ok(Answer),
    Err(Refused),
}

impl From<Result<Answer, Refused>> for Reply {
    fn from(answer: Result<Answer, Refused>) -> Reply {
        match answer {
            Ok(answer) => Reply::Ok(answer),
            Err(refused) => Reply::Err(refused),
        }
    }
}

/// A right of macOS's the program needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Right {
    /// Reading and using the controls of other apps.
    Accessibility,
    /// Pictures of their windows.
    Screen,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rights {
    pub accessibility: bool,
    pub screen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct App {
    /// Its bundle identifier.
    pub id: String,
    pub name: String,
    pub runs: bool,
}

/// What one look at an app gives.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    /// The title of its front window; none where it has none.
    pub window: Option<String>,
    pub nodes: Vec<Node>,
    /// Whether the window has more than is told here.
    pub cut: bool,
    pub picture: Option<Picture>,
    /// Why there is no picture though one was asked for.
    pub no_picture: Option<Refused>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub media_type: String,
    pub base64: String,
    pub width: u32,
    pub height: u32,
}

/// Where something is done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// An element of the last look.
    Element(String),
    /// A point of its picture.
    Point(Point),
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    #[default]
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// A change in an app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case")]
pub enum Act {
    Click {
        place: Place,
        button: Button,
        double: bool,
    },
    /// One of the actions an element offers.
    Perform {
        element: String,
        action: String,
    },
    /// Replaces the value of an element.
    Set {
        element: String,
        text: String,
    },
    /// Types where the keyboard is.
    Type {
        text: String,
    },
    /// Presses keys such as `cmd+s`, as [`crate::keys`] reads them.
    Press {
        keys: String,
    },
    Scroll {
        place: Place,
        direction: Direction,
        /// In steps of ten lines.
        steps: u32,
    },
    Drag {
        from: Point,
        to: Point,
    },
}

impl Act {
    /// The element it is about, where it names one.
    pub fn element(&self) -> Option<&str> {
        match self {
            Act::Click { place, .. } | Act::Scroll { place, .. } => match place {
                Place::Element(id) => Some(id),
                Place::Point(_) => None,
            },
            Act::Perform { element, .. } | Act::Set { element, .. } => Some(element),
            Act::Type { .. } | Act::Press { .. } | Act::Drag { .. } => None,
        }
    }
}

/// What an [`Act`] meets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// The title of the front window.
    pub window: String,
    /// The element as the user knows it; for typed text the one with the keyboard. None for a point no element is at.
    pub element: Option<String>,
    /// The same for the place something is dragged to.
    #[serde(default)]
    pub to: Option<String>,
    /// The look the element is of, as an agent may look again while the user is asked.
    #[serde(default)]
    pub look: u64,
}

/// Why the program did not do what it was asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "refused", rename_all = "snake_case")]
pub enum Refused {
    /// The program does not answer.
    Away,
    /// It answers only the one server.
    Caller,
    /// The user has not given it this right.
    Right {
        right: Right,
    },
    /// The user stopped the agent.
    Stopped,
    /// This app is left alone.
    Barred,
    /// There is no such app.
    NoApp,
    /// The app has no window.
    NoWindow,
    /// The agent has not looked at the app yet, or names an element of an earlier look.
    Unseen,
    /// The app is not as it was at the last look.
    Changed,
    /// It is about a field for a password.
    Secret,
    /// Another window lies over the place, or it is outside the app's window.
    Covered,
    /// The element does not take this.
    Unable,
    /// The keys are not named as this program reads them.
    Keys,
    Failed {
        why: String,
    },
    #[serde(other)]
    Unknown,
}

/// As an agent reads it.
impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let why = match self {
            Refused::Away => {
                "The program that uses the Mac's apps does not answer. The user finds out why in the settings."
            }
            Refused::Caller => "This server may not use the Mac's apps; the user has to restart it.",
            Refused::Right {
                right: Right::Accessibility,
            } => "macOS does not allow this yet: the user has to give the right for Accessibility in the settings.",
            Refused::Right { .. } => {
                "macOS does not allow pictures yet: the user has to give the right for Screen Recording in the settings. Go on with the elements."
            }
            Refused::Stopped => "The user stopped you. Do nothing more on the Mac until they ask you to.",
            Refused::Barred => "This app is left alone, so that no agent answers for the user or reaches passwords.",
            Refused::NoApp => "There is no such app; list them with `mac_apps`.",
            Refused::NoWindow => "The app shows no window.",
            Refused::Unseen => "Look at the app with `mac_look` first; only the ids of the last look count.",
            Refused::Changed => "The app changed since your last look, so nothing was done. Look again.",
            Refused::Secret => "This is a field for a password, which only the user fills in.",
            Refused::Covered => "The place is outside the app's window or another window lies over it. Look again.",
            Refused::Unable => "The element does not take this; try another way, such as a click.",
            Refused::Keys => {
                "These keys are not known. Name them like `cmd+shift+s`, `Return`, `Escape`, `Tab` or `Down`."
            }
            Refused::Failed { why } => return write!(f, "macOS did not do this: {why}"),
            Refused::Unknown => "This was not understood.",
        };
        f.write_str(why)
    }
}

/// As the user reads it on the settings' page.
impl Explain for Refused {
    fn explain(&self) -> String {
        match self {
            Refused::Away => tf("„{}“ antwortet nicht.", &[ide_product::CONTROL_NAME]),
            Refused::Caller => t("Dieser Server darf andere Apps nicht bedienen, weil macOS ihn nicht selbst gestartet hat. Starte ihn neu.").to_owned(),
            Refused::Failed { why } => why.clone(),
            other => other.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_answers_come_back_as_they_went() {
        let by = By {
            key: "1".into(),
            name: "A".into(),
        };
        let act = Act::Click {
            place: Place::Point(Point { x: 1.0, y: 2.5 }),
            button: Button::Left,
            double: false,
        };
        let request = Request::Before {
            by,
            app: "a.b".into(),
            act,
        };
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
        for refused in [Refused::Stopped, Refused::Failed { why: "x".into() }] {
            let text = serde_json::to_string(&Reply::from(Err(refused.clone()))).unwrap();
            assert_eq!(serde_json::from_str::<Reply>(&text).unwrap(), Reply::Err(refused));
        }
    }

    #[test]
    fn a_reason_of_a_later_version_is_still_a_refusal() {
        let refused: Refused = serde_json::from_str(r#"{"refused":"later"}"#).unwrap();
        assert_eq!(refused, Refused::Unknown);
    }
}
