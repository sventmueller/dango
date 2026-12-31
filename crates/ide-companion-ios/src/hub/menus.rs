//! What a swipe over a row of the hub and a long press on it offer, and the switch between several hubs.

use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::NSArray;
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIAction, UIBarButtonItem, UIColor, UIContextualAction, UIImage, UIMenu, UIMenuElement,
    UIMenuElementState, UIPasteboard,
};
use splat_i18n::t;

use super::HubController;
use crate::appearance::ns;
use crate::hub_model::pages::Area;
use crate::hub_model::rows::{Going, Row, To};
use crate::{hub_link, screen, voice};

impl HubController {
    pub(super) fn swipes_of(&self, row: &Row) -> Vec<Retained<UIContextualAction>> {
        let mtm = self.mtm();
        let weak = Weak::from(self);
        match row {
            Row::Going { id, text, going } if *going != Going::Sending => {
                let (id, text) = (id.clone(), text.clone());
                let colour = UIColor::systemOrangeColor();
                vec![screen::swipe(
                    mtm,
                    t("Zurücknehmen"),
                    "arrow.uturn.backward",
                    &colour,
                    move || {
                        if let Some(this) = weak.load() {
                            this.take_back(&id, &text);
                        }
                    },
                )]
            }
            Row::Card(card) if self.may_reword(card) => {
                let card = card.clone();
                let colour = UIColor::systemBlueColor();
                vec![screen::swipe(mtm, t("Bearbeiten"), "pencil", &colour, move || {
                    if let Some(this) = weak.load() {
                        this.reword(&card);
                    }
                })]
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn menu_of(&self, row: &Row) -> Vec<Retained<UIAction>> {
        let mtm = self.mtm();
        let item = |title: &str, symbol: &str, f: Box<dyn Fn(&Self)>| {
            let weak = Weak::from(self);
            screen::action(mtm, title, Some(symbol), move || {
                if let Some(this) = weak.load() {
                    f(&this);
                }
            })
        };
        let copy = |text: &str| {
            let text = text.to_owned();
            let put = move |_: &Self| {
                // SAFETY: the pasteboard is used on the main thread, where the menu runs its actions.
                unsafe { UIPasteboard::generalPasteboard().setString(Some(&ns(&text))) };
            };
            item(t("Kopieren"), "doc.on.doc", Box::new(put))
        };
        match row {
            Row::Text { text, .. } | Row::Small { text, .. } => vec![copy(text)],
            Row::Card(card) => {
                let mut items = vec![copy(&card.text)];
                if self.may_reword(card) {
                    let card = card.clone();
                    items.push(item(
                        t("Bearbeiten"),
                        "pencil",
                        Box::new(move |this| this.reword(&card)),
                    ));
                }
                items
            }
            Row::Lead { title, to, .. } => {
                let mut items = vec![copy(title)];
                if !matches!(to, To::Told(_)) {
                    let to = to.clone();
                    let open = Box::new(move |this: &Self| this.lead(&to));
                    items.insert(0, item(t("Öffnen"), "arrow.up.forward.app", open));
                }
                items
            }
            Row::Going { id, text, going } => {
                let mut items = vec![copy(text)];
                let (id, text) = (id.clone(), text.clone());
                if matches!(going, Going::Refused(_)) {
                    let (id, text) = (id.clone(), text.clone());
                    let again = move |this: &Self| this.say(Some(id.clone()), text.clone());
                    items.push(item(t("Erneut senden"), "arrow.clockwise", Box::new(again)));
                }
                if *going != Going::Sending {
                    let back = move |this: &Self| this.take_back(&id, &text);
                    items.push(item(t("Zurücknehmen"), "arrow.uturn.backward", Box::new(back)));
                }
                items
            }
            Row::Stale(_)
            | Row::NothingWaits
            | Row::NothingRuns
            | Row::File { .. }
            | Row::All(_)
            | Row::Earlier
            | Row::Works
            | Row::Marked(_)
            | Row::Silence => Vec::new(),
        }
    }
}

/// The button with the pages beside the conversation, which `open` shows.
pub(super) fn areas(hub: &HubController) -> Retained<UIBarButtonItem> {
    let mtm = hub.mtm();
    let choices = Area::ALL.map(|area| {
        let weak = Weak::from(hub);
        let choice = screen::action(mtm, area.title(), Some(area.symbol()), move || {
            if let Some(hub) = weak.load() {
                hub.show_area(area, None, true);
            }
        });
        Retained::into_super(choice)
    });
    pull_down(mtm, t("Bereiche der Zentrale"), "ellipsis", &choices)
}

/// A bar button that opens a menu of `choices`.
fn pull_down(
    mtm: MainThreadMarker,
    title: &str,
    symbol: &str,
    choices: &[Retained<UIMenuElement>],
) -> Retained<UIBarButtonItem> {
    let menu = UIMenu::menuWithTitle_children(&ns(""), &NSArray::from_retained_slice(choices), mtm);
    let item = screen::bar_item(mtm, title, Some(symbol), false, || {});
    item.setPrimaryAction(None);
    item.setImage(UIImage::systemImageNamed(&ns(symbol)).as_deref());
    item.setMenu(Some(&menu));
    item.setAccessibilityLabel(Some(&ns(title)), mtm);
    item
}

/// The button that switches between the hubs of `servers`, `shown` checked.
pub(super) fn servers(mtm: MainThreadMarker, shown: &str, servers: &[(String, String)]) -> Retained<UIBarButtonItem> {
    let choices = servers.iter().map(|(prefix, name)| {
        let to = prefix.clone();
        let choice = screen::action(mtm, name, None, move || {
            voice::leave_hub(mtm);
            hub_link::choose(mtm, &to);
        });
        if prefix == shown {
            choice.setState(UIMenuElementState::On);
        }
        Retained::into_super(choice)
    });
    let choices: Vec<Retained<UIMenuElement>> = choices.collect();
    pull_down(mtm, t("Server wählen"), "desktopcomputer", &choices)
}
