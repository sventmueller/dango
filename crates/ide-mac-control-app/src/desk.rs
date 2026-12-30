//! Answers what the server asks, one step after the other, and stops as the user says so (E661).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

use ide_core::LockRepairing;
use ide_mac_control::Helper;
use ide_mac_control::care::{Care, care};
use ide_mac_control::wire::{Answer, By, Refused, Request, Right, Rights, Seen};
use objc2_application_services::{AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};

use crate::ax::Element;
use crate::look::{Look, Reading};
use crate::{act, apps, picture};

/// How many looks are remembered, one for each agent and app.
const REMEMBERED: usize = 64;

/// Which agent uses which app now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Working {
    pub agent: String,
    pub app: String,
}

pub struct Desk {
    /// Held for the length of a step, so that never two agents use the Mac at once.
    looks: Mutex<Looks>,
    /// The agents the user stopped: when, and whether each has heard of it.
    stopped: Mutex<HashMap<String, (Instant, bool)>>,
    /// The agents that did something.
    known: Mutex<Vec<String>>,
    shows: Box<dyn Fn(&Working) + Send + Sync>,
}

#[derive(Default)]
struct Looks {
    kept: Vec<((String, String), Look)>,
    /// How many elements were told, as none gets the id of another.
    told: u64,
    /// The number of the last look.
    number: u64,
}

/// The rights this process has.
pub fn rights() -> Rights {
    Rights {
        accessibility: AXIsProcessTrusted(),
        screen: picture::is_allowed(),
    }
}

/// Has macOS ask the user for `right`.
fn ask_for(right: Right) -> Result<(), Refused> {
    match right {
        Right::Accessibility => {
            // SAFETY: The key is a constant of the framework's.
            let key: &CFString = unsafe { kAXTrustedCheckOptionPrompt };
            let options = CFDictionary::from_slices(&[key], &[CFBoolean::new(true)]);
            // SAFETY: A dictionary with the one key this call reads and its flag.
            let _ = unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
            Ok(())
        }
        Right::Screen => {
            picture::ask();
            Ok(())
        }
        Right::Unknown => Err(Refused::Unknown),
    }
}

impl Desk {
    /// One that has `shows` tell the user what goes on.
    pub fn new(shows: Box<dyn Fn(&Working) + Send + Sync>) -> Desk {
        Desk {
            looks: Mutex::default(),
            stopped: Mutex::default(),
            known: Mutex::default(),
            shows,
        }
    }

    /// Stops every agent that did something: what waits or runs ends, and each hears of it once.
    pub fn stop(&self) {
        let known = std::mem::take(&mut *self.known.lock_repairing("the agents on the Mac", |_| {}));
        let mut stopped = self.stopped.lock_repairing("the stopped agents", |_| {});
        for key in known {
            stopped.insert(key, (Instant::now(), false));
        }
    }

    /// Whether the program may end: nothing goes on, and every agent the user stopped has heard of it, as only this
    /// program knows. Without the right to act none can go on anyway.
    pub fn may_end(&self) -> bool {
        let stopped = self.stopped.lock_repairing("the stopped agents", |_| {});
        let all_heard = stopped.values().all(|(_, has_heard)| *has_heard);
        self.looks.try_lock().is_ok() && (all_heard || !rights().accessibility)
    }

    /// Whether an agent may still act on what it saw, which a new run of the program knows nothing of.
    pub fn remembers(&self) -> bool {
        self.looks.try_lock().map_or(true, |looks| !looks.kept.is_empty())
    }

    /// Refuses what the agent `key` asked at `came`, before the user stopped it, and the first it asks afterwards.
    fn goes_on(&self, key: &str, came: Instant) -> Result<(), Refused> {
        let mut stopped = self.stopped.lock_repairing("the stopped agents", |_| {});
        match stopped.get_mut(key) {
            Some((at, has_heard)) if came <= *at || !*has_heard => {
                *has_heard = true;
                Err(Refused::Stopped)
            }
            _ => Ok(()),
        }
    }

    fn begin(&self, by: &By, app: &str) {
        let mut known = self.known.lock_repairing("the agents on the Mac", |_| {});
        if !known.contains(&by.key) {
            known.push(by.key.clone());
        }
        drop(known);
        let name = apps::name(app).unwrap_or_else(|| app.to_owned());
        (self.shows)(&Working {
            agent: by.name.clone(),
            app: name,
        });
    }

    fn look(
        &self,
        looks: &mut Looks,
        (by, app): (&By, &str),
        wants_picture: bool,
        goes_on: &dyn Fn() -> Result<(), Refused>,
    ) -> Result<Seen, Refused> {
        let pid = apps::started(app)?;
        goes_on()?;
        let element = Element::app(pid);
        // Apps built on Chromium tell of their pages only once somebody asks for it.
        element.set_flag("AXManualAccessibility", true);
        let window = element.front_window().ok_or(Refused::NoWindow)?;
        let frame = window.frame().ok_or(Refused::NoWindow)?;
        let taken = wants_picture.then(|| picture::of(pid, &window, frame));
        goes_on()?;
        let mut reading = Reading::from(looks.told);
        reading.read(&element, &window);
        looks.told = reading.next();
        let (picture, no_picture, scale) = match taken {
            Some(Ok((picture, scale))) => (Some(picture), None, Some(scale)),
            Some(Err(why)) => (None, Some(why), None),
            None => (None, None, None),
        };
        let seen = Seen {
            window: Some(window.text("AXTitle")),
            nodes: reading.nodes,
            cut: reading.cut,
            picture,
            no_picture,
        };
        goes_on()?;
        looks.number = ide_core::clock::now_ms().max(looks.number + 1);
        let look = Look {
            number: looks.number,
            window,
            frame,
            scale,
            known: reading.known,
        };
        let key = (by.key.clone(), app.to_owned());
        looks.kept.retain(|(kept, _)| *kept != key);
        looks.kept.push((key, look));
        let over = looks.kept.len().saturating_sub(REMEMBERED);
        looks.kept.drain(..over);
        Ok(seen)
    }
}

impl Helper for Desk {
    fn ask(&self, request: &Request) -> Result<Answer, Refused> {
        let came = Instant::now();
        let (by, app) = match request {
            Request::State {} => return Ok(Answer::State(rights())),
            Request::Access { right } => {
                // The program has to start anew to hear of this right, which it does only once it remembers nothing.
                if *right == Right::Screen {
                    self.looks.lock_repairing("the use of the Mac", |_| {}).kept.clear();
                }
                return ask_for(*right).map(|()| Answer::Done {});
            }
            Request::Apps {} => return Ok(Answer::Apps(apps::all())),
            Request::App { named } => return apps::named(named).map(Answer::App),
            Request::Look { by, app, .. } | Request::Before { by, app, .. } | Request::Carry { by, app, .. } => {
                (by, app.as_str())
            }
        };
        if care(app) == Care::Never {
            return Err(Refused::Barred);
        }
        if !rights().accessibility {
            let right = Right::Accessibility;
            return Err(Refused::Right { right });
        }
        let mut looks = self.looks.lock_repairing("the use of the Mac", |_| {});
        self.goes_on(&by.key, came)?;
        self.begin(by, app);
        let goes_on = || self.goes_on(&by.key, came);
        if let Request::Look { picture, .. } = request {
            let seen = self.look(&mut looks, (by, app), *picture, &goes_on);
            return seen.map(|seen| Answer::Seen(Box::new(seen)));
        }
        let key = (by.key.clone(), app.to_owned());
        let look = looks.kept.iter().find(|(kept, _)| *kept == key).map(|(_, look)| look);
        let pid = apps::pid(app).ok_or(Refused::Changed)?;
        let seen = act::Seen {
            pid,
            app: Element::app(pid),
            look: look.ok_or(Refused::Unseen)?,
        };
        match request {
            Request::Carry { act, target, .. } => {
                let done = seen.carry(act, target, &goes_on).map(|()| Answer::Done {});
                // The window with the button to stop it stays a while from here on.
                self.begin(by, app);
                done
            }
            Request::Before { act, .. } => seen.target(act).map(Answer::Target),
            _ => Err(Refused::Unknown),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk() -> Desk {
        let desk = Desk::new(Box::new(|_| {}));
        desk.known.lock().unwrap().push("a".into());
        desk
    }

    #[test]
    fn a_stopped_agent_hears_of_it_once_and_what_waited_does_not_run() {
        let desk = desk();
        let waited = Instant::now();
        assert_eq!(desk.goes_on("a", waited), Ok(()));
        desk.stop();
        let later = Instant::now();
        assert_eq!(desk.goes_on("a", later), Err(Refused::Stopped));
        assert_eq!(desk.goes_on("a", later), Ok(()), "asked anew after it heard");
        assert_eq!(desk.goes_on("a", waited), Err(Refused::Stopped), "came before");
        assert_eq!(desk.goes_on("b", waited), Ok(()), "did nothing yet");
    }

    #[test]
    fn the_program_stays_until_a_stopped_agent_heard_of_it() {
        let desk = desk();
        desk.stop();
        assert!(!desk.may_end() || !rights().accessibility);
        assert_eq!(desk.goes_on("a", Instant::now()), Err(Refused::Stopped));
        assert!(desk.may_end() && !desk.remembers());
    }

    #[test]
    fn an_app_that_is_left_alone_is_refused_before_anything_else() {
        let look = Request::Look {
            by: By {
                key: "a".into(),
                name: "A".into(),
            },
            app: ide_product::BUNDLE_ID.into(),
            picture: true,
        };
        assert_eq!(desk().ask(&look), Err(Refused::Barred));
    }
}
