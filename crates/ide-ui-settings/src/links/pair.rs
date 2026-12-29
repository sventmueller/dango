//! The box of two connected servers: how they stand, then for each direction its rights with their projects and what was
//! seen last.

use ide_peering::wire::{Contact, Right};
use ide_ui_common::style::{self, space, symbol};
use ide_ui_common::util::{hide_from_voiceover, set_label, symbol_at};
use ide_ui_common::{build, paint};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSFont, NSImageView, NSView};
use splat_i18n::{t, tf};

use super::{Act, Asked, LinksSection};
use crate::form::{self, Row};
use crate::model::links::{Pair, RIGHTS, Side, contact_words, right_words, state_lines};
use crate::model::named;
use crate::server_network::day_and_time;

/// How far the projects of a right stand in from it.
const INDENT: f64 = space::SECTION;

impl LinksSection {
    /// The box of `pair` under its heading, and the button that parts the two, set apart from it.
    pub(super) fn pair_views(&self, pair: &Pair, opened: &[(Asked, Right)]) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let (contact, seen) = pair.contact();
        let words = contact_words(contact, seen, &day_and_time);
        let mut rows = vec![Row::new(mtm, t("Kontakt"), &form::value(mtm, &words)).before(&sign(mtm, contact, &words))];
        for side in [1, 0] {
            let asked = Asked { pair: pair.id(), side };
            rows.extend(self.direction(&asked, &pair.sides[1 - side], &pair.sides[side], opened));
        }
        let [one, other] = &pair.sides;
        let part = build::button(mtm, t("Trennen …"), self, sel!(ideLinksPart:));
        set_label(&part, Some(&named::part_label(&one.named(), &other.named())));
        self.hold(Act::Part(pair.id()), &part);
        vec![
            form::heading(mtm, &pair.title()),
            form::grid(mtm, &rows),
            form::trailing(mtm, &part),
        ]
    }

    /// What `asker` may do at `asked`, which decides about it.
    fn direction(&self, to: &Asked, asker: &Side, asked: &Side, opened: &[(Asked, Right)]) -> Vec<Row> {
        let mtm = self.mtm();
        let names: [&str; 2] = [&asker.name, &asked.name];
        let at = asked.named();
        let explanation = if asked.is_ours() {
            named::may_do(&asker.named(), &at)
        } else if asked.place.is_some() {
            at.say(t("Dieser Mac hat die Verbindung getrennt."), |name| {
                tf("{} hat die Verbindung getrennt.", &[name])
            })
        } else {
            tf(
                "Hier nicht zu ändern: Die App ist bei {} nicht angemeldet.",
                &[&asked.name],
            )
        };
        let head = Row::new(mtm, &names.join(" → "), &NSView::new(mtm)).detail(mtm, &explanation);
        if let Some(caption) = head.caption() {
            caption.setFont(Some(&NSFont::boldSystemFontOfSize(style::BODY)));
        }
        let mut rows = vec![head];
        if asked.is_ours() {
            for right in RIGHTS {
                let is_open = opened.contains(&(to.clone(), right.clone()));
                rows.extend(self.right(to, (asker, asked), &right, is_open));
            }
        }
        if let Some(state) = asker.saw() {
            let lines = state_lines(state).join("\n");
            let time = form::value(mtm, &day_and_time(state.at));
            rows.push(
                Row::new(
                    mtm,
                    &at.say(t("Stand von diesem Mac"), |name| tf("Stand von {}", &[name])),
                    &time,
                )
                .detail(mtm, &lines),
            );
        }
        rows
    }

    /// The switch of `right` and under it those of the projects it holds for.
    fn right(&self, to: &Asked, (asker, asked): (&Side, &Side), right: &Right, is_open: bool) -> Vec<Row> {
        let mtm = self.mtm();
        // Without the direction the switches of a box all sound the same.
        let way = format!("{} → {}", asker.name, asked.name);
        let (name, explanation) = right_words(right);
        let withheld = asked.withholds(right);
        let is_offered = withheld.is_none();
        let is_on = is_offered && (is_open || asked.allows_any(right));
        let switch = form::switch(mtm, self, sel!(ideLinksSwitch:), is_on);
        switch.setEnabled(is_offered);
        set_label(&switch, Some(&format!("{name}, {way}")));
        self.hold(Act::Right(to.clone(), right.clone()), &switch);
        let explanation = match &withheld {
            None => explanation.to_owned(),
            Some(why) => format!("{explanation} {why}"),
        };
        let mut rows = vec![Row::new(mtm, name, &switch).detail(mtm, &explanation)];
        if !is_on {
            return rows;
        }
        if asked.projects.is_empty() {
            let none = named::no_project(&asked.named());
            rows.push(Row::under(&form::note_field(mtm, &none, form::TEXT)));
        } else if !asked.allows_any(right) {
            let none = t("Wähle mindestens ein Projekt aus.");
            rows.push(Row::under(&form::note_field(mtm, none, form::TEXT)));
        }
        for project in asked.projects_for(right) {
            let switch = form::switch(mtm, self, sel!(ideLinksSwitch:), asked.allows(&project.project, right));
            set_label(&switch, Some(&format!("{}, {name}, {way}", project.name)));
            let act = Act::Project(to.clone(), right.clone(), project.project.clone());
            self.hold(act, &switch);
            let indent = NSView::new(mtm);
            build::fixed_width(&indent, INDENT);
            rows.push(Row::new(mtm, &project.name, &switch).before(&indent));
        }
        rows
    }
}

/// The symbol of `contact`, whose words stand beside it. An absent server is no error, so nothing here is red.
fn sign(mtm: MainThreadMarker, contact: Contact, words: &str) -> Retained<NSImageView> {
    let (name, colour) = match contact {
        Contact::Connected => ("checkmark.circle.fill", paint::green()),
        Contact::Away | Contact::Unknown => ("moon.zzz", paint::icon_muted()),
        Contact::Ended | Contact::Outdated | Contact::Lapsed => ("exclamationmark.triangle.fill", paint::orange()),
    };
    let image = NSImageView::new(mtm);
    image.setImage(symbol_at(name, words, symbol::LARGE).as_deref());
    image.setContentTintColor(Some(&colour));
    hide_from_voiceover(&image);
    image
}
