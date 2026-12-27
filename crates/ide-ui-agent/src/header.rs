//! The head of the agent tab: the session's title, then Remote Control, the focus view, the session's subagents and
//! background processes, bookmark, handing over to another agent, history and a new session.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSButton, NSClickGestureRecognizer, NSColor, NSLayoutConstraint, NSStackView, NSTextField};
use splat_i18n::{t, tf};

use crate::work::{Part, Tally};

use super::style;
use super::ui;
use ide_ui_common::paint;
use ide_ui_common::util::{ns, symbol};
use model::{Tint, WorkLook, WorkTip};
mod model;
#[cfg(feature = "selftest")]
mod selftest_probe;

/// The symbol of the button for the session's subagents, the one the activity view shows before each of them.
const SUBAGENTS: &str = "person.2";

/// The symbol of the button for the session's background processes.
const BACKGROUND: &str = "terminal";

/// The button that opens the list of `part`, unavailable until the session has some.
fn work_button(mtm: MainThreadMarker, target: &AnyObject, part: Part) -> Retained<NSButton> {
    let (name, action) = match part {
        Part::Subagents | Part::All => (SUBAGENTS, sel!(ideAgentSubagentList:)),
        Part::Background => (BACKGROUND, sel!(ideAgentBackgroundList:)),
    };
    let button = ui::symbol_button(
        mtm,
        name,
        part.heading(),
        ide_ui_common::style::symbol::SMALL,
        target,
        action,
        0,
    );
    button.setEnabled(false);
    button
}

/// The button that offers the agents the thread can go to, unavailable until the user asked for something.
fn hand_over_button(mtm: MainThreadMarker, target: &AnyObject) -> Retained<NSButton> {
    let button = ui::symbol_button(
        mtm,
        "arrowshape.turn.up.right",
        t("Weitergeben an"),
        ide_ui_common::style::symbol::SMALL,
        target,
        sel!(ideAgentHandOver:),
        0,
    );
    button.setEnabled(false);
    button
}

/// The session's title, which a double click renames.
fn title(mtm: MainThreadMarker, target: &AnyObject) -> Retained<NSTextField> {
    let title = ui::label(mtm, t("Neue Sitzung"), &style::bold(style::BODY), &paint::text());
    title.setToolTip(Some(&ns(t("Doppelklick zum Umbenennen"))));
    // SAFETY: The recognizer sends its action to the target, which answers it with a method that takes the sender;
    // the view keeps the recognizer, AppKit holds the target weakly.
    let rename = unsafe {
        NSClickGestureRecognizer::initWithTarget_action(
            NSClickGestureRecognizer::alloc(mtm),
            Some(target),
            Some(sel!(ideAgentRename:)),
        )
    };
    rename.setNumberOfClicksRequired(2);
    title.addGestureRecognizer(&rename);
    title
}

/// What the Remote Control button shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Remote {
    /// The agent offers none.
    Hidden,
    /// Off; a click turns it on.
    Off,
    Connecting,
    /// The current turn must finish before the session moves to the daemon.
    Moving,
    /// The phone reaches the session.
    Connected,
    /// It lost its connection or did not start, for this reason.
    Failed(String),
}

impl Remote {
    pub(crate) fn of(remote: &ide_session::RemoteControl) -> Remote {
        use ide_session::RemoteControl;
        match remote {
            RemoteControl::Unavailable => Remote::Hidden,
            RemoteControl::Off => Remote::Off,
            RemoteControl::Connecting => Remote::Connecting,
            RemoteControl::Connected(_) => Remote::Connected,
            RemoteControl::Failed(why) | RemoteControl::Taken(why) => Remote::Failed(why.clone()),
        }
    }
}

/// Whose Remote Control the button shows, which says where the session continues.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Claude's, for this session, on the phone and on claude.ai.
    Claude,
    /// Codex's, for every Codex session of the Mac, in Codex on the phone.
    Codex,
}

/// The words, the tooltip and whether it is an error, for `link` where it is to be shown.
fn link_look(link: &crate::Link) -> Option<(&'static str, String, bool)> {
    use crate::Link;
    let look = match link {
        Link::Here => return None,
        Link::Reconnecting => (
            t("Verbindet …"),
            t("Die Verbindung zum Server ist unterbrochen; die App stellt sie wieder her.").to_owned(),
            false,
        ),
        Link::Lost => (
            t("Nicht verbunden"),
            t("Der Server ist nicht erreichbar.").to_owned(),
            false,
        ),
        Link::Missing => (
            t("Sitzung fehlt auf dem Server"),
            t("Der Server führt diese Sitzung nicht mehr.").to_owned(),
            false,
        ),
        Link::Mismatch(why) => (t("Server passt nicht zur App"), why.0.clone(), true),
        Link::Fallback => (
            t("Ohne Server"),
            t("Kein Server hat die Sitzung übernommen: sie läuft in der App und endet mit ihr.").to_owned(),
            false,
        ),
    };
    Some(look)
}

/// Puts the title's text on the left edge of the window's tab bar, which AppKit insets 8 points from the content.
const TITLE_INSET: f64 = 8.0;
/// The head's height at the default text size.
const HEIGHT: f64 = 36.0;
/// The room between the title and the buttons at the default text size.
const SPACING: f64 = 8.0;

pub(crate) struct Header {
    pub(crate) view: Retained<NSStackView>,
    /// Holds the head at its height, which follows the text size.
    height: Retained<NSLayoutConstraint>,
    title: Retained<NSTextField>,
    /// Whom the session works for, when it is a work order's.
    badge: Retained<NSTextField>,
    /// How the session is reached where a server runs it, while that is not as it should be.
    link: Retained<NSTextField>,
    /// Reads the session again after its server and the app did not understand each other.
    again: Retained<NSButton>,
    bookmark: Retained<NSButton>,
    focus: Retained<NSButton>,
    /// Opens the list of the session's subagents.
    pub(crate) subagents: Retained<NSButton>,
    /// Opens the list of the session's background processes.
    pub(crate) background: Retained<NSButton>,
    remote: Retained<NSButton>,
    /// Offers the agents the thread can be handed over to.
    hand_over: Retained<NSButton>,
    history: Retained<NSButton>,
    new: Retained<NSButton>,
}

impl Header {
    pub(crate) fn new(mtm: MainThreadMarker, target: &AnyObject) -> Header {
        let title = title(mtm, target);
        let badge = ui::label(mtm, "", &style::small(), &paint::orange());
        badge.setHidden(true);
        let link = ui::label(mtm, "", &style::small(), &paint::text_muted());
        link.setHidden(true);
        let again = ui::button(mtm, t("Erneut versuchen"), target, sel!(ideAgentReadAgain:), 0);
        again.setHidden(true);
        let bookmark = ui::symbol_button(
            mtm,
            "bookmark",
            t("Lesezeichen"),
            ide_ui_common::style::symbol::SMALL,
            target,
            sel!(ideAgentBookmark:),
            0,
        );
        let hand_over = hand_over_button(mtm, target);
        let history = ui::symbol_button(
            mtm,
            "clock.arrow.circlepath",
            t("Frühere Sitzungen"),
            ide_ui_common::style::symbol::SMALL,
            target,
            sel!(ideAgentHistory:),
            0,
        );
        let new = ui::symbol_button(
            mtm,
            "plus.bubble",
            t("Neue Sitzung"),
            ide_ui_common::style::symbol::SMALL,
            target,
            sel!(ideAgentNewSession:),
            0,
        );
        let focus = ui::symbol_button(
            mtm,
            "text.bubble",
            t("Nur die Unterhaltung zeigen"),
            ide_ui_common::style::symbol::SMALL,
            target,
            sel!(ideAgentFocusView:),
            0,
        );
        let subagents = work_button(mtm, target, Part::Subagents);
        let background = work_button(mtm, target, Part::Background);
        let remote = ui::symbol_button(
            mtm,
            "iphone",
            t("Remote Control: auf dem Handy oder auf claude.ai weiterarbeiten"),
            ide_ui_common::style::symbol::SMALL,
            target,
            sel!(ideAgentRemoteControl:),
            0,
        );
        remote.setHidden(true);
        let spacer = ui::spacer(mtm);
        let view = ui::row(
            mtm,
            SPACING,
            &[
                &title,
                &badge,
                &link,
                &again,
                &spacer,
                &remote,
                &subagents,
                &background,
                &focus,
                &bookmark,
                &hand_over,
                &history,
                &new,
            ],
        );
        ui::keep_insets(&view, ui::insets(0.0, TITLE_INSET, 0.0, 12.0));
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        let height = view.heightAnchor().constraintEqualToConstant(HEIGHT);
        height.setActive(true);
        let header = Header {
            view,
            height,
            title,
            badge,
            link,
            again,
            bookmark,
            focus,
            subagents,
            background,
            remote,
            hand_over,
            history,
            new,
        };
        header.text_size_changed();
        header
    }

    /// Shows the title, the badge and every button at the text size the user chose for the agent tab, with the room and
    /// height around them in proportion.
    pub(crate) fn text_size_changed(&self) {
        self.title.setFont(Some(&style::bold(style::chat(style::BODY))));
        self.badge.setFont(Some(&style::chat_small()));
        self.link.setFont(Some(&style::chat_small()));
        ui::size_control(&self.again, objc2_app_kit::NSControlSize::Small);
        for button in [
            &self.remote,
            &self.subagents,
            &self.background,
            &self.focus,
            &self.bookmark,
            &self.hand_over,
            &self.history,
            &self.new,
        ] {
            ui::resize_symbol(button, style::chat(ide_ui_common::style::symbol::SMALL));
        }
        self.view.setSpacing(style::chat(SPACING));
        self.height.setConstant(style::chat(HEIGHT));
    }

    /// Shows where the session stands with `reach`'s Remote Control; hidden where the agent does not offer it.
    pub(crate) fn set_remote(&self, remote: &Remote, reach: Reach) {
        let Some((name, tint)) = model::remote_look(remote) else {
            self.remote.setHidden(true);
            return;
        };
        let interrupted;
        let tip = match remote {
            Remote::Hidden | Remote::Off => match reach {
                Reach::Claude => t("Remote Control: auf dem Handy oder auf claude.ai weiterarbeiten"),
                Reach::Codex => t("Remote Control: auf dem Handy in Codex weiterarbeiten"),
            },
            Remote::Connecting => t("Remote Control verbindet …"),
            Remote::Moving => t("Remote Control übernimmt die Sitzung, sobald der Agent fertig ist"),
            Remote::Connected => match reach {
                Reach::Claude => t("Remote Control ist an: diese Sitzung läuft auch auf dem Handy und auf claude.ai"),
                Reach::Codex => {
                    t("Remote Control ist an: die Codex-Sitzungen dieses Macs laufen auch in Codex auf dem Handy")
                }
            },
            Remote::Failed(why) => {
                interrupted = tf("Remote Control ist unterbrochen: {}", &[why]);
                interrupted.as_str()
            }
        };
        self.remote.setImage(symbol(name, tip).as_deref());
        self.remote.setContentTintColor(Some(&color(tint)));
        self.remote.setToolTip(Some(&ns(tip)));
        self.remote.setHidden(false);
    }

    /// Shows what the list of `part` holds: in the accent colour while something runs, the numbers in the tooltip and
    /// for VoiceOver, unavailable while it is empty; `silent` names an agent that reports no such work.
    pub(crate) fn set_work(&self, part: Part, tally: Tally, silent: Option<&str>) {
        let button = self.work_button(part);
        let (running, ended) = (tally.running.to_string(), tally.ended.to_string());
        let subagents = part == Part::Subagents;
        let look = WorkLook::of(tally, silent.is_some());
        let agent = silent.unwrap_or_default();
        let tip = match look.tip {
            WorkTip::Silent if subagents => tf("{} meldet keine Subagenten", &[agent]),
            WorkTip::Silent => tf("{} meldet keine Hintergrundprozesse", &[agent]),
            WorkTip::NoneYet if subagents => t("Diese Sitzung hat noch keine Subagenten gestartet").to_string(),
            WorkTip::NoneYet => t("Diese Sitzung hat noch keine Hintergrundprozesse gestartet").to_string(),
            WorkTip::Counts if subagents => tf("Subagenten: {} laufend, {} beendet", &[&running, &ended]),
            WorkTip::Counts => tf("Hintergrundprozesse: {} laufend, {} beendet", &[&running, &ended]),
        };
        button.setToolTip(Some(&ns(&tip)));
        ide_ui_common::util::set_label(button, Some(&tip));
        button.setEnabled(look.enabled);
        let tint = if look.accent { Tint::Accent } else { Tint::Secondary };
        button.setContentTintColor(Some(&color(tint)));
    }

    /// The button that opens the list of `part`; the subagents' for the whole overview.
    pub(crate) fn work_button(&self, part: Part) -> &NSButton {
        match part {
            Part::Subagents | Part::All => &self.subagents,
            Part::Background => &self.background,
        }
    }

    pub(crate) fn set_title(&self, title: &str) {
        self.title.setStringValue(&ns(title));
    }

    /// Shows `badge` beside the title, such as "Auftrag CSV-Export · Builder", or none.
    pub(crate) fn set_badge(&self, badge: Option<&str>) {
        self.badge.setStringValue(&ns(badge.unwrap_or_default()));
        self.badge.setHidden(badge.is_none());
    }

    /// Shows how the session is reached, hidden while it is as it should be; red only where the app and the server do
    /// not understand each other.
    pub(crate) fn set_link(&self, link: &crate::Link) {
        self.again.setHidden(!matches!(link, crate::Link::Mismatch(_)));
        let Some((words, tip, error)) = link_look(link) else {
            self.link.setHidden(true);
            return;
        };
        let tint = if error { paint::red() } else { paint::text_muted() };
        self.link.setStringValue(&ns(words));
        self.link.setTextColor(Some(&tint));
        self.link.setToolTip(Some(&ns(&tip)));
        self.link.setHidden(false);
    }

    pub(crate) fn set_focus_view(&self, on: bool) {
        let (name, tint) = model::toggled("text.bubble", "text.bubble.fill", on);
        self.focus
            .setImage(symbol(name, t("Nur die Unterhaltung zeigen")).as_deref());
        self.focus.setContentTintColor(Some(&color(tint)));
        self.focus.setState(if on {
            objc2_app_kit::NSControlStateValueOn
        } else {
            objc2_app_kit::NSControlStateValueOff
        });
    }

    /// Shows whether the thread can be handed over to another agent; `None` where it never can.
    pub(crate) fn set_hand_over(&self, offered: Option<bool>) {
        self.hand_over.setHidden(offered.is_none());
        self.hand_over.setEnabled(offered == Some(true));
    }

    pub(crate) fn set_bookmarked(&self, on: bool) {
        let (name, tint) = model::toggled("bookmark", "bookmark.fill", on);
        self.bookmark.setImage(symbol(name, t("Lesezeichen")).as_deref());
        self.bookmark.setContentTintColor(Some(&color(tint)));
    }
}

fn color(tint: Tint) -> Retained<NSColor> {
    match tint {
        Tint::Secondary => paint::text_muted(),
        Tint::Accent => paint::accent(),
        Tint::Warning => paint::orange(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Link;

    #[test]
    fn the_head_shows_a_link_only_while_it_is_not_as_it_should_be_and_red_only_for_a_mismatch() {
        assert!(link_look(&Link::Here).is_none());
        for link in [Link::Reconnecting, Link::Lost, Link::Missing, Link::Fallback] {
            let (words, tip, error) = link_look(&link).unwrap_or_else(|| panic!("{link:?} shows"));
            assert!(!words.is_empty() && !tip.is_empty() && !error, "{link:?}");
        }
        let why = ide_core::explain::Explained("other protocol".into());
        let (_, tip, error) = link_look(&Link::Mismatch(why)).unwrap_or_else(|| panic!("a mismatch shows"));
        assert!(error && tip == "other protocol");
    }
}
