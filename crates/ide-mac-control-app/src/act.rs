//! What a step meets, and carrying it out (R273): only on what the agent saw last and only in its app.

use ide_mac_control::keys::Keys;
use ide_mac_control::wire::{Act, Button, Place, Point, Refused, Target};
use objc2_core_foundation::CGPoint;

use crate::ax::{Element, Facts, SECURE, contains, middle};
use crate::look::{Known, Look, described};
use crate::{apps, input, layout};

/// The most steps one call scrolls.
const FARTHEST: u32 = 30;

/// An app with what an agent saw last of it.
pub(crate) struct Seen<'a> {
    pub(crate) pid: libc::pid_t,
    pub(crate) app: Element,
    pub(crate) look: &'a Look,
}

impl Seen<'_> {
    /// What `act` meets now; refused where the app is not as the agent saw it.
    pub(crate) fn target(&self, act: &Act) -> Result<Target, Refused> {
        let window = self.app.front_window().ok_or(Refused::NoWindow)?;
        // An open menu or a sheet may count as the window in front of its own app.
        if window != self.look.window && window.element("AXParent").as_ref() != Some(&self.look.window) {
            return Err(Refused::Changed);
        }
        let mut dragged_to = None;
        let element = match act {
            Act::Click { place, .. } | Act::Scroll { place, .. } => match place {
                Place::Element(id) => Some(self.known(id)?.described.clone()),
                Place::Point(at) => self.under(*at)?,
            },
            Act::Perform { element, .. } => Some(self.known(element)?.described.clone()),
            Act::Set { element, .. } => {
                let known = self.known(element)?;
                refuse_secret(&known.element.facts().ok_or(Refused::Changed)?)?;
                Some(known.described.clone())
            }
            Act::Type { .. } => self.focused()?,
            Act::Press { keys } => {
                Keys::read(keys).ok_or(Refused::Keys)?;
                self.focused()?
            }
            Act::Drag { from, to } => {
                dragged_to = self.under(*to)?;
                self.under(*from)?
            }
        };
        Ok(Target {
            window: window.text("AXTitle"),
            element,
            to: dragged_to,
            look: self.look.number,
        })
    }

    /// The element `id` of the last look, if it is still what it was.
    fn known(&self, id: &str) -> Result<&Known, Refused> {
        let known = self.look.known.get(id).ok_or(Refused::Unseen)?;
        let now = known.element.facts().ok_or(Refused::Changed)?;
        if described(&now) == known.described {
            Ok(known)
        } else {
            Err(Refused::Changed)
        }
    }

    /// The element with the keyboard; none where the app names none.
    fn focused(&self) -> Result<Option<String>, Refused> {
        let facts = self
            .app
            .element("AXFocusedUIElement")
            .and_then(|focused| focused.facts());
        if let Some(facts) = &facts {
            refuse_secret(facts)?;
        }
        if layout::is_secret() {
            return Err(Refused::Secret);
        }
        Ok(facts.as_ref().map(described))
    }

    /// Where the pixel `at` of the last picture is on screen.
    fn place(&self, at: Point) -> Result<CGPoint, Refused> {
        let scale = self.look.scale.ok_or(Refused::Unseen)?;
        let now = self.look.window.frame().ok_or(Refused::Changed)?;
        let seen = self.look.frame;
        // One that only moved is still the same picture.
        if (now.size.width - seen.size.width).abs() > 1.0 || (now.size.height - seen.size.height).abs() > 1.0 {
            return Err(Refused::Changed);
        }
        let place = CGPoint::new(now.origin.x + at.x / scale, now.origin.y + at.y / scale);
        if contains(now, place) {
            Ok(place)
        } else {
            Err(Refused::Covered)
        }
    }

    fn under(&self, at: Point) -> Result<Option<String>, Refused> {
        let place = self.place(at)?;
        let facts = self.app.at(place).and_then(|element| element.facts());
        Ok(facts.as_ref().map(described))
    }

    /// Carries `act` out if it still meets `agreed`, step by step while `goes_on` says so.
    pub(crate) fn carry(
        &self,
        act: &Act,
        agreed: &Target,
        goes_on: &dyn Fn() -> Result<(), Refused>,
    ) -> Result<(), Refused> {
        // The title of a window may count something that goes on, so it alone is no reason to stop.
        let now = self.target(act)?;
        if (now.look, now.element, now.to) != (agreed.look, agreed.element.clone(), agreed.to.clone()) {
            return Err(Refused::Changed);
        }
        match act {
            Act::Click {
                place: Place::Element(id),
                button: Button::Left,
                double: false,
            } if self.presses(id)? => {
                let element = &self.known(id)?.element;
                goes_on()?;
                element.perform("AXPress").map_err(|_| Refused::Unable)
            }
            Act::Click { place, button, double } => {
                let at = self.at(place)?;
                self.come()?;
                self.is_free(at)?;
                input::Pointer::take()?.click(at, *button, *double, &|| self.still(at, goes_on))
            }
            Act::Perform { element, action } => {
                let element = &self.known(element)?.element;
                let wanted = format!("AX{}", action.strip_prefix("AX").unwrap_or(action));
                if !element.actions().contains(&wanted) {
                    return Err(Refused::Unable);
                }
                goes_on()?;
                element.perform(&wanted).map_err(|_| Refused::Unable)
            }
            Act::Set { element, text } => {
                let element = &self.known(element)?.element;
                goes_on()?;
                // Some apps take a value only where the keyboard is; one that takes no focus may take it all the same.
                element.set_flag("AXFocused", true);
                goes_on()?;
                if element.set_text("AXValue", text) && element.text("AXValue") == *text {
                    Ok(())
                } else {
                    Err(Refused::Unable)
                }
            }
            Act::Type { text } => {
                self.come()?;
                self.focused()?;
                let field = self.app.element("AXFocusedUIElement");
                input::text(self.pid, text, &|has_moved| {
                    goes_on()?;
                    self.takes_text(field.as_ref().filter(|_| !has_moved))
                })
            }
            Act::Press { keys } => {
                let keys = Keys::read(keys).ok_or(Refused::Keys)?;
                self.come()?;
                self.focused()?;
                goes_on()?;
                input::press(self.pid, keys)
            }
            Act::Scroll {
                place,
                direction,
                steps,
            } => {
                let at = self.at(place)?;
                self.come()?;
                self.is_free(at)?;
                let steps = (*steps).clamp(1, FARTHEST);
                input::Pointer::take()?.scroll(at, *direction, steps, &|| self.still(at, goes_on))
            }
            Act::Drag { from, to } => {
                let (from, to) = (self.place(*from)?, self.place(*to)?);
                self.come()?;
                self.is_free(from)?;
                self.is_free(to)?;
                let still = || self.still(from, goes_on).and_then(|()| self.still(to, goes_on));
                input::Pointer::take()?.drag((from, to), &still, goes_on)
            }
        }
    }

    /// Refuses text for a field for a password, or for another field than `field` where the text itself did not lead
    /// there.
    fn takes_text(&self, field: Option<&Element>) -> Result<(), Refused> {
        let now = self.app.element("AXFocusedUIElement");
        if layout::is_secret() || now.as_ref().is_some_and(|now| now.text("AXSubrole") == SECURE) {
            return Err(Refused::Secret);
        }
        if field.is_some() && now.as_ref() != field {
            return Err(Refused::Changed);
        }
        Ok(())
    }

    fn presses(&self, id: &str) -> Result<bool, Refused> {
        let known = self.known(id)?;
        Ok(known.element.actions().iter().any(|action| action == "AXPress"))
    }

    fn at(&self, place: &Place) -> Result<CGPoint, Refused> {
        match place {
            Place::Element(id) => {
                let element = &self.known(id)?.element;
                // One that is scrolled away comes into view first, where the app can do that.
                let _ = element.perform("AXScrollToVisible");
                element.visible().map(middle)
            }
            Place::Point(at) => self.place(*at),
        }
    }

    fn come(&self) -> Result<(), Refused> {
        if apps::is_in_front(self.pid) || apps::bring(self.pid, &self.look.window) {
            return Ok(());
        }
        Err(Refused::Failed {
            why: "the app did not come to the front".to_owned(),
        })
    }

    /// Whether a click at `at` reaches this app and no window over it.
    fn is_free(&self, at: CGPoint) -> Result<(), Refused> {
        // The window server orders the windows a moment after the app became the active one.
        if apps::until(apps::COME, || self.is_upper(at)) {
            Ok(())
        } else {
            Err(Refused::Covered)
        }
    }

    fn is_upper(&self, at: CGPoint) -> bool {
        Element::uppermost(at).and_then(|element| element.pid()) == Some(self.pid)
    }

    /// Whether the next event at `at` is wanted and reaches this app.
    fn still(&self, at: CGPoint, goes_on: &dyn Fn() -> Result<(), Refused>) -> Result<(), Refused> {
        goes_on()?;
        if self.is_upper(at) {
            Ok(())
        } else {
            Err(Refused::Covered)
        }
    }
}

fn refuse_secret(facts: &Facts) -> Result<(), Refused> {
    if facts.subrole == SECURE {
        Err(Refused::Secret)
    } else {
        Ok(())
    }
}
