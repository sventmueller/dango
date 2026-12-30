//! Tries what needs macOS's leave, by hand (docs/phase-45.md, V13): with `window` it is a small app with a text field, a
//! field for a password, a button and a long list; with the identifier of that app it looks at it and uses it as an
//! agent would, and says what came of each step. The terminal it runs in needs both rights.

#[cfg(target_os = "macos")]
mod window;

#[cfg(target_os = "macos")]
fn main() {
    match std::env::args().nth(1).as_deref() {
        None | Some("window") => window::run(),
        Some(app) => {
            let app = app.to_owned();
            // Without an app of its own the process may not take pictures.
            let _app = objc2::MainThreadMarker::new().map(objc2_app_kit::NSApplication::sharedApplication);
            let tried = ide_ui_common::util::spawn("trial", move || {
                ide_core::main_guard::blocking("trying the use of an app");
                let done = std::panic::catch_unwind(|| using::all(&app));
                std::process::exit(i32::from(done.is_err()));
            });
            if tried.is_ok() {
                // The layout of the keyboard and running apps are answered for by the main thread alone.
                objc2_core_foundation::CFRunLoop::run();
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod using {
    use ide_mac_control::Helper;
    use ide_mac_control::wire::{Act, Answer, Button, By, Direction, Place, Point, Refused, Request, Seen};
    use ide_mac_control_app::desk::{Desk, rights};

    fn fail(why: &str) -> ! {
        #[expect(clippy::panic, reason = "a trial ends where something is not as it should be")]
        {
            panic!("{why}");
        }
    }

    struct Trial {
        desk: Desk,
        app: String,
    }

    impl Trial {
        fn by() -> By {
            By {
                key: "trial".into(),
                name: "Trial".into(),
            }
        }

        fn look(&self, picture: bool) -> Seen {
            let (by, app) = (Trial::by(), self.app.clone());
            match self.desk.ask(&Request::Look { by, app, picture }) {
                Ok(Answer::Seen(seen)) => *seen,
                other => fail(&format!("no look: {other:?}")),
            }
        }

        fn act(&self, act: Act) -> Result<(), Refused> {
            let (by, app) = (Trial::by(), self.app.clone());
            let before = Request::Before {
                by: by.clone(),
                app: app.clone(),
                act: act.clone(),
            };
            let Answer::Target(target) = self.desk.ask(&before)? else {
                fail("no target");
            };
            ide_core::main_guard::blocking("trying a step");
            println!("  {act:?} meets {target:?}");
            let done = self.desk.ask(&Request::Carry { by, app, act, target }).map(drop);
            std::thread::sleep(std::time::Duration::from_millis(400));
            done
        }
    }

    fn id(seen: &Seen, role: &str, label: &str) -> String {
        let found = (seen.nodes.iter()).find(|node| node.role == role && node.label.contains(label));
        found
            .unwrap_or_else(|| fail(&format!("no {role} {label} in {:#?}", seen.nodes)))
            .id
            .clone()
    }

    fn value(seen: &Seen, role: &str, label: &str) -> String {
        let id = id(seen, role, label);
        let node = seen.nodes.iter().find(|node| node.id == id);
        node.map(|node| node.value.clone()).unwrap_or_default()
    }

    fn said(seen: &Seen) -> String {
        let said = seen.nodes.iter().find(|node| node.value.starts_with("said: "));
        said.map(|node| node.value.clone()).unwrap_or_default()
    }

    pub(super) fn all(app: &str) {
        println!("rights {:?}", rights());
        let trial = Trial {
            desk: Desk::new(Box::new(|_| {})),
            app: app.to_owned(),
        };
        let seen = trial.look(true);
        println!("{}", ide_mac_control::tree::text(&seen.nodes, "").0);
        let picture = seen
            .picture
            .as_ref()
            .unwrap_or_else(|| fail(&format!("no picture: {:?}", seen.no_picture)));
        println!("picture {}×{}", picture.width, picture.height);
        if let Some(file) = std::env::args().nth(2) {
            ide_core::atomic_write::write(std::path::Path::new(&file), picture.base64.as_bytes())
                .unwrap_or_else(|error| fail(&format!("{error}")));
        }

        let field = id(&seen, "TextField", "Name");
        let set = Act::Set {
            element: field.clone(),
            text: "Grüße".into(),
        };
        assert_eq!(trial.act(set), Ok(()));
        let place = Place::Element(field);
        let click = Act::Click {
            place,
            button: Button::Left,
            double: false,
        };
        assert_eq!(trial.act(click), Ok(()));
        let press = |keys: &str| Act::Press { keys: keys.into() };
        assert_eq!(trial.act(press("cmd+a")), Ok(()));
        let text = "Straße & 1 € 🙂".to_owned();
        assert_eq!(trial.act(Act::Type { text: text.clone() }), Ok(()));
        let seen = trial.look(false);
        assert_eq!(value(&seen, "TextField", "Name"), text, "typed");

        let button = |double| Act::Click {
            place: Place::Element(id(&seen, "Button", "Sagen")),
            button: Button::Left,
            double,
        };
        assert_eq!(trial.act(button(false)), Ok(()));
        let seen = trial.look(false);
        assert_eq!(said(&seen), format!("said: {text} 1"), "pressed");

        let secret = Act::Set {
            element: id(&seen, "SecureTextField", ""),
            text: "x".into(),
        };
        assert_eq!(trial.act(secret), Err(Refused::Secret));

        // The same button by its place in the picture, which the trial's window keeps at its lower left.
        let seen = trial.look(true);
        let picture = seen.picture.as_ref().unwrap_or_else(|| fail("no picture"));
        let at = Point {
            x: 60.0 * f64::from(picture.width) / 400.0,
            y: f64::from(picture.height) - 30.0 * f64::from(picture.width) / 400.0,
        };
        let by_place = Act::Click {
            place: Place::Point(at),
            button: Button::Left,
            double: false,
        };
        assert_eq!(trial.act(by_place), Ok(()));
        assert_eq!(
            said(&trial.look(true)),
            format!("said: {text} 2"),
            "clicked at its place"
        );

        let rows = |seen: &Seen| {
            let rows = seen.nodes.iter().filter(|node| node.value.starts_with("Zeile "));
            rows.map(|node| node.value.clone()).collect::<Vec<_>>()
        };
        let seen = trial.look(true);
        let first = rows(&seen);
        let scroll = Act::Scroll {
            place: Place::Element(id(&seen, "Table", "")),
            direction: Direction::Down,
            steps: 2,
        };
        assert_eq!(trial.act(scroll), Ok(()));
        let then = rows(&trial.look(false));
        println!("rows {:?} … then {:?} …", first.first(), then.first());
        assert_ne!(first.first(), then.first(), "scrolled");

        trial.desk.stop();
        assert_eq!(trial.act(press("Tab")), Err(Refused::Stopped));
        println!("all as it should be");
    }
}
