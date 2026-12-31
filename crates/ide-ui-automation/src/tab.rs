//! The tab of an automation (E593): what runs and when, "Jetzt ausführen", and its runs below. A change counts once the
//! user saves it; what is not saved yet stays with the app until then.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use ide_automations::Run;
use ide_automations::wire::{AutomationList, Call, ListedAutomation, Targets};
use ide_core::explain::Explained;
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::registry::Registry;
use ide_ui_common::style;
use ide_ui_common::util::{flipped, guarded, pin_edges};
use ide_ui_common::workspace_host::{TabId, TabKind, Tabs, Workspace};
use ide_ui_settings::form as page;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControlTextEditingDelegate, NSScrollView, NSStackView, NSTextDelegate, NSTextFieldDelegate, NSTextViewDelegate,
    NSView,
};
use objc2_foundation::{NSNotification, NSObjectNSDelayedPerforming, NSObjectProtocol};
use serde::{Deserialize, Serialize};
use splat_i18n::{t, tf};

use crate::draft::{Draft, Field};
use crate::host::{Answer, Place, host, new_id, no_services};
use crate::services::Services;
use crate::shared::Shared;

mod distant;
mod form;
mod history;
mod schedule;
mod services;
mod use_sheet;

use form::{About, Form};
use history::History;
use use_sheet::UseSheet;

/// How often a tab in view reads its automation, whose runs begin and end by themselves.
const AGAIN: Duration = Duration::from_secs(5);

/// The tab of an automation as a window's layout keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptAutomation {
    pub automation: String,
}

impl ide_layout::Kind for KeptAutomation {
    const NAME: &'static str = "automation";
}

fn tab_key(id: &str) -> String {
    format!("automation:{id}")
}

/// The tabs of automations in every window.
#[derive(Default)]
pub(crate) struct OpenTabs {
    pub(crate) shared: Rc<Shared>,
    open: Registry<Weak<AutomationTab>>,
}

impl OpenTabs {
    /// What the layout keeps of the tab with `key`; none for a new automation nobody saved.
    pub(crate) fn kept(&self, key: &str) -> Option<KeptAutomation> {
        let id = key.strip_prefix("automation:")?;
        let is_new = |tab: &Retained<AutomationTab>| tab.ivars().id == id && tab.ivars().saved.borrow().is_none();
        let unsaved = self.open.live().iter().any(is_new) && self.shared.draft(id).is_some();
        (!unsaved).then(|| KeptAutomation {
            automation: id.to_owned(),
        })
    }

    /// The tab opened last.
    #[cfg(feature = "selftest")]
    pub(crate) fn last(&self) -> Option<Retained<AutomationTab>> {
        self.open.live().into_iter().last()
    }
}

/// Opens the tab of a new automation.
pub(crate) fn add(tabs: &OpenTabs, window: Workspace) {
    show(tabs, window, &new_id(), true);
}

/// Opens the tab of a new automation filled in with `draft`, which counts as unsaved.
pub(crate) fn add_filled(tabs: &OpenTabs, window: Workspace, draft: Draft) {
    let id = draft.id.clone();
    tabs.shared.keep(&id, Some(draft));
    show(tabs, window, &id, true);
}

/// Opens the tab of the automation `id`, or brings it to the front; whether it is open.
pub(crate) fn open(tabs: &OpenTabs, window: Workspace, id: &str) -> bool {
    show(tabs, window, id, false)
}

fn show(tabs: &OpenTabs, window: Workspace, id: &str, new: bool) -> bool {
    let key = tab_key(id);
    if window.select_tab(&key) {
        return true;
    }
    let tab = AutomationTab::new(tabs.shared.clone(), window, id.to_owned(), new);
    let title = if new { t("Neue Automation") } else { t("Automation") };
    let Some(shown) = window.add_tab(TabKind::Automation, Some(key), title, Retained::into_super(tab.clone())) else {
        return false;
    };
    tab.ivars().tab.set(Some(shown));
    let weak = Weak::from_retained(&tab);
    tabs.shared.follow(move || weak.load().map(|tab| tab.read()).is_some());
    tabs.open.insert(tabs.open.next_id(), Weak::from_retained(&tab));
    tab.read();
    true
}

/// Keep headings on the leading edge and make all groups follow the available width.
/// Labels keep their natural width. Hidden validation labels may already be detached by AppKit.
fn section_stack(mtm: objc2::MainThreadMarker, views: &[Retained<NSView>]) -> Retained<NSStackView> {
    let stack = page::stack(mtm, views);
    for view in views {
        if view.downcast_ref::<objc2_app_kit::NSTextField>().is_some() {
            continue;
        }
        view.widthAnchor()
            .constraintEqualToAnchor(&stack.widthAnchor())
            .setActive(true);
    }
    stack
}

fn acknowledge(current: &mut Option<Draft>, sent: &Draft) {
    if current.as_ref() == Some(sent) {
        current.take();
    }
}

#[test]
fn acknowledging_a_save_keeps_later_edits() {
    let sent = Draft::new("one".into(), "w".into(), "claude".into(), 1);
    let mut latest = sent.clone();
    latest.text = "still typing".into();
    let mut current = Some(latest.clone());
    acknowledge(&mut current, &sent);
    assert_eq!(current.as_ref(), Some(&latest));
    acknowledge(&mut current, &latest);
    assert!(current.is_none());
}

pub(crate) struct Ivars {
    shared: Rc<Shared>,
    window: Workspace,
    id: String,
    /// Nobody saved it yet.
    new: Cell<bool>,
    tab: Cell<Option<TabId>>,
    listed: RefCell<Option<AutomationList>>,
    runs: RefCell<Option<Vec<Run>>>,
    /// The automation as the server has it, which the form was filled with.
    saved: RefCell<Option<Draft>>,
    draft: RefCell<Option<Draft>>,
    form: RefCell<Option<Form>>,
    history: OnceCell<History>,
    document: OnceCell<Retained<NSView>>,
    waits: Cell<bool>,
    list_revision: Cell<u64>,
    /// What the server has connected; none until it answered, and not read for work that uses none of it.
    services: RefCell<Option<Services>>,
    /// The projects of other servers that take orders; none until the server answered.
    targets: RefCell<Option<Targets>>,
    targets_asked: Cell<bool>,
    services_problem: RefCell<Option<String>>,
    services_asked: Cell<bool>,
    sheet: RefCell<Option<Retained<UseSheet>>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `AutomationTab` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAutomationTab"]
    #[ivars = Ivars]
    pub(crate) struct AutomationTab;

    unsafe impl NSObjectProtocol for AutomationTab {}

    unsafe impl NSControlTextEditingDelegate for AutomationTab {
        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, _notification: &NSNotification) {
            guarded((), || self.edited());
        }
    }

    unsafe impl NSTextFieldDelegate for AutomationTab {}

    unsafe impl NSTextDelegate for AutomationTab {
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            guarded((), || self.edited());
        }
    }

    unsafe impl NSTextViewDelegate for AutomationTab {}

    impl AutomationTab {
        #[unsafe(method(ideAutomationChoice:))]
        fn choice_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.edited());
        }

        // The File menu sends its Save command up the first responder chain.
        #[unsafe(method(ideSave:))]
        fn save_document(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.save());
        }

        #[unsafe(method(ideAutomationSave:))]
        fn save_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.save());
        }

        #[unsafe(method(ideAutomationRevert:))]
        fn revert_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.confirm_revert());
        }

        #[unsafe(method(ideAutomationRunNow:))]
        fn run_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.run(false));
        }

        #[unsafe(method(ideAutomationTrial:))]
        fn trial_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.run(true));
        }

        #[unsafe(method(ideAutomationTurn:))]
        fn turn_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.turn(page::is_on(sender)));
        }

        #[unsafe(method(ideAutomationSentText:))]
        fn sent_text_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.show_sent(sender));
        }

        #[unsafe(method(ideAutomationOutput:))]
        fn output_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(run) = self.run_of(sender) {
                    self.show_output(run.started);
                }
            });
        }

        #[unsafe(method(ideAutomationShowRun:))]
        fn show_run_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(run) = self.run_of(sender) {
                    self.show_run(&run);
                }
            });
        }

        #[unsafe(method(ideAutomationOrder:))]
        fn order_action(&self, sender: Option<&AnyObject>) {
            guarded((), || crate::orders::open_order(self.ivars().window, sender));
        }

        #[unsafe(method(ideAutomationRunSeen:))]
        fn seen_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(run) = self.run_of(sender) {
                    let id = self.ivars().id.clone();
                    self.change(Call::Seen { id, started: run.started });
                }
            });
        }

        #[unsafe(method(ideAutomationAgree:))]
        fn agree_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.agree());
        }

        #[unsafe(method(ideAutomationServices:))]
        fn services_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.show_services());
        }

        #[unsafe(method(ideAutomationUseAdd:))]
        fn use_add_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.add_use(sender));
        }

        #[unsafe(method(ideAutomationPlacePick:))]
        fn place_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.pick_place(sender));
        }

        #[unsafe(method(ideAutomationUseEdit:))]
        fn use_edit_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.edit_use(sender));
        }

        #[unsafe(method(ideAutomationUseRemove:))]
        fn use_remove_action(&self, sender: Option<&AnyObject>) {
            guarded((), || self.remove_use(sender));
        }

        #[unsafe(method(ideAutomationTabAgain))]
        fn again_action(&self) {
            guarded((), || {
                if !ide_ui_common::panel::out_of_view(self) {
                    self.read();
                }
            });
        }
    }
);

impl AutomationTab {
    fn new(shared: Rc<Shared>, window: Workspace, id: String, new: bool) -> Retained<AutomationTab> {
        let mtm = window.mtm();
        let ivars = Ivars {
            shared,
            window,
            id,
            new: Cell::new(new),
            tab: Cell::new(None),
            listed: RefCell::default(),
            runs: RefCell::default(),
            saved: RefCell::default(),
            draft: RefCell::default(),
            form: RefCell::default(),
            history: OnceCell::new(),
            document: OnceCell::new(),
            waits: Cell::new(false),
            list_revision: Cell::new(0),
            services: RefCell::default(),
            targets: RefCell::default(),
            targets_asked: Cell::new(false),
            services_problem: RefCell::default(),
            services_asked: Cell::new(false),
            sheet: RefCell::default(),
        };
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let tab: Retained<AutomationTab> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(ivars)), init] };
        let document = flipped(mtm);
        document.setTranslatesAutoresizingMaskIntoConstraints(false);
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&document));
        // Below the minimum for a row of controls, let the user reach both edges.
        let width = document
            .widthAnchor()
            .constraintEqualToAnchor(&scroll.contentView().widthAnchor());
        width.setPriority(999.0);
        width.setActive(true);
        tab.addSubview(&scroll);
        ide_ui_common::util::auto_layout(&[&scroll]);
        pin_edges(&scroll, &tab);
        let _ = tab.ivars().document.set(document);
        let _ = tab.ivars().history.set(History::new(mtm));
        tab.say(t("Lädt …"));
        let weak = Weak::from_retained(&tab);
        let came = move || {
            if let Some(tab) = weak.load().filter(|tab| tab.ivars().tab.get().is_some()) {
                tab.read();
            }
        };
        ide_ui_common::panel::watch_view(&tab, came, None);
        tab
    }

    fn place(&self) -> Option<Place> {
        host().place(self.ivars().window.id())
    }

    /// Shows `views` in place of what the tab showed, with equal margins on both sides.
    fn fill(&self, views: &[Retained<NSView>]) {
        let Some(document) = self.ivars().document.get() else {
            return;
        };
        for old in document.subviews().iter() {
            old.removeFromSuperview();
        }
        let content = section_stack(self.mtm(), views);
        content
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(360.0)
            .setActive(true);
        ide_ui_common::scale::follow(&content);
        document.addSubview(&content);
        ide_ui_common::util::auto_layout(&[&content]);
        ide_ui_common::util::activate([
            content
                .topAnchor()
                .constraintEqualToAnchor_constant(&document.topAnchor(), style::space::L),
            content
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&document.bottomAnchor(), -style::space::L),
            content
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&document.leadingAnchor(), style::space::L),
            content
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&document.trailingAnchor(), -style::space::L),
        ]);
    }

    /// Shows a line in place of the form, which has nothing to show.
    fn say(&self, words: &str) {
        self.ivars().form.take();
        self.fill(&[page::note(self.mtm(), words)]);
    }

    fn ask(&self, call: Call, then: impl FnOnce(&AutomationTab, Result<Answer, Explained>) + 'static) {
        let Some(place) = self.place() else {
            return then(
                self,
                Err(Explained(
                    t("Der Server kennt diesen Ordner noch nicht als Arbeitsbereich.").to_owned(),
                )),
            );
        };
        let me = Weak::from(self);
        let then = move |answer| {
            if let Some(me) = me.load() {
                then(&me, answer);
            }
        };
        host().ask(&place, call, Box::new(then));
    }

    /// Reads the automation and its runs, and again after a while for as long as the tab is in view.
    pub(crate) fn read(&self) {
        let object: &NSObject = self;
        // SAFETY: Cancels only this tab's own wait, whose selector takes no argument.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(
                object,
                sel!(ideAutomationTabAgain),
                None,
            );
        }
        // SAFETY: A selector without arguments that this class answers; the run loop retains the object until the call.
        unsafe {
            object.performSelector_withObject_afterDelay(sel!(ideAutomationTabAgain), None, AGAIN.as_secs_f64());
        }
        let revision = self.ivars().list_revision.get();
        self.ask(Call::List {}, move |me, answer| match answer {
            Ok(Answer::List(listed)) if revision == me.ivars().list_revision.get() && !me.ivars().waits.get() => {
                me.listed(listed)
            }
            Ok(_) => {}
            Err(why) if me.ivars().form.borrow().is_none() => me.say(&why.0),
            Err(_) => {}
        });
        self.read_services();
        if self.ivars().new.get() {
            return;
        }
        let id = self.ivars().id.clone();
        self.ask(Call::Runs { id }, |me, answer| {
            // An older server keeps the last run alone, which its list names.
            if let Ok(Answer::Runs(listed)) = answer {
                *me.ivars().runs.borrow_mut() = Some(listed.runs);
                me.draw_history();
            }
        });
    }

    fn entry(&self) -> Option<ListedAutomation> {
        let listed = self.ivars().listed.borrow();
        let mut entries = listed.as_ref()?.automations.iter();
        entries.find(|entry| entry.automation.id == self.ivars().id).cloned()
    }

    fn listed(&self, listed: AutomationList) {
        let ivars = self.ivars();
        let agent = listed.agents.first().map_or("claude", |agent| &agent.id).to_owned();
        *ivars.listed.borrow_mut() = Some(listed);
        let soon = ide_core::clock::now_ms() / 1000 + 60 * 60;
        let entry = self.entry();
        let known = entry
            .as_ref()
            .map(|entry| Draft::of(&entry.automation, agent.clone(), soon));
        match known {
            Some(None) => return self.say(t("Diese Automation stammt aus einer neueren Version.")),
            None if !ivars.new.get() => return self.say(t("Diese Automation gibt es auf dem Server nicht mehr.")),
            Some(Some(saved)) => {
                let unsaved = ivars.draft.borrow().is_some() && *ivars.draft.borrow() != *ivars.saved.borrow();
                let same = ivars.saved.borrow().as_ref().is_some_and(|before| {
                    // A new moment to offer each time is no change of the automation.
                    before.automation() == saved.automation()
                });
                if !same {
                    *ivars.saved.borrow_mut() = Some(saved.clone());
                }
                if !same && !unsaved {
                    self.edit(ivars.shared.draft(&ivars.id).unwrap_or(saved));
                } else if !same {
                    self.follow_switch(saved.on);
                }
            }
            None => {
                let workspace = self.place().map(|place| place.workspace).unwrap_or_default();
                if ivars.draft.borrow().is_none() {
                    let kept = ivars.shared.draft(&ivars.id);
                    self.edit(kept.unwrap_or_else(|| Draft::new(ivars.id.clone(), workspace, agent, soon)));
                }
            }
        }
        self.name_tab();
        self.arrange_services(self.unsaved(), ivars.waits.get());
        self.draw_history();
    }

    fn name_tab(&self) {
        let name = self.ivars().saved.borrow().as_ref().map(|saved| saved.name.clone());
        if let (Some(name), Some(tab)) = (name, self.ivars().tab.get()) {
            self.ivars().window.set_tab_title(tab, &name);
        }
    }

    /// Fills the form with `draft`.
    fn edit(&self, draft: Draft) {
        let place = self.place();
        let about = {
            let listed = self.ivars().listed.borrow();
            let Some(listed) = listed.as_ref() else { return };
            About {
                new: self.ivars().new.get(),
                offset: listed.offset,
                agents: listed.agents.clone(),
                orders: listed.orders,
                on_this_mac: place.as_ref().is_some_and(|place| place.server.is_none()),
                no_services: place.as_ref().and_then(|place| no_services(place, listed)),
            }
        };
        let form = Form::new(self, &draft, &about);
        let Some(history) = self.ivars().history.get() else {
            return;
        };
        let mut views = form.views();
        views.extend(history.views());
        self.fill(&views);
        *self.ivars().draft.borrow_mut() = Some(draft);
        *self.ivars().form.borrow_mut() = Some(form);
        self.arrange();
        self.read_services();
        self.read_targets();
    }

    fn unsaved(&self) -> bool {
        *self.ivars().draft.borrow() != *self.ivars().saved.borrow()
    }

    /// The user changed something: the draft takes it in and is kept until it is saved.
    fn edited(&self) {
        let ivars = self.ivars();
        {
            let (form, mut draft) = (ivars.form.borrow(), ivars.draft.borrow_mut());
            let (Some(form), Some(draft)) = (form.as_ref(), draft.as_mut()) else {
                return;
            };
            form.take_in(draft);
        }
        let unsaved = ivars.draft.borrow().clone().filter(|_| self.unsaved());
        self.keep(unsaved);
        self.say_problem(None);
        self.arrange();
        if ivars.services.borrow().is_none() {
            self.read_services();
        }
        self.read_targets();
    }

    /// Keeps `draft` as what the user has not saved yet; none forgets it.
    fn keep(&self, draft: Option<Draft>) {
        self.ivars().shared.keep(&self.ivars().id, draft);
    }

    fn arrange(&self) {
        let (form, draft) = (self.ivars().form.borrow(), self.ivars().draft.borrow());
        if let (Some(form), Some(draft)) = (form.as_ref(), draft.as_ref()) {
            let waiting = self.ivars().waits.get();
            let dirty = self.unsaved();
            form.arrange(draft, dirty, waiting);
            self.arrange_services(dirty, waiting);
            if let Some(history) = self.ivars().history.get() {
                history.allow_run(self.held());
            }
        }
    }

    /// Why no run can start now; empty while the server takes a change in.
    fn held(&self) -> Option<&'static str> {
        if self.ivars().waits.get() {
            Some("")
        } else if self.unsaved() {
            Some(t("Sichere die Änderungen vor dem Probelauf."))
        } else if self.waits_for_user() {
            Some(t("Bestätige die Automation vor dem Probelauf."))
        } else {
            None
        }
    }

    fn say_problem(&self, problem: Option<&str>) {
        if let Some(form) = self.ivars().form.borrow().as_ref() {
            form.say(problem);
        }
    }

    fn confirm_revert(&self) {
        let ivars = self.ivars();
        if ivars.waits.get() {
            return;
        }
        let Some(window) = ivars.window.window() else { return };
        let name = ivars
            .saved
            .borrow()
            .as_ref()
            .map(|saved| saved.name.clone())
            .unwrap_or_else(|| t("Neue Automation").to_owned());
        let me = Weak::from(self);
        ide_ui_common::alert::confirm_delete(
            &window,
            &tf("Ungesicherte Änderungen an „{}“ verwerfen?", &[&name]),
            t("Ohne Sichern gehen deine Änderungen verloren."),
            t("Verwerfen"),
            move || {
                if let Some(me) = me.load() {
                    me.revert();
                }
            },
        );
    }

    fn revert(&self) {
        let ivars = self.ivars();
        self.keep(None);
        let saved = ivars.saved.borrow().clone();
        match (saved, ivars.tab.get()) {
            (Some(saved), _) => self.edit(saved),
            (None, Some(tab)) => ivars.window.close_tab(tab),
            (None, None) => {}
        }
    }

    /// Has the server keep the automation as the form shows it.
    fn save(&self) {
        if self.ivars().waits.get() || !self.unsaved() {
            return;
        }
        self.edited();
        let sent = self.ivars().draft.borrow().clone();
        if let Some(sent) = sent {
            self.send(sent);
        }
    }

    /// Has the server keep `sent`, which the form shows; the user agrees to it thereby.
    fn send(&self, sent: Draft) {
        let automation = match sent.checked() {
            Ok(automation) => automation,
            Err((field, why)) => {
                if let Some(form) = self.ivars().form.borrow().as_ref() {
                    form.invalid(field, &why);
                }
                return;
            }
        };
        let refused = (self.ivars().services.borrow().as_ref()).and_then(|services| services.refuses(&sent));
        if let Some(why) = refused {
            if let Some(form) = self.ivars().form.borrow().as_ref() {
                form.invalid(Field::Uses, &why);
            }
            return;
        }
        self.say_problem(None);
        self.ivars().waits.set(true);
        self.arrange();
        self.ask(Call::Set { automation }, move |me, answer| {
            me.ivars().waits.set(false);
            match answer {
                Ok(Answer::List(listed)) => me.saved(listed, &sent),
                Ok(_) => me.arrange(),
                Err(why) => {
                    me.arrange();
                    me.say_problem(Some(&why.0));
                }
            }
        });
    }

    fn saved(&self, listed: AutomationList, sent: &Draft) {
        let ivars = self.ivars();
        ivars.list_revision.set(ivars.list_revision.get().wrapping_add(1));
        ivars.new.set(false);
        ivars.saved.take();
        // Keep the live form (including focus) if typing continued while the request was in flight.
        acknowledge(&mut ivars.draft.borrow_mut(), sent);
        self.keep(ivars.draft.borrow().clone());
        if let Some(form) = ivars.form.borrow().as_ref() {
            form.saved();
        }
        self.listed(listed);
        self.arrange();
        if sent.templated.is_some() {
            self.show_history();
        }
        ivars.shared.changed();
    }

    fn change(&self, call: Call) {
        self.ask(call, |me, answer| match answer {
            Ok(_) => me.ivars().shared.changed(),
            Err(why) => {
                me.settle_switch();
                me.tell(t("Das hat der Server nicht ausgeführt"), &why.0);
            }
        });
    }

    fn tell(&self, message: &str, detail: &str) {
        if let Some(window) = self.ivars().window.window() {
            Alert::new(self.mtm(), message)
                .warning()
                .informative(detail)
                .button(t("OK"), Role::Plain)
                .sheet(&window, |_| {});
        }
    }

    fn as_text_delegate(&self) -> &ProtocolObject<dyn NSTextViewDelegate> {
        ProtocolObject::from_ref(self)
    }

    fn as_field_delegate(&self) -> &ProtocolObject<dyn NSTextFieldDelegate> {
        ProtocolObject::from_ref(self)
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
