//! The part of an automation's tab for connected services: the sources, the steps after the run and the server's model,
//! each set up in a sheet, and the user's agreement to an automation somebody else made or changed.

use std::cell::RefCell;

use ide_automations::templates::{Place, Template};
use ide_automations::{MOST_USES, Source, Step};
use ide_connectors::address;
use ide_connectors::wire::ActionView;
use ide_core::explain::Explained;
use ide_ui_common::style::{space, symbol};
use ide_ui_common::util::{hide_from_voiceover, item, ns, set_label, symbol_at, symbol_button};
use ide_ui_common::{build, paint};
use ide_ui_settings::form::{self as page, Row};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_app_kit::{NSButton, NSColor, NSImageView, NSPopUpButton, NSStackView, NSTextField, NSView};
use splat_i18n::{t, tf};

use super::AutomationTab;
use super::form::show_full;
use super::use_sheet::{Setting, UseSheet};
use crate::draft::{Draft, Kind, Templated};
use crate::host::{host, read_services};
use crate::model::waits;
use crate::needs::{spares, suits};
use crate::services::{
    Notice, Purpose, Reading, Services, Use, beforehand_words, fits, fits_words, limited_agents, limited_name,
};

/// The width of the menu of models beside its button.
const MENU: f64 = 190.0;

/// The width of the symbols before the rows' titles, whatever symbol it is.
const SYMBOL: f64 = 28.0;

/// What the lists were drawn from, so the same again leaves the buttons as they are.
type Drawn = (
    Vec<Source>,
    Vec<Step>,
    Option<Services>,
    Option<String>,
    Reading,
    Vec<usize>,
);

pub(super) struct ServicesForm {
    pub(super) agent: Retained<NSPopUpButton>,
    agents: Vec<Option<String>>,
    /// What the chosen agent means for the sources and the model.
    agent_note: Option<Retained<NSTextField>>,
    pub(super) model: Retained<NSPopUpButton>,
    model_line: Retained<NSView>,
    /// Who gets what the agent reads.
    goes_to: Retained<NSTextField>,
    /// The ids and titles in the menu of models.
    models: RefCell<Vec<(String, String)>>,
    pub(super) column: Retained<NSStackView>,
    pub(super) error: Retained<NSTextField>,
    drawn: RefCell<Option<Drawn>>,
}

impl Purpose {
    fn of(tag: isize) -> (Purpose, usize) {
        let purpose = if tag % 2 == 0 { Purpose::Source } else { Purpose::Step };
        (purpose, usize::try_from(tag / 2).unwrap_or(0))
    }

    /// The tag of the buttons of the use at `place`.
    fn tag(self, place: usize) -> isize {
        isize::try_from(place).unwrap_or(0) * 2 + isize::from(self == Purpose::Step)
    }
}

/// `name` in `colour` before the text that says the same.
pub(super) fn state_symbol(mtm: MainThreadMarker, name: &str, colour: &NSColor) -> Retained<NSImageView> {
    let image = NSImageView::new(mtm);
    image.setImage(symbol_at(name, "", symbol::LARGE).as_deref());
    image.setContentTintColor(Some(colour));
    hide_from_voiceover(&image);
    build::fixed_width(&image, SYMBOL);
    image
}

impl ServicesForm {
    /// The form with the rows of its agent and its model.
    pub(super) fn new(tab: &AutomationTab, draft: &Draft) -> (ServicesForm, [Row; 3]) {
        let mtm = tab.mtm();
        let choice = (tab as &AnyObject, sel!(ideAutomationChoice:));
        let agents = limited_agents(draft.limited.as_deref());
        let agent = page::popup(
            mtm,
            choice,
            agents.iter().map(|agent| limited_name(agent.as_deref())),
            agents.iter().position(|agent| *agent == draft.limited).unwrap_or(0),
        );
        let agent_row = Row::new(mtm, t("Agent"), &agent).detail(mtm, beforehand_words());
        let model = page::popup(mtm, choice, [""; 0], 0);
        build::fixed_width(&model, MENU);
        let set_up = build::push_button(mtm, t("Einrichten …"), tab, sel!(ideAutomationServices:));
        set_label(&set_up, Some(t("Modelle des Servers einrichten")));
        let model_line = page::line(mtm, &[&model, &set_up]);
        let row = Row::group(mtm, t("Modell"), &model_line, &model);
        let goes_to = page::note_field(mtm, "", page::TEXT);
        let under = Row::under(&goes_to);
        let form = ServicesForm {
            agent,
            agents,
            agent_note: agent_row.detail_field().map(Message::retain),
            model,
            model_line,
            goes_to,
            models: RefCell::default(),
            column: page::sections(mtm),
            error: page::problem(mtm),
            drawn: RefCell::default(),
        };
        (form, [agent_row, row, under])
    }

    pub(super) fn take_in(&self, draft: &mut Draft) {
        let agent = usize::try_from(self.agent.indexOfSelectedItem()).ok();
        if let Some(agent) = agent.and_then(|place| self.agents.get(place)) {
            draft.limited.clone_from(agent);
        }
        let place = usize::try_from(self.model.indexOfSelectedItem()).ok();
        let picked = place.and_then(|place| self.models.borrow().get(place).map(|(id, _)| id.clone()));
        if let Some(id) = picked.filter(|_| draft.kind == Kind::Connected) {
            draft.model = id;
        }
    }

    /// Shows the lists where `draft` can use services that are `there`, and the model where it needs one.
    pub(super) fn show(&self, draft: &Draft, there: bool) {
        let has_model = draft.kind == Kind::Connected;
        page::show(&self.agent, has_model);
        page::show(&self.model_line, has_model);
        show_full(&self.column, draft.kind.has_services() && there);
    }

    /// Fills the menu and the lists with what `draft` uses of `services`, which are none until the server answered.
    fn fill(&self, tab: &AutomationTab, draft: &Draft, services: Option<&Services>, problem: Option<&str>) {
        self.fill_models(draft, services);
        self.mark_agents(draft, services);
        let now = (
            draft.sources.clone(),
            draft.steps.clone(),
            services.cloned(),
            problem.map(str::to_owned),
            Reading::of(draft),
            draft.templated.as_ref().map(Templated::open).unwrap_or_default(),
        );
        if self.drawn.borrow().as_ref() == Some(&now) {
            return;
        }
        *self.drawn.borrow_mut() = Some(now);
        for old in self.column.arrangedSubviews().iter() {
            old.removeFromSuperview();
        }
        let views = self.lists(tab, draft, services, problem);
        let inner = super::section_stack(tab.mtm(), &views);
        ide_ui_common::scale::follow(&inner);
        build::add_full_width(&self.column, &inner);
    }

    /// Greys out the agents that do not work with the chosen model, and says what the chosen one means.
    fn mark_agents(&self, draft: &Draft, services: Option<&Services>) {
        let model = services.and_then(|services| services.model(&draft.model));
        self.agent.setAutoenablesItems(false);
        for (place, agent) in (0..).zip(&self.agents) {
            let agent = agent.as_deref();
            let can = model.is_none_or(|model| fits(agent, model));
            if let Some(entry) = self.agent.itemAtIndex(place) {
                entry.setEnabled(can);
                let why = fits_words(agent).filter(|_| !can);
                entry.setToolTip(why.as_deref().map(ns).as_deref());
            }
        }
        let Some(note) = &self.agent_note else { return };
        let agent = draft.limited.as_deref();
        let is_unfit = model.is_some_and(|model| !fits(agent, model));
        let words = match (agent, fits_words(agent).filter(|_| is_unfit)) {
            (_, Some(why)) => why,
            _ => beforehand_words().to_owned(),
        };
        note.setStringValue(&ns(&words));
        note.setHidden(agent.is_none());
    }

    fn fill_models(&self, draft: &Draft, services: Option<&Services>) {
        let known = services.map(|services| services.models.as_slice()).unwrap_or_default();
        let mut models: Vec<(String, String)> = (known.iter())
            .map(|model| (model.id.clone(), format!("{} · {}", model.name, model.model)))
            .collect();
        if !models.iter().any(|(id, _)| *id == draft.model) {
            let title = match services {
                None => t("Lädt …"),
                Some(_) if !draft.model.is_empty() => t("Nicht mehr eingerichtet"),
                Some(_) if known.is_empty() => t("Kein Modell eingerichtet"),
                Some(_) => t("Modell wählen"),
            };
            models.insert(0, (draft.model.clone(), title.to_owned()));
        }
        let chosen = models.iter().position(|(id, _)| *id == draft.model).unwrap_or(0);
        if *self.models.borrow() != models {
            self.model.removeAllItems();
            if let Some(menu) = self.model.menu() {
                for (_, title) in &models {
                    // Straight into the menu, as the button drops a title it has already.
                    menu.addItem(&item(self.model.mtm(), title, None, ""));
                }
            }
            *self.models.borrow_mut() = models;
        }
        page::choose(&self.model, chosen);
        let words = match services.and_then(|services| services.model(&draft.model)) {
            Some(model) => tf(
                "Was der Agent liest, geht an {}. Seine Antworten können falsch sein.",
                &[address::host_of(&model.address)],
            ),
            None => t("Was der Agent liest, geht an den Anbieter des Modells.").to_owned(),
        };
        self.goes_to.setStringValue(&ns(&words));
    }

    fn lists(
        &self,
        tab: &AutomationTab,
        draft: &Draft,
        services: Option<&Services>,
        problem: Option<&str>,
    ) -> Vec<Retained<NSView>> {
        let mtm = tab.mtm();
        let mut views = Vec::new();
        if let Some(why) = problem {
            let said = page::problem(mtm);
            said.setStringValue(&ns(why));
            said.setHidden(false);
            views.push(said.into_super().into_super());
        }
        let nothing = services.is_some_and(|services| services.connections.is_empty());
        for (purpose, uses) in [
            (
                Purpose::Source,
                draft.sources.iter().map(Use::from).collect::<Vec<Use>>(),
            ),
            (Purpose::Step, draft.steps.iter().map(Use::from).collect()),
        ] {
            let (title, about, add) = match purpose {
                Purpose::Source => (
                    t("Quellen"),
                    if Reading::of(draft) == Reading::Session {
                        t(
                            "Was der Agent ohne Rückfrage lesen darf. Alles andere aus den Konnektoren fragt er dich, und was du ihm dabei immer erlaubst, fragt er nicht wieder.",
                        )
                    } else {
                        t("Was der Agent während des Laufs lesen darf.")
                    },
                    t("Quelle hinzufügen …"),
                ),
                Purpose::Step => (
                    t("Schritte nach dem Lauf"),
                    t("Wohin der Server das Ergebnis schickt. Der Agent schreibt nur den Text."),
                    t("Schritt hinzufügen …"),
                ),
            };
            views.push(page::heading(mtm, title));
            views.push(page::note(mtm, about));
            let rows = uses.iter().enumerate();
            let rows: Vec<Row> = rows
                .map(|(place, used)| row(tab, (purpose, place), used, services, Reading::of(draft)))
                .collect();
            let open = draft.templated.iter().filter(|_| purpose == Purpose::Source);
            let open = open.flat_map(|templated| {
                let places = templated.open().into_iter();
                places.filter_map(|at| place_row(tab, templated.template, at, services.is_some() && !nothing))
            });
            let rows: Vec<Row> = rows.into_iter().chain(open).collect();
            if !rows.is_empty() {
                views.push(page::flexible_grid(mtm, &rows));
            }
            if !nothing {
                let add = build::push_button(mtm, add, tab, sel!(ideAutomationUseAdd:));
                add.setTag(purpose.tag(0));
                add.setEnabled(services.is_some() && uses.len() < MOST_USES);
                views.push(leading(mtm, &add));
            }
        }
        if nothing {
            views.push(page::note(mtm, t("Auf diesem Server ist noch kein Dienst verbunden.")));
            let connect = build::push_button(mtm, t("Dienst verbinden …"), tab, sel!(ideAutomationServices:));
            views.push(leading(mtm, &connect));
        }
        views
    }
}

/// `button` at the leading edge of a line of its own, as a section's views are as wide as the section.
fn leading(mtm: MainThreadMarker, button: &NSButton) -> Retained<NSView> {
    build::row(mtm, space::M, &[button, &build::spacer(mtm)]).into_super()
}

/// The row of a place of the template at `at` that has no source yet.
fn place_row(tab: &AutomationTab, template: &Template, at: usize, can: bool) -> Option<Row> {
    let place = template.places.get(at)?;
    let mtm = tab.mtm();
    let choose = build::push_button(mtm, t("Auswählen …"), tab, sel!(ideAutomationPlacePick:));
    choose.setTag(isize::try_from(at).unwrap_or(-1));
    choose.setEnabled(can);
    set_label(&choose, Some(&format!("{}, {}", t("Auswählen …"), place.what())));
    let detail = match spares(template, place) {
        Some(words) => format!("{words} · {}", place.action()),
        None => place.action().to_owned(),
    };
    let row = Row::new(mtm, place.what(), &choose)
        .detail(mtm, &detail)
        .before(&state_symbol(mtm, "circle.dashed", &paint::icon_muted()));
    Some(row)
}

fn row(
    tab: &AutomationTab,
    (purpose, place): (Purpose, usize),
    used: &Use,
    services: Option<&Services>,
    reading: Reading,
) -> Row {
    let mtm = tab.mtm();
    let unread = Services::default();
    let mut line = services.unwrap_or(&unread).brief(purpose, used, reading);
    if services.is_none() {
        (line.notice, line.title) = (Notice::None, used.action.clone());
        t("Lädt …").clone_into(&mut line.detail);
    }
    let icon = |name: &str, words: &str, action: Sel| {
        let button = symbol_button(mtm, name, words, symbol::SMALL, Some(tab), action);
        button.setTag(purpose.tag(place));
        ide_ui_common::util::fixed_size(&button, 28.0, 28.0);
        button
    };
    let edit = icon(
        "pencil",
        &tf("„{}“ bearbeiten", &[&line.title]),
        sel!(ideAutomationUseEdit:),
    );
    edit.setEnabled(services.is_some());
    let remove = icon(
        "minus.circle",
        &tf("„{}“ entfernen", &[&line.title]),
        sel!(ideAutomationUseRemove:),
    );
    let (name, colour) = match (line.notice, purpose) {
        (Notice::Trouble, _) => ("exclamationmark.triangle.fill", paint::orange()),
        (Notice::Foreign, _) => ("person.2.badge.gearshape", paint::orange()),
        (Notice::None, Purpose::Source) => ("tray.and.arrow.down", paint::icon_muted()),
        (Notice::None, Purpose::Step) => ("paperplane", paint::icon_muted()),
    };
    let row = Row::group(mtm, &line.title, &page::line(mtm, &[&edit, &remove]), &edit)
        .before(&state_symbol(mtm, name, &colour));
    if line.detail.is_empty() {
        row
    } else {
        row.detail(mtm, &line.detail)
    }
}

/// The box that asks for the user's agreement.
pub(super) struct Consent {
    pub(super) button: Retained<NSButton>,
    pub(super) frame: Retained<NSView>,
}

impl Consent {
    pub(super) fn new(tab: &AutomationTab) -> Consent {
        let mtm = tab.mtm();
        let button = build::push_button(mtm, t("Bestätigen"), tab, sel!(ideAutomationAgree:));
        let row = Row::new(mtm, waits(), &button)
            .detail(
                mtm,
                t("Sie tut nichts, bis du zustimmst. Lies Anweisungen, Quellen und Schritte, bevor du bestätigst."),
            )
            .before(&state_symbol(mtm, "hand.raised.fill", &paint::orange()));
        Consent {
            frame: page::flexible_grid(mtm, &[row]),
            button,
        }
    }

    fn show(&self, waits: bool, can: bool) {
        let returning = waits && self.frame.isHidden();
        page::show(&self.button, waits);
        if returning {
            super::form::widen(&self.frame);
        }
        self.button.setEnabled(can);
    }
}

impl AutomationTab {
    /// Shows what the draft uses of the server's services, and whether the automation waits for the user.
    pub(super) fn arrange_services(&self, dirty: bool, waiting: bool) {
        let ivars = self.ivars();
        let (form, draft) = (ivars.form.borrow(), ivars.draft.borrow());
        let (Some(form), Some(draft)) = (form.as_ref(), draft.as_ref()) else {
            return;
        };
        let uses = draft.kind.has_services();
        let services = ivars.services.borrow();
        if uses {
            let problem = ivars.services_problem.borrow();
            form.services.fill(self, draft, services.as_ref(), problem.as_deref());
        }
        form.services.show(draft, form.has_services);
        // Until the services are read, the lists do not say what the user would agree to.
        let can = !dirty && !waiting && services.is_some();
        form.consent.show(self.waits_for_user(), can);
        let first = dirty.then(|| ns(t("Sichere oder verwirf zuerst deine Änderungen.")));
        form.consent.button.setToolTip(first.as_deref());
    }

    pub(super) fn waits_for_user(&self) -> bool {
        self.entry().is_some_and(|entry| entry.waits)
    }

    /// Reads what the server has connected where the automation uses it.
    pub(super) fn read_services(&self) {
        let ivars = self.ivars();
        let looked = {
            let draft = ivars.draft.borrow();
            let Some(draft) = draft.as_ref().filter(|draft| draft.kind.has_services()) else {
                return;
            };
            let sources = draft.sources.iter().map(|source| source.connection.clone());
            let mut looked: Vec<String> = sources
                .chain(draft.steps.iter().map(|step| step.connection.clone()))
                .collect();
            looked.sort();
            looked.dedup();
            looked
        };
        let Some(place) = self.place() else { return };
        if ivars.services_asked.replace(true) {
            return;
        }
        let me = objc2::rc::Weak::from(self);
        let then = move |answer| {
            if let Some(me) = me.load() {
                me.ivars().services_asked.set(false);
                me.services_came(answer);
            }
        };
        read_services(place, looked, Box::new(then));
    }

    fn services_came(&self, answer: Result<Services, Explained>) {
        let ivars = self.ivars();
        match answer {
            Ok(mut services) => {
                let mut known = ivars.services.borrow_mut();
                // The sheet may have looked at a connection after this answer was asked for.
                if let Some(before) = known.take() {
                    services.keep(before);
                }
                *known = Some(services);
                drop(known);
                *ivars.services_problem.borrow_mut() = None;
            }
            Err(why) => *ivars.services_problem.borrow_mut() = Some(why.0),
        }
        self.arrange();
        self.draw_history();
    }

    /// Takes in what the sheet read of `connection`, so a use shows as it is before the server answers again.
    pub(super) fn learn(&self, connection: String, actions: Vec<ActionView>) {
        if let Some(services) = self.ivars().services.borrow_mut().as_mut() {
            services.actions.insert(connection, actions);
        }
    }

    /// Opens the settings of the server's services and models.
    pub(super) fn show_services(&self) {
        host().show_services(self.place().and_then(|place| place.server).as_deref());
    }

    pub(super) fn add_use(&self, sender: Option<&AnyObject>) {
        let (purpose, _) = Purpose::of(build::tag_of(sender));
        self.open_use(purpose, None, None);
    }

    pub(super) fn edit_use(&self, sender: Option<&AnyObject>) {
        let (purpose, place) = Purpose::of(build::tag_of(sender));
        self.open_use(purpose, Some(place), None);
    }

    /// Opens the sheet for the place of the template that the button `sender` stands for.
    pub(super) fn pick_place(&self, sender: Option<&AnyObject>) {
        self.fill_place(build::place_of(sender));
    }

    pub(crate) fn fill_place(&self, at: Option<usize>) {
        let template = {
            let draft = self.ivars().draft.borrow();
            let templated = draft.as_ref().and_then(|draft| draft.templated.as_ref());
            templated.map(|templated| templated.template)
        };
        let place = at.and_then(|at| Some((at, template?.places.get(at)?)));
        if place.is_some() {
            self.open_use(Purpose::Source, None, place);
        }
    }

    pub(super) fn open_use(&self, purpose: Purpose, at: Option<usize>, place_of: Option<(usize, &'static Place)>) {
        let ivars = self.ivars();
        let used = at.and_then(|at| {
            let draft = ivars.draft.borrow();
            let draft = draft.as_ref()?;
            match purpose {
                Purpose::Source => draft.sources.get(at).map(Use::from),
                Purpose::Step => draft.steps.get(at).map(Use::from),
            }
        });
        let window = ivars.window.window().filter(|window| window.attachedSheet().is_none());
        let (Some(place), Some(window)) = (self.place(), window) else {
            return;
        };
        let used = used.unwrap_or_default();
        let project = host().project(&place);
        let connections = match ivars.services.borrow().as_ref() {
            Some(services) => {
                let mut offered = services.offered(project.as_deref(), &used.connection);
                if let Some((_, place)) = place_of {
                    offered.sort_by_key(|listed| !suits(place, listed));
                }
                offered.into_iter().cloned().collect()
            }
            None => return,
        };
        let setting = {
            let draft = ivars.draft.borrow();
            let draft = draft.as_ref();
            let others = draft.iter().flat_map(|draft| draft.sources.iter().enumerate());
            Setting {
                reading: draft.map_or(Reading::Session, Reading::of),
                watched: others
                    .into_iter()
                    .any(|(place, source)| source.news && at != Some(place)),
                place: place_of,
            }
        };
        let sheet = UseSheet::new(self, place, (purpose, at), connections, used, setting);
        sheet.begin(&window);
        *ivars.sheet.borrow_mut() = Some(sheet);
    }

    /// The sheet is through; `used` is what it set up for the use at `at`, or for a new one, which fills the template's
    /// `place` where there is one.
    pub(super) fn use_ended(&self, (purpose, at): (Purpose, Option<usize>), place: Option<usize>, used: Option<Use>) {
        self.ivars().sheet.borrow_mut().take();
        let Some(used) = used else { return };
        self.change_uses(|draft| match purpose {
            Purpose::Source => draft.put_source(at, place, used.source()),
            Purpose::Step => put(&mut draft.steps, at, used.step()),
        });
        self.read_services();
    }

    pub(super) fn remove_use(&self, sender: Option<&AnyObject>) {
        let (purpose, place) = Purpose::of(build::tag_of(sender));
        self.change_uses(|draft| match purpose {
            Purpose::Source => draft.remove_source(place),
            Purpose::Step if place < draft.steps.len() => {
                draft.steps.remove(place);
            }
            _ => {}
        });
    }

    fn change_uses(&self, change: impl FnOnce(&mut Draft)) {
        if let Some(draft) = self.ivars().draft.borrow_mut().as_mut() {
            change(draft);
            // Else what the form shows would take the place of the schedule a source brought with it.
            if let Some(form) = self.ivars().form.borrow().as_ref() {
                form.schedule.show(draft);
            }
        }
        self.edited();
    }

    /// The user agrees to the automation as the form shows it.
    pub(super) fn agree(&self) {
        let ivars = self.ivars();
        if ivars.waits.get() || self.unsaved() || !self.waits_for_user() || ivars.services.borrow().is_none() {
            return;
        }
        let shown = ivars.saved.borrow().clone();
        if let Some(shown) = shown {
            self.send(shown);
        }
    }
}

fn put<T>(uses: &mut Vec<T>, at: Option<usize>, one: T) {
    match at.and_then(|at| uses.get_mut(at)) {
        Some(old) => *old = one,
        None => uses.push(one),
    }
}
