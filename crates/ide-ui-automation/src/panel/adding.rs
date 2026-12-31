//! How the panel begins a new automation, with nothing or with a template, and switches one on.

use ide_automations::wire::Call;
use ide_ui_common::style;
use ide_ui_common::util::{item, set_target};
use objc2::rc::Weak;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSButton, NSMenu};
use objc2_foundation::NSPoint;
use splat_i18n::t;

use super::AutomationPanel;
use crate::draft::Draft;
use crate::host::{Place, new_id, no_services};
use crate::switch::{self, Chosen};
use crate::template_sheet::TemplateSheet;

impl AutomationPanel {
    /// Where a new automation goes; says why there is no such place where there is none.
    pub(super) fn place_to_add(&self) -> Option<Place> {
        let place = self.place().filter(|_| self.ivars().listed.borrow().is_some());
        if place.is_none() {
            let why = self.ivars().problem.borrow().clone();
            self.tell(
                t("Hier lässt sich noch keine Automation anlegen"),
                why.as_deref().unwrap_or(t("Der Server ist nicht erreichbar.")),
            );
        }
        place
    }

    /// Lets the user begin a new automation with nothing or with a template.
    pub(super) fn offer_ways(&self, button: &NSButton) {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        for (title, action) in [
            (t("Neue Automation"), sel!(ideAutomationAdd:)),
            (t("Neue Automation aus Vorlage …"), sel!(ideAutomationTemplate:)),
        ] {
            let entry = item(mtm, title, Some(action), "");
            set_target(&entry, self);
            menu.addItem(&entry);
        }
        let under = NSPoint::new(0.0, button.bounds().size.height + style::space::XS);
        menu.popUpMenuPositioningItem_atLocation_inView(None, under, Some(button));
    }

    /// Lets the user choose a template and opens the tab it fills in.
    pub(crate) fn add_from_template(&self) {
        let Some(place) = self.place_to_add() else { return };
        let why = (self.ivars().listed.borrow().as_ref()).and_then(|listed| no_services(&place, listed));
        if let Some(why) = why {
            return self.tell(t("Vorlagen brauchen verbundene Dienste"), &why);
        }
        let window = self
            .ivars()
            .window
            .window()
            .filter(|window| window.attachedSheet().is_none());
        let Some(window) = window else { return };
        let me = Weak::from(self);
        let workspace = place.workspace.clone();
        let sheet = TemplateSheet::begin(&window, place, move |template| {
            let Some(me) = me.load() else { return };
            me.ivars().template.take();
            let soon = ide_core::clock::now_ms() / 1000 + 60 * 60;
            let agent = me.first_agent();
            let draft =
                template.and_then(|template| Draft::from_template(template, (new_id(), workspace), agent, soon));
            if let Some(draft) = draft {
                crate::tab::add_filled(&me.ivars().tabs, me.ivars().window, draft);
            }
        });
        *self.ivars().template.borrow_mut() = Some(sheet);
    }

    /// The agent a new prompt goes to until the user picks one.
    fn first_agent(&self) -> String {
        let listed = self.ivars().listed.borrow();
        let first = listed.as_ref().and_then(|listed| listed.agents.first());
        first.map_or_else(|| "claude".to_owned(), |agent| agent.id.clone())
    }

    /// Switches the automation `id`, on without a trial only after a question.
    pub(super) fn turn(&self, id: String, on: bool) {
        let (Some(entry), Some(place)) = (self.entry(&id), self.place()) else {
            return;
        };
        let me = Weak::from(self);
        switch::ask(self.ivars().window, &place, &entry.automation, on, move |chosen| {
            let Some(me) = me.load() else { return };
            match chosen {
                Chosen::Switch => return me.change(Call::Switch { id, on }),
                Chosen::Trial => me.change(Call::Run {
                    id,
                    once: new_id(),
                    dry: true,
                }),
                Chosen::Nothing => {}
            }
            // The switch turned with the click.
            me.reload(me.views().and_then(|views| me.subject_at(views.table.selectedRow())));
        });
    }
}
