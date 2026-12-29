//! What a single agent's draft reads from connected services (docs/phase-42.md, E617): its row in the side column with
//! the choice, who gets what is read and what keeps it back, and the sheet that changes the choice.

use std::cell::{Cell, RefCell};

use ide_core::explain::Explained;
use ide_factory::options::Flow;
use ide_factory::services::OrderServices;
use ide_ui_common::style::space;
use ide_ui_common::util::{ns, set_label};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSGridRow, NSTextField, NSView};
use splat_i18n::t;

use super::DraftTab;
use super::services_sheet::ServicesSheet;
use crate::host::host;
use crate::model::draft::{Draft, DraftContext};
use crate::project::form::Form;
use crate::services::Offer;
use crate::ui;

/// What the tab knows of the server's services.
#[derive(Default)]
pub(super) struct Known {
    /// What the server offers, or why nothing; none until it answered.
    offer: RefCell<Option<Result<Offer, Explained>>>,
    asked: Cell<bool>,
    /// Whether the sheet opens once the answer is here.
    opens: Cell<bool>,
    sheet: RefCell<Option<Retained<ServicesSheet>>>,
}

/// The row of the side column.
pub(super) struct ServicesRow {
    row: Retained<NSGridRow>,
    pub(super) summary: Retained<NSTextField>,
    pub(super) choose: Retained<NSButton>,
}

impl ServicesRow {
    pub(super) fn new(mtm: MainThreadMarker, me: &AnyObject, form: &Form, width: f64) -> ServicesRow {
        let summary = ui::note(mtm, "", width);
        let choose = ui::button(mtm, t("Auswählen …"), me, sel!(ideFactoryDraftServices:), 0);
        let column = ui::column(mtm, space::S);
        for view in [&*summary as &NSView, &choose] {
            column.addArrangedSubview(view);
        }
        form.row(t("Dienste"), &column);
        let row = form.grid.rowAtIndex(form.grid.numberOfRows() - 1);
        row.setHidden(true);
        ServicesRow { row, summary, choose }
    }

    /// Shows `words` of the choice, which there is one of where `chosen`; `asks` while the server is asked.
    fn show(&self, words: &str, chosen: bool, asks: bool) {
        self.row.setHidden(false);
        self.summary.setStringValue(&ns(words));
        let verb = if chosen { t("Ändern …") } else { t("Auswählen …") };
        self.choose.setTitle(&ns(verb));
        set_label(&self.choose, Some(&format!("{verb}, {}", t("Verbundene Dienste"))));
        self.choose.setEnabled(!asks);
    }

    pub(super) fn hide(&self) {
        self.row.setHidden(true);
    }

    #[cfg(feature = "selftest")]
    pub(super) fn is_shown(&self) -> bool {
        !self.row.isHidden()
    }
}

/// What the row says of `services` with what the server offers, `None` until it answered.
fn summary(services: Option<&OrderServices>, offer: Option<&Result<Offer, Explained>>) -> String {
    match (services, offer) {
        (_, Some(Err(why))) => why.0.clone(),
        (None, _) => t("Keine. Wähle aus, was der Agent während des Auftrags lesen darf.").to_owned(),
        (Some(_), None) => t("Lädt …").to_owned(),
        (Some(services), Some(Ok(offer))) => {
            let mut lines = offer.lines(services);
            lines.push(offer.worker(services));
            lines.push(t("Mit „Starten“ bestätigst du diese Auswahl.").to_owned());
            lines.join("\n")
        }
    }
}

/// Whether `draft` can have services under `cx`: a single agent's whose text is the user's own.
fn can_read(draft: &Draft, cx: &DraftContext) -> bool {
    draft.flow(cx) == Flow::Single && draft.issue().is_none()
}

impl DraftTab {
    /// Shows the row where the draft can have services, and asks the server once what there is to choose from.
    pub(super) fn show_services(&self, draft: &Draft, cx: &DraftContext) {
        let row = &self.ui().side.services;
        if !can_read(draft, cx) {
            return row.hide();
        }
        let known = &self.ivars().services;
        if draft.services().is_some() && known.offer.borrow().is_none() {
            self.ask_offer();
        }
        let offer = known.offer.borrow();
        let words = summary(draft.services(), offer.as_ref());
        row.show(&words, draft.services().is_some(), known.asked.get());
    }

    /// What keeps the services of `draft` from being read, as far as the server said; `None` without any.
    pub(super) fn services_problem(&self, draft: &Draft, cx: &DraftContext) -> Option<String> {
        let services = draft.services_for(cx)?;
        match self.ivars().services.offer.borrow().as_ref()? {
            Ok(offer) => offer.problem(services),
            Err(why) => Some(why.0.clone()),
        }
    }

    fn ask_offer(&self) {
        if self.ivars().services.asked.replace(true) {
            return;
        }
        let me = Weak::from(self);
        // Never answered within the call, as the draft is borrowed while the row shows.
        ide_ui_common::util::later_in_modal_too(objc2::MainThreadOnly::mtm(self), move || {
            let Some(tab) = me.load() else { return };
            let then = move |offer: Result<Offer, Explained>| {
                if let Some(tab) = me.load() {
                    tab.offer_came(offer);
                }
            };
            host().offer(tab.window_of().id(), tab.root(), Box::new(then));
        });
    }

    pub(super) fn offer_came(&self, offer: Result<Offer, Explained>) {
        let known = &self.ivars().services;
        known.asked.set(false);
        *known.offer.borrow_mut() = Some(offer);
        self.show_state();
        if known.opens.take() {
            self.open_services();
        }
    }

    /// Asks the server anew and opens the sheet with its answer.
    pub(super) fn choose_services(&self) {
        self.ivars().services.opens.set(true);
        self.ask_offer();
        self.show_state();
    }

    fn open_services(&self) {
        let known = &self.ivars().services;
        let window = self.window().filter(|window| window.attachedSheet().is_none());
        let (Some(window), Some(Ok(offer))) = (window, known.offer.borrow().clone()) else {
            return;
        };
        let chosen = self.ivars().draft.borrow().services().cloned();
        let sheet = ServicesSheet::new(self, offer, chosen);
        window.beginSheet_completionHandler(sheet.window(), None);
        *known.sheet.borrow_mut() = Some(sheet);
    }

    /// The sheet is through; `chosen` is what the draft reads from now on, and none where the user gave the sheet up.
    pub(super) fn services_ended(&self, chosen: Option<OrderServices>) {
        self.ivars().services.sheet.borrow_mut().take();
        if let Some(chosen) = chosen {
            self.ivars().draft.borrow_mut().set_services(Some(chosen));
            self.changed();
        }
    }

    #[cfg(feature = "selftest")]
    pub(super) fn opens_services(&self) {
        self.ivars().services.opens.set(true);
    }

    #[cfg(feature = "selftest")]
    pub(super) fn services_sheet(&self) -> Option<Retained<ServicesSheet>> {
        self.ivars().services.sheet.borrow().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_single_agents_order_of_the_users_own_text_offers_services() {
        use ide_factory::intake::IssueOrigin;
        let cx = DraftContext::default();
        let mut draft = Draft::new("d1", 1);
        draft.set_flow(Flow::Direct);
        assert!(!can_read(&draft, &cx));
        draft.set_flow(Flow::Single);
        assert!(can_read(&draft, &cx));
        let origin = IssueOrigin::freeze("https://x/issues/4", 4, None, "Text.");
        let mut foreign = Draft::prefilled("d2", 1, &crate::model::draft::Prefill::new("Bug", origin));
        foreign.set_flow(Flow::Single);
        assert!(!can_read(&foreign, &cx));
    }

    #[test]
    fn the_row_says_what_starting_agrees_to_and_why_nothing_can_be_chosen() {
        let services = OrderServices::default();
        let offer = Ok(Offer::default());
        let agreed = summary(Some(&services), Some(&offer));
        assert!(agreed.ends_with(t("Mit „Starten“ bestätigst du diese Auswahl.")));
        assert_eq!(summary(Some(&services), None), t("Lädt …"));
        assert_eq!(summary(None, Some(&Err(Explained("too old".into())))), "too old");
    }
}
