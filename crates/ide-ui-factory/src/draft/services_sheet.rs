//! The sheet that chooses what a single agent's order reads from connected services (docs/phase-42.md, E617): the agent
//! with the server's model, those that cannot take the order greyed with the reason, and each connection's actions.

use std::cell::{OnceCell, RefCell};

use ide_factory::services::{OrderServices, ServiceUse};
use ide_ui_common::style::space;
use ide_ui_common::ui_size::{self, Aspect, scaled};
use ide_ui_common::util::{guarded, item, ns, set_action};
use ide_ui_common::{build, paint, scale};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSLayoutConstraintOrientation, NSPopUpButton, NSStackView,
    NSTextField, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use super::{DraftTab, selected};
use crate::host::host;
use crate::model::services::agent_title;
use crate::project::form::Form;
use crate::services::{Choice, Offer};
use crate::ui;

/// The highest the sheet opens; beyond it the services scroll.
const HIGHEST: f64 = 560.0;
/// The width of the content, the room beside it and the width of the menus, as in the sheets of an automation.
const CONTENT: f64 = 440.0;
const INSET: f64 = 20.0;
const ENTRY: f64 = 290.0;
/// Where a checkbox's words begin, under which its note stands.
const WORDS: f64 = 20.0;

pub(super) struct Ivars {
    tab: Weak<DraftTab>,
    offer: Offer,
    chosen: RefCell<OrderServices>,
    /// What the checkboxes stand for, by their tags.
    choices: Vec<ServiceUse>,
    ui: OnceCell<SheetUi>,
}

struct SheetUi {
    window: Retained<NSWindow>,
    /// What stands above each other: the head, what scrolls and the buttons.
    parts: [Retained<NSStackView>; 3],
    agent: Retained<NSPopUpButton>,
    model: Retained<NSPopUpButton>,
    worker: Retained<NSTextField>,
    problem: Retained<NSTextField>,
    done: Retained<NSButton>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ServicesSheet` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEFactoryServicesSheet"]
    #[ivars = Ivars]
    pub(super) struct ServicesSheet;

    unsafe impl NSObjectProtocol for ServicesSheet {}

    impl ServicesSheet {
        #[unsafe(method(ideOrderServicesAgent:))]
        fn agent_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.agent_chosen());
        }

        #[unsafe(method(ideOrderServicesModel:))]
        fn model_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.model_chosen());
        }

        #[unsafe(method(ideOrderServicesPick:))]
        fn pick_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let on = sender.and_then(|sender| sender.downcast_ref::<NSButton>()).is_some_and(|box_| box_.state() != 0);
                self.pick(build::tag_of(sender), on);
            });
        }

        #[unsafe(method(ideOrderServicesManage:))]
        fn manage_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let window = self.ivars().tab.load().map(|tab| tab.window_of().id());
                let me = self.retain();
                me.end(None);
                if let Some(window) = window {
                    host().show_services(window);
                }
            });
        }

        #[unsafe(method(ideOrderServicesCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                // Ending the sheet lets go of it.
                let me = self.retain();
                me.end(None);
            });
        }

        #[unsafe(method(ideOrderServicesDone:))]
        fn done_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let me = self.retain();
                let chosen = me.ivars().chosen.borrow().clone();
                me.end(Some(chosen));
            });
        }
    }
);

impl ServicesSheet {
    pub(super) fn new(tab: &DraftTab, offer: Offer, chosen: Option<OrderServices>) -> Retained<ServicesSheet> {
        let mtm = tab.mtm();
        let choices = offer.choices().into_iter().flat_map(|(_, choices)| choices);
        let choices = choices.filter(|choice| choice.refused.is_none());
        let choices: Vec<ServiceUse> = choices.map(|choice| choice.action).collect();
        let mut chosen = chosen.unwrap_or_else(|| offer.usual());
        // What is gone could not be taken out of the choice again, as it has no checkbox.
        chosen.uses.retain(|one| choices.contains(one));
        let this = Self::alloc(mtm).set_ivars(Ivars {
            tab: Weak::from(tab),
            offer,
            chosen: RefCell::new(chosen),
            choices,
            ui: OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let sheet: Retained<ServicesSheet> = unsafe { msg_send![super(this), init] };
        let _ = sheet.ivars().ui.set(sheet.build(mtm));
        sheet.fill_models();
        sheet.show();
        sheet.fit();
        sheet
    }

    #[expect(
        clippy::expect_used,
        reason = "the sheet builds its parts when it is made, before anything calls this"
    )]
    fn ui(&self) -> &SheetUi {
        self.ivars().ui.get().expect("the sheet builds its views in `new`")
    }

    pub(super) fn window(&self) -> &NSWindow {
        &self.ui().window
    }

    fn end(&self, chosen: Option<OrderServices>) {
        let window = self.window();
        if let Some(parent) = window.sheetParent() {
            parent.endSheet(window);
        }
        window.orderOut(None);
        if let Some(tab) = self.ivars().tab.load() {
            tab.services_ended(chosen);
        }
    }

    fn agent_chosen(&self) {
        let agent = self.ivars().offer.agents.get(selected(&self.ui().agent));
        if let Some(agent) = agent {
            self.ivars().chosen.borrow_mut().agent.clone_from(&agent.id);
            self.fill_models();
            self.show();
        }
    }

    fn model_chosen(&self) {
        let ivars = self.ivars();
        let place = selected(&self.ui().model);
        let mut chosen = ivars.chosen.borrow_mut();
        let models = ivars.offer.models_of(&chosen.agent);
        if let Some(id) = models.get(place).map(|model| model.id.clone()) {
            chosen.model = id;
        }
        drop(chosen);
        self.show();
    }

    fn pick(&self, tag: isize, on: bool) {
        let place = usize::try_from(tag).ok();
        let Some(picked) = place.and_then(|place| self.ivars().choices.get(place)) else {
            return;
        };
        {
            let uses = &mut self.ivars().chosen.borrow_mut().uses;
            uses.retain(|one| one != picked);
            if on {
                uses.push(picked.clone());
            }
        }
        self.show();
    }

    /// Offers the models the chosen agent can work with, the chosen one picked or else the first.
    fn fill_models(&self) {
        let ivars = self.ivars();
        let mut chosen = ivars.chosen.borrow_mut();
        let models = ivars.offer.models_of(&chosen.agent);
        let menu = &self.ui().model;
        menu.removeAllItems();
        if let Some(items) = menu.menu() {
            for model in &models {
                // Straight into the menu, as the button drops a title it has already.
                let title = format!("{} · {}", model.name, model.model);
                items.addItem(&item(self.mtm(), &title, None, ""));
            }
        }
        menu.setEnabled(!models.is_empty());
        let place = models.iter().position(|model| model.id == chosen.model).unwrap_or(0);
        menu.selectItemAtIndex(isize::try_from(place).unwrap_or(0));
        let id = models.get(place).map(|model| model.id.clone());
        chosen.model = id.unwrap_or_default();
    }

    /// Makes the window as high as what it shows, up to where that scrolls.
    fn fit(&self) {
        let parts = self.ui().parts.iter();
        // The scroll view has no height of its own, and the line above the buttons takes one point.
        let height: f64 = parts.map(|part| part.fittingSize().height).sum::<f64>() + 1.0;
        let size = NSSize::new(scaled(CONTENT + 2.0 * INSET), height.ceil().min(scaled(HIGHEST)));
        self.window().setContentSize(size);
    }

    /// Shows who gets what is read and what is wrong with the choice; choosing nothing takes the services away.
    fn show(&self) {
        let (ui, ivars) = (self.ui(), self.ivars());
        let chosen = ivars.chosen.borrow();
        ui.worker.setStringValue(&ns(&ivars.offer.worker(&chosen)));
        let problem = ivars.offer.problem(&chosen).filter(|_| !chosen.uses.is_empty());
        ui.problem.setStringValue(&ns(problem.as_deref().unwrap_or_default()));
        ui.problem.setHidden(problem.is_none());
        ui.done.setEnabled(problem.is_none());
        ui::prominent(&ui.done, problem.is_none());
    }

    fn build(&self, mtm: MainThreadMarker) -> SheetUi {
        let header = ui::column(mtm, space::S);
        ui_size::follow_insets(&header, sides(INSET));
        header.addArrangedSubview(&ui::title(mtm, t("Verbundene Dienste")));
        header.addArrangedSubview(&ui::note(
            mtm,
            t(
                "Der Agent arbeitet in abgeschotteter Umgebung und liest nur mit den gewählten Aktionen, ohne dich zu fragen. Angeboten wird, was nur liest und weder freien Text noch eine Adresse braucht.",
            ),
            CONTENT,
        ));
        let body = ui::column(mtm, space::M);
        ui_size::follow_insets(&body, sides(space::M));
        let (agent, model, worker) = self.worker_rows(mtm, &body);
        self.connections(mtm, &body);
        let problem = ui::note(mtm, "", CONTENT);
        problem.setTextColor(Some(&paint::red()));
        problem.setHidden(true);
        let (footer, done) = self.footer(mtm, &problem);
        let scroll = ui::scrolling(mtm, &body);
        scroll.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
        let content = build::column(mtm, space::NONE, &[]);
        // The window sizes its content view by autoresizing.
        content.setTranslatesAutoresizingMaskIntoConstraints(true);
        let parts: [&NSView; 4] = [&header, &scroll, &build::line(mtm), &footer];
        for view in parts {
            build::add_full_width(&content, view);
        }
        let window = window(mtm);
        window.setContentView(Some(&content));
        SheetUi {
            window,
            parts: [header, body, footer],
            agent,
            model,
            worker,
            problem,
            done,
        }
    }

    /// The agents with the greyed ones' reasons under them, and the models with who gets what is read.
    fn worker_rows(
        &self,
        mtm: MainThreadMarker,
        body: &NSStackView,
    ) -> (Retained<NSPopUpButton>, Retained<NSPopUpButton>, Retained<NSTextField>) {
        let me: &AnyObject = self.as_ref();
        let form = Form::new(mtm);
        ui_size::keep(&*form.grid, Aspect::Layout, |grid| {
            grid.columnAtIndex(0).setWidth(scaled(CONTENT - ENTRY - space::M));
        });
        let menu = |action| {
            let menu = ui::following(NSPopUpButton::new(mtm));
            set_action(&menu, me, action);
            ide_ui_common::util::activate([ui::sized(menu.widthAnchor().constraintEqualToConstant(ENTRY))]);
            menu
        };
        let agent = menu(sel!(ideOrderServicesAgent:));
        agent.setAutoenablesItems(false);
        let offer = &self.ivars().offer;
        let mut reasons = Vec::new();
        for (place, one) in (0..).zip(&offer.agents) {
            agent.addItemWithTitle(&ns(&agent_title(&one.id)));
            let Some(why) = Offer::refused(one) else { continue };
            if let Some(item) = agent.itemAtIndex(place) {
                item.setEnabled(false);
            }
            reasons.push(format!("{}: {why}", agent_title(&one.id)));
        }
        let chosen = &self.ivars().chosen.borrow().agent;
        let place = offer.agents.iter().position(|one| one.id == *chosen);
        agent.selectItemAtIndex(place.and_then(|place| isize::try_from(place).ok()).unwrap_or(-1));
        let why = ui::note(mtm, &reasons.join("\n"), ENTRY);
        why.setHidden(reasons.is_empty());
        let row = |words: &str, menu: &NSPopUpButton, note: &NSTextField| {
            let column = ui::column(mtm, space::XXS);
            column.addArrangedSubview(menu);
            column.addArrangedSubview(note);
            let title = form.row(words, &column);
            title.setTextColor(Some(&paint::text_muted()));
            ide_ui_common::util::set_title_element(menu, &title);
        };
        row(t("Agent"), &agent, &why);
        let model = menu(sel!(ideOrderServicesModel:));
        let worker = ui::note(mtm, "", ENTRY);
        row(t("Modell"), &model, &worker);
        body.addArrangedSubview(&form.grid);
        scale::set_room_after(body, space::SECTION, &form.grid);
        (agent, model, worker)
    }

    /// A box for each connection with a checkbox for each of its actions.
    fn connections(&self, mtm: MainThreadMarker, body: &NSStackView) {
        let connections = self.ivars().offer.choices();
        if connections.is_empty() {
            let none =
                t("Auf diesem Server ist für dieses Projekt kein Dienst verbunden, aus dem ein Auftrag lesen kann.");
            body.addArrangedSubview(&ui::note(mtm, none, CONTENT));
        }
        let mut tag = 0;
        for (name, choices) in connections {
            let mut views: Vec<Retained<NSView>> = Vec::new();
            for choice in &choices {
                // Only what can be chosen has a tag, its place among the choices.
                views.push(self.checkbox(mtm, choice, choice.refused.is_none().then_some(tag)));
                tag += isize::from(choice.refused.is_none());
            }
            let column = ui::column(mtm, space::M);
            ui_size::follow_insets(&column, build::even_insets(space::M));
            for view in &views {
                column.addArrangedSubview(view);
            }
            let card = ui::titled_box(mtm, &column);
            card.setTitle(&ns(name));
            body.addArrangedSubview(&card);
            ide_ui_common::util::activate([ui::sized(card.widthAnchor().constraintEqualToConstant(CONTENT))]);
            scale::set_room_after(body, space::SECTION, &card);
        }
    }

    fn checkbox(&self, mtm: MainThreadMarker, choice: &Choice, tag: Option<isize>) -> Retained<NSView> {
        let mark = ui::following(build::checkbox(mtm, &choice.title));
        if let Some(tag) = tag {
            set_action(&mark, self, sel!(ideOrderServicesPick:));
            mark.setTag(tag);
        }
        mark.setEnabled(tag.is_some());
        mark.setState(ui::state(self.ivars().chosen.borrow().uses.contains(&choice.action)));
        let column = ui::column(mtm, space::XXS);
        column.addArrangedSubview(&mark);
        let about = choice.refused.unwrap_or(&choice.about);
        if !about.is_empty() {
            mark.setAccessibilityHelp(Some(&ns(about)));
            if let Some(cell) = mark.cell() {
                cell.setAccessibilityHelp(Some(&ns(about)));
            }
            let under = ui::column(mtm, space::NONE);
            ui_size::follow_insets(&under, build::insets(0.0, WORDS, 0.0, 0.0));
            under.addArrangedSubview(&ui::note(mtm, about, CONTENT - WORDS - 4.0 * space::M));
            column.addArrangedSubview(&under);
        }
        if choice.refused.is_some() && !choice.about.is_empty() {
            mark.setToolTip(Some(&ns(&choice.about)));
        }
        Retained::into_super(column)
    }

    fn footer(&self, mtm: MainThreadMarker, problem: &NSTextField) -> (Retained<NSStackView>, Retained<NSButton>) {
        let me: &AnyObject = self.as_ref();
        let manage = ui::button(mtm, t("Dienste verwalten …"), me, sel!(ideOrderServicesManage:), 0);
        let cancel = ui::button(mtm, t("Abbrechen"), me, sel!(ideOrderServicesCancel:), 0);
        cancel.setKeyEquivalent(&ns("\u{1b}"));
        let done = ui::button(mtm, t("Auswahl übernehmen"), me, sel!(ideOrderServicesDone:), 0);
        done.setKeyEquivalent(&ns("\r"));
        let buttons = ui::row(mtm, space::M);
        for view in [&*manage as &NSView, &build::spacer(mtm), &cancel, &done] {
            buttons.addArrangedSubview(view);
        }
        let footer = ui::column(mtm, space::S);
        ui_size::follow_insets(&footer, sides(space::M));
        footer.addArrangedSubview(problem);
        footer.addArrangedSubview(&buttons);
        ide_ui_common::util::activate([buttons
            .widthAnchor()
            .constraintEqualToAnchor_constant(&footer.widthAnchor(), -2.0 * scaled(INSET))]);
        (footer, done)
    }

    #[cfg(feature = "selftest")]
    pub(super) fn press_done(&self) -> bool {
        let can = self.ui().done.isEnabled();
        if can {
            // SAFETY: A nil sender is what AppKit passes for a click made in code.
            unsafe { self.ui().done.performClick(None) };
        }
        can
    }

    /// Clicks the checkbox of the action `name` as its click does; whether there is one.
    #[cfg(feature = "selftest")]
    pub(super) fn tick(&self, name: &str) -> bool {
        let place = self.ivars().choices.iter().position(|one| one.action == name);
        let Some(tag) = place.and_then(|place| isize::try_from(place).ok()) else {
            return false;
        };
        let content = self.window().contentView();
        let mark = content.and_then(|content| find_checkbox(&content, tag));
        // SAFETY: A nil sender is what AppKit passes for a click made in code.
        mark.inspect(|mark| unsafe { mark.performClick(None) }).is_some()
    }
}

#[cfg(feature = "selftest")]
fn find_checkbox(view: &NSView, tag: isize) -> Option<Retained<NSButton>> {
    if let Some(button) = view.downcast_ref::<NSButton>()
        && button.action() == Some(sel!(ideOrderServicesPick:))
        && button.tag() == tag
    {
        return Some(button.retain());
    }
    view.subviews().iter().find_map(|child| find_checkbox(&child, tag))
}

/// The room at the sheet's sides, with `above` above and below.
fn sides(above: f64) -> objc2_foundation::NSEdgeInsets {
    build::insets(above, INSET, above, INSET)
}

fn window(mtm: MainThreadMarker) -> Retained<NSWindow> {
    let size = NSSize::new(scaled(CONTENT + 2.0 * INSET), scaled(HIGHEST));
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), size);
    // SAFETY: NSWindow's designated initializer on a newly allocated window.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&ns(t("Verbundene Dienste")));
    window
}
