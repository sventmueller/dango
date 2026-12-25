//! The sheet for a longer text, dictated or pasted (E504), which goes to the terminal as one paste with Enter; what is
//! not sent yet stays for the next time.

use std::time::Duration;

use ide_companion::Action;
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadOnly};
use objc2_foundation::{NSString, NSUserDefaults};
use splat_i18n::t;

use super::super::frames::Said;
use super::super::keys::BarKey;
use super::super::reaching::Way;
use super::super::screen::Screen;
use super::LiveController;
use crate::appearance::ns;
use crate::write_sheet;

/// The time between the text and Enter, as Claude Code takes an Enter that comes with a paste for a part of it.
const BEFORE_ENTER: Duration = Duration::from_millis(80);

impl LiveController {
    /// Asks for a text and sends it.
    pub(super) fn write(&self) {
        let ivars = self.ivars();
        if !matches!(self.way(), Way::Live | Way::Lines) {
            return;
        }
        let key = draft_key(&ivars.session);
        let kept = NSUserDefaults::standardUserDefaults().stringForKey(&key);
        let secret = ivars.front.borrow().password;
        let texts = (
            t("Text schreiben"),
            t("Geht als Ganzes mit Enter an das Terminal."),
            t("Senden"),
        );
        let weak = Weak::from(self);
        write_sheet::present_kept(
            self,
            texts,
            &kept.map(|text| text.to_string()).unwrap_or_default(),
            move |text| {
                if !secret {
                    keep(&key, text);
                }
            },
            move |text| {
                if let Some(this) = weak.load() {
                    this.send_text(text);
                }
            },
        );
    }

    fn send_text(&self, text: String) {
        let ivars = self.ivars();
        let key = draft_key(&ivars.session);
        let Some(canvas) = self.canvas() else { return };
        if self.way() == Way::Live {
            let modes = canvas.screen(Screen::modes);
            self.say(Said::Input(ide_keys::encode_paste(&text, &modes)));
            keep(&key, "");
            let weak = Weak::from(self);
            crate::later::after(self.mtm(), BEFORE_ENTER, move |_| {
                if let Some(this) = weak.load() {
                    let modes = canvas_modes(&this);
                    this.say(Said::Input(BarKey::Enter.bytes(false, &modes)));
                }
            });
            return;
        }
        let (session, running) = (ivars.session.clone(), ivars.lines.running.borrow().clone());
        let action = if self.takes_keys() {
            Action::TypeText {
                session,
                text,
                enter: true,
                running,
            }
        } else {
            Action::TypeLine { session, text, running }
        };
        self.perform(action, move |_, done| {
            if done {
                keep(&key, "");
            }
        });
    }
}

fn canvas_modes(this: &LiveController) -> ide_keys::InputModes {
    this.canvas()
        .map(|canvas| canvas.screen(Screen::modes))
        .unwrap_or_default()
}

fn draft_key(session: &str) -> Retained<NSString> {
    ns(&format!("terminal-draft-{session}"))
}

/// Keeps `text` under `key`, nothing where it is empty.
fn keep(key: &NSString, text: &str) {
    let defaults = NSUserDefaults::standardUserDefaults();
    if text.trim().is_empty() {
        defaults.removeObjectForKey(key);
    } else {
        // SAFETY: a string is a property list object, which the defaults take.
        unsafe { defaults.setObject_forKey(Some(&ns(text)), key) };
    }
}
