//! Agents look at and use other apps of the user's Mac (docs/phase-45.md, E656–E664): the user is asked for each app and
//! before each step, and the program with macOS's leave carries it out.

use ide_connectors::rights::Role;
use ide_mac_control::care::{Care, care};
use ide_mac_control::keys::Keys;
use ide_mac_control::settings::{Allowed, What};
use ide_mac_control::wire::{Act, Answer, App, Button, By, Direction, Place, Point, Refused, Request, Seen, Target};
use ide_mac_control::{Helper, tree};
use ide_mcp::link::{Outcome, Part, Reason};
use ide_mcp::reading::foreign;
use serde_json::{Value, json};
use splat_i18n::{t, tf};

use super::asking::{self, Agreed};
use super::calls::{Call, Who};
use super::connectors;
use super::reading::pretty;
use super::words::{Words, whole};
use crate::hub::Hub;
use crate::mac_control::note;
use crate::mac_control_book::Grant;

/// The most characters of a name an app gives a window or an element.
const NAMED: usize = 160;
const OFF: &str = "The user switched the use of other apps off.";

pub(super) fn run(hub: &Hub, call: &Call, who: &Who) -> Result<Outcome, Reason> {
    // Nobody watches the others, or what they find goes elsewhere.
    if !matches!(who.role, Role::Thread | Role::Outside) {
        return Err("Only an agent whose thread the user follows may use other apps.".into());
    }
    let helper = helper(hub)?;
    if call.tool.name == "mac_apps" {
        let Answer::Apps(apps) = ask(helper, &Request::Apps {})? else {
            return Err(told(&Refused::Unknown));
        };
        let apps: Vec<Value> = (apps.iter())
            .map(|app| json!({"name": app.name, "id": app.id, "runs": app.runs}))
            .collect();
        return Ok(Outcome::text(pretty(&json!(apps))));
    }
    let named = call.text("app").to_owned();
    let Answer::App(app) = ask(helper, &Request::App { named })? else {
        return Err(told(&Refused::Unknown));
    };
    if care(&app.id) == Care::Never {
        return Err(told(&Refused::Barred));
    }
    let using = Using { hub, call, who, app };
    let done = using.may_look().and_then(|()| {
        if call.tool.name == "mac_look" {
            using.look()
        } else {
            using.step()
        }
    });
    done.map_err(|why| match why {
        Why::Refused(refused) => {
            if refused == Refused::Stopped {
                hub.mac_control().halt(&who.key);
                note(hub, &who.name, &using.app.name, What::Stopped);
            }
            told(&refused)
        }
        Why::Said(reason) => reason,
    })
}

fn helper(hub: &Hub) -> Result<&dyn Helper, Reason> {
    if !hub.mac_control().is_on() {
        return Err(OFF.into());
    }
    hub.mac_control().helper().map_err(|why| told(&why))
}

fn ask(helper: &dyn Helper, request: &Request) -> Result<Answer, Reason> {
    helper.ask(request).map_err(|why| told(&why))
}

fn told(why: &Refused) -> Reason {
    why.to_string().into()
}

/// Why nothing came of a call.
enum Why {
    Refused(Refused),
    Said(Reason),
}

impl From<Refused> for Why {
    fn from(refused: Refused) -> Why {
        Why::Refused(refused)
    }
}

impl From<Reason> for Why {
    fn from(reason: Reason) -> Why {
        Why::Said(reason)
    }
}

impl From<&str> for Why {
    fn from(reason: &str) -> Why {
        Why::Said(reason.into())
    }
}

/// One call of an agent about one app.
struct Using<'a> {
    hub: &'a Hub,
    call: &'a Call,
    who: &'a Who,
    app: App,
}

impl Using<'_> {
    fn by(&self) -> By {
        By {
            key: self.who.key.clone(),
            name: self.who.name.clone(),
        }
    }

    /// Asks the program, which the user may have switched off while they were asked.
    fn ask(&self, request: &Request) -> Result<Answer, Why> {
        self.call.go_on()?;
        Ok(helper(self.hub)?.ask(request)?)
    }

    fn agree(&self, words: Words) -> Result<Agreed, Reason> {
        let asks = (self.who, &self.who.home);
        asking::ask_app(self.hub, asks, self.call.tool.name, words, &self.call.cancel).map_err(Reason::from)
    }

    /// Whether the agent has no thread here. It only says what it is, so nothing the user allowed others counts for it.
    fn is_from_outside(&self) -> bool {
        self.who.role == Role::Outside
    }

    /// Has the user agree that the agent looks at the app, where nothing says so yet.
    fn may_look(&self) -> Result<(), Why> {
        let (book, key, project) = (self.hub.mac_control(), &self.who.key, &self.who.home.folder);
        let for_good = !self.is_from_outside() && book.is_allowed(project, &self.app.id);
        if book.may_look(key, &self.app.id, for_good) {
            return Ok(());
        }
        let asked = book.taken_back();
        let agreed = self.agree(looking(self.who, &self.app, self.is_from_outside()))?;
        book.grant(asked, key, &self.app.id, Grant::Look);
        if agreed == Agreed::Always && !self.is_from_outside() {
            let allowed = Allowed {
                project: project.clone(),
                app: self.app.id.clone(),
                name: self.app.name.clone(),
            };
            if let Err(why) = book.allow(asked, allowed) {
                ide_core::diag::report("keeping which app agents may look at", why);
            }
        }
        Ok(())
    }

    fn look(&self) -> Result<Outcome, Why> {
        let wanted = self.call.arguments.get("picture").and_then(Value::as_bool);
        // Before the answer is there, so that none reaches the agent without its marks.
        connectors::from_elsewhere(self.hub, self.who);
        let request = Request::Look {
            by: self.by(),
            app: self.app.id.clone(),
            picture: wanted.unwrap_or(true),
        };
        let Answer::Seen(seen) = self.ask(&request)? else {
            return Err(Refused::Unknown.into());
        };
        note(self.hub, &self.who.name, &self.app.name, What::Looked);
        Ok(shown(&self.app, *seen, self.call.text("find")))
    }

    fn step(&self) -> Result<Outcome, Why> {
        let act = act(self.call)?;
        let before = Request::Before {
            by: self.by(),
            app: self.app.id.clone(),
            act: act.clone(),
        };
        let Answer::Target(target) = self.ask(&before)? else {
            return Err(Refused::Unknown.into());
        };
        let book = self.hub.mac_control();
        if !book.may_use(&self.who.key, &self.app.id) {
            let asked = book.taken_back();
            let agreed = self.agree(stepping(self.who, &self.app, &act, &target)?)?;
            if agreed == Agreed::Always && care(&self.app.id) == Care::Usual {
                book.grant(asked, &self.who.key, &self.app.id, Grant::Use);
            }
        }
        let what = what(&act);
        let carry = Request::Carry {
            by: self.by(),
            app: self.app.id.clone(),
            act,
            target,
        };
        self.ask(&carry)?;
        note(self.hub, &self.who.name, &self.app.name, what);
        Ok(Outcome::text("Done. Look again before you go on what you saw."))
    }
}

fn what(act: &Act) -> What {
    match act {
        Act::Click { .. } | Act::Perform { .. } => What::Clicked,
        Act::Set { .. } | Act::Type { .. } => What::Typed,
        Act::Press { .. } => What::Pressed,
        Act::Scroll { .. } => What::Scrolled,
        Act::Drag { .. } => What::Dragged,
    }
}

fn shown(app: &App, seen: Seen, find: &str) -> Outcome {
    let (text, left) = tree::text(&seen.nodes, find);
    let window = seen.window.unwrap_or_default();
    let mut said = foreign(
        &format!("the app {}", app.name),
        &format!("Window \"{window}\"\n{text}"),
    );
    if left > 0 {
        said += &format!("\n{left} more elements are left out; name what you look for with `find`.");
    }
    if seen.cut {
        said += "\nThe window has more than could be read at once.";
    }
    if let Some(why) = seen.no_picture {
        said += &format!("\nThere is no picture: {why}");
    }
    let mut parts = Vec::new();
    if let Some(picture) = seen.picture {
        said += &format!(
            "\nThe picture is {} pixels wide and {} high.",
            picture.width, picture.height
        );
        parts.push(Part::Picture {
            media_type: picture.media_type,
            base64: picture.base64,
        });
    }
    parts.insert(0, Part::Text(said));
    Outcome { parts, failed: false }
}

/// The step a call names.
fn act(call: &Call) -> Result<Act, Reason> {
    let element = || call.text("element").to_owned();
    // Without a question as well: nobody can stop in time what takes minutes to type.
    let text = || whole(call.text("text"), "Write it in parts.");
    #[expect(clippy::cast_precision_loss, reason = "pixels of a picture")]
    let point = |x: &str, y: &str| {
        Some(Point {
            x: call.number(x)? as f64,
            y: call.number(y)? as f64,
        })
    };
    let place = || match (element(), point("x", "y")) {
        (id, _) if !id.is_empty() => Ok(Place::Element(id)),
        (_, Some(at)) => Ok(Place::Point(at)),
        _ => Err(Reason::from("Name an `element`, or `x` and `y`.")),
    };
    Ok(match call.tool.name {
        "mac_click" => Act::Click {
            place: place()?,
            button: if call.text("button") == "right" {
                Button::Right
            } else {
                Button::Left
            },
            double: call.arguments.get("double").and_then(Value::as_bool) == Some(true),
        },
        "mac_action" => Act::Perform {
            element: element(),
            action: call.text("action").to_owned(),
        },
        "mac_set_value" => Act::Set {
            element: element(),
            text: text()?,
        },
        "mac_type" => Act::Type { text: text()? },
        "mac_press_key" => Act::Press {
            keys: call.text("keys").to_owned(),
        },
        "mac_scroll" => Act::Scroll {
            place: place()?,
            direction: match call.text("direction") {
                "up" => Direction::Up,
                "left" => Direction::Left,
                "right" => Direction::Right,
                _ => Direction::Down,
            },
            steps: call
                .number("steps")
                .and_then(|steps| u32::try_from(steps).ok())
                .unwrap_or(1),
        },
        "mac_drag" => {
            let missing = || Reason::from("Name where it begins and ends.");
            Act::Drag {
                from: point("from_x", "from_y").ok_or_else(missing)?,
                to: point("to_x", "to_y").ok_or_else(missing)?,
            }
        }
        _ => return Err("The server does not know this tool.".into()),
    })
}

fn looking(who: &Who, app: &App, is_from_outside: bool) -> Words {
    let detail = t(
        "Der Agent liest dann, was im Fenster dieser App steht, auch als Bild. Das geht an den Anbieter seines Modells. Bevor er etwas ändert, wirst du gefragt. Läuft die App nicht, wird sie gestartet.",
    );
    let always =
        t("„Immer erlauben“ gilt für diese App in diesem Projekt, bis du es in den Einstellungen zurücknimmst.");
    Words {
        title: tf("Darf „{}“ die App „{}“ ansehen?", &[&who.name, &app.name]),
        detail: if is_from_outside {
            detail.to_owned()
        } else {
            format!("{detail} {always}")
        },
        command: None,
        always: (!is_from_outside).then(|| app.name.clone()),
    }
}

/// What an app says of itself, which must not look like words of this program's.
fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(NAMED).collect()
}

/// What the title and the element leave open of `act`.
fn manner(act: &Act, target: &Target) -> Vec<String> {
    let at = |point: &Point| format!("({:.0}, {:.0})", point.x, point.y);
    match act {
        Act::Click { button, double, .. } => {
            let kind = match (button, double) {
                (Button::Left, false) => return Vec::new(),
                (Button::Left, true) => t("Doppelklick"),
                (Button::Right, false) => t("Rechtsklick"),
                (Button::Right, true) => t("Doppelklick mit der rechten Taste"),
            };
            vec![kind.to_owned()]
        }
        Act::Set { .. } => vec![t("Der bisherige Inhalt wird ersetzt.").to_owned()],
        Act::Type { text } if text.contains(['\n', '\r', '\t']) => {
            vec![t("⏎ drückt die Eingabetaste, ⇥ die Tabulatortaste.").to_owned()]
        }
        Act::Scroll { direction, steps, .. } => {
            let steps: &[&str] = &[&steps.to_string()];
            vec![match direction {
                Direction::Up => tf("Nach oben, Schritte: {}", steps),
                Direction::Down => tf("Nach unten, Schritte: {}", steps),
                Direction::Left => tf("Nach links, Schritte: {}", steps),
                Direction::Right => tf("Nach rechts, Schritte: {}", steps),
            }]
        }
        Act::Drag { from, to } => {
            let named = target.to.as_deref().map(one_line).unwrap_or_default();
            let to = format!("{named} {}", at(to));
            vec![tf("Ziehen von {} nach {}", &[&at(from), to.trim_start()])]
        }
        Act::Perform { .. } | Act::Type { .. } | Act::Press { .. } => Vec::new(),
    }
}

/// `text` with the keys it presses besides its letters.
fn with_keys(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.replace('\n', "⏎\n").replace('\t', "⇥")
}

/// What the user reads before `act`, which says all that will happen.
fn stepping(who: &Who, app: &App, act: &Act, target: &Target) -> Result<Words, Reason> {
    let names: &[&str] = &[&who.name, &app.name];
    let title = match act {
        Act::Click { .. } | Act::Perform { .. } => tf("Darf „{}“ in „{}“ klicken?", names),
        Act::Set { .. } | Act::Type { .. } => tf("Darf „{}“ in „{}“ schreiben?", names),
        Act::Press { .. } => tf("Darf „{}“ in „{}“ Tasten drücken?", names),
        Act::Scroll { .. } => tf("Darf „{}“ in „{}“ scrollen?", names),
        Act::Drag { .. } => tf("Darf „{}“ in „{}“ etwas ziehen?", names),
    };
    let mut lines = Vec::new();
    if !target.window.is_empty() {
        lines.push(tf("Fenster: {}", &[&one_line(&target.window)]));
    }
    match (&target.element, act) {
        (Some(element), Act::Type { .. } | Act::Press { .. }) => {
            lines.push(tf("Eingabe in: {}", &[&one_line(element)]))
        }
        (Some(element), _) => lines.push(tf("Element: {}", &[&one_line(element)])),
        (None, _) => lines.push(t("Die App nennt nicht, was an dieser Stelle liegt.").to_owned()),
    }
    lines.extend(manner(act, target));
    let command = match act {
        Act::Set { text, .. } => Some(text.clone()),
        Act::Type { text } => Some(with_keys(text)),
        Act::Press { keys } => Keys::read(keys).map(|keys| keys.shown()),
        Act::Perform { action, .. } => Some(whole(action, "")?),
        _ => None,
    };
    let goes_on = care(&app.id) == Care::Usual;
    lines.push(if goes_on {
        t("„Immer erlauben“ gilt für alle weiteren Schritte dieses Agenten in dieser App, bis der Thread endet oder du ihn anhältst. Was er dort liest, kann ihn zu Schritten verleiten, die du nicht willst.").to_owned()
    } else {
        t("Über diese App lassen sich Befehle und Programme ausführen. Du wirst deshalb vor jedem Schritt gefragt.").to_owned()
    });
    Ok(Words {
        title,
        detail: lines.join("\n"),
        command,
        always: goes_on.then(|| tf("„{}“ in diesem Thread", &[&app.name])),
    })
}
