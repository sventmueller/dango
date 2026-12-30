//! An artificial Mac: a note pad with a button, a text and a field for a password.

use std::sync::Mutex;

use ide_core::LockRepairing;

use crate::Helper;
use crate::care::{Care, care};
use crate::keys::Keys;
use crate::tree::Node;
use crate::wire::{Act, Answer, App, Refused, Request, Right, Rights, Seen, Target};

pub const NOTES: &str = "org.example.notes";
pub const NOTES_NAME: &str = "Notizblock";
pub const SHELL: &str = "com.apple.Terminal";

#[derive(Default)]
struct Shown {
    state: Rights,
    text: String,
    /// How often the button was pressed.
    pressed: usize,
    /// Set as the user stops the agents, until the next request hears it.
    stopped: bool,
    /// Whether somebody looked.
    seen: bool,
    done: Vec<Act>,
}

#[derive(Default)]
pub struct Mac(Mutex<Shown>);

impl Mac {
    /// One whose rights are all given.
    pub fn open() -> Mac {
        let mac = Mac::default();
        mac.shown().state = Rights {
            accessibility: true,
            screen: true,
        };
        mac
    }

    fn shown(&self) -> std::sync::MutexGuard<'_, Shown> {
        self.0.lock_repairing("the artificial Mac", |_| {})
    }

    pub fn stop(&self) {
        self.shown().stopped = true;
    }

    pub fn text(&self) -> String {
        self.shown().text.clone()
    }

    pub fn pressed(&self) -> usize {
        self.shown().pressed
    }

    /// What was carried out.
    pub fn done(&self) -> Vec<Act> {
        self.shown().done.clone()
    }
}

fn apps() -> Vec<App> {
    [
        (NOTES, NOTES_NAME),
        (SHELL, "Terminal"),
        ("com.apple.systempreferences", "Systemeinstellungen"),
    ]
    .map(|(id, name)| App {
        id: id.into(),
        name: name.into(),
        runs: true,
    })
    .into()
}

fn node(id: &str, role: &str, label: &str, value: &str) -> Node {
    Node {
        id: id.into(),
        depth: 1,
        role: role.into(),
        label: label.into(),
        value: value.into(),
        ..Node::default()
    }
}

fn target(act: &Act, seen: bool) -> Result<Target, Refused> {
    if act.element().is_some() && !seen {
        return Err(Refused::Unseen);
    }
    if let Act::Press { keys } = act {
        Keys::read(keys).ok_or(Refused::Keys)?;
    }
    let element = match act.element() {
        Some("e1") => Some("Taste „Sichern“"),
        Some("e2") => Some("Textfeld „Text“"),
        Some("e3") => return Err(Refused::Secret),
        Some(_) => return Err(Refused::Unseen),
        None => None,
    };
    Ok(Target {
        window: "Einkauf".into(),
        element: element.map(str::to_owned),
        to: matches!(act, Act::Drag { .. }).then(|| "Ordner „Archiv“".to_owned()),
        look: 0,
    })
}

impl Helper for Mac {
    fn ask(&self, request: &Request) -> Result<Answer, Refused> {
        let mut mac = self.shown();
        let app = match request {
            Request::State {} => return Ok(Answer::State(mac.state)),
            Request::Access { right } => {
                match right {
                    Right::Accessibility => mac.state.accessibility = true,
                    Right::Screen => mac.state.screen = true,
                    Right::Unknown => return Err(Refused::Unknown),
                }
                return Ok(Answer::Done {});
            }
            Request::Apps {} => {
                let used = apps().into_iter().filter(|app| care(&app.id) != Care::Never);
                return Ok(Answer::Apps(used.collect()));
            }
            Request::App { named } => {
                let found = apps().into_iter().find(|app| app.id == *named || app.name == *named);
                return found.map(Answer::App).ok_or(Refused::NoApp);
            }
            Request::Look { app, .. } | Request::Before { app, .. } | Request::Carry { app, .. } => app,
        };
        if care(app) == Care::Never {
            return Err(Refused::Barred);
        }
        if std::mem::take(&mut mac.stopped) {
            return Err(Refused::Stopped);
        }
        if !mac.state.accessibility {
            let right = Right::Accessibility;
            return Err(Refused::Right { right });
        }
        match request {
            Request::Before { act, .. } => target(act, mac.seen).map(Answer::Target),
            Request::Carry {
                act, target: agreed, ..
            } => {
                if target(act, mac.seen)? != *agreed {
                    return Err(Refused::Changed);
                }
                match act {
                    Act::Set { text, .. } => mac.text.clone_from(text),
                    Act::Type { text } => mac.text += text,
                    Act::Click { .. } | Act::Perform { .. } => mac.pressed += 1,
                    _ => {}
                }
                mac.done.push(act.clone());
                Ok(Answer::Done {})
            }
            _ => {
                mac.seen = true;
                Ok(Answer::Seen(Box::new(Seen {
                    window: Some("Einkauf".into()),
                    nodes: vec![
                        node("e1", "Button", "Sichern", ""),
                        node("e2", "TextField", "Text", &mac.text),
                        node("e3", "SecureTextField", "Kennwort", ""),
                    ],
                    ..Seen::default()
                })))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::By;

    #[test]
    fn the_artificial_mac_leaves_alone_what_the_real_one_does() {
        let mac = Mac::open();
        let look = |app: &str| Request::Look {
            by: By {
                key: "1".into(),
                name: "A".into(),
            },
            app: app.into(),
            picture: false,
        };
        assert_eq!(mac.ask(&look("com.apple.systempreferences")), Err(Refused::Barred));
        mac.stop();
        assert_eq!(mac.ask(&look(NOTES)), Err(Refused::Stopped));
        assert!(matches!(mac.ask(&look(NOTES)), Ok(Answer::Seen(_))));
    }
}
