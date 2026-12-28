//! The tab of an automation (E593): what runs and when, "Jetzt ausführen", and its runs below. A change counts once the
//! user saves it; what is not saved yet stays with the app until then.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{self, Rc};
use std::time::Duration;

use ide_automations::Run;
use ide_automations::wire::{AutomationList, Call, ListedAutomation};
use ide_core::explain::Explained;
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::style;
use ide_ui_common::util::{flipped, guarded, pin_edges};
use ide_ui_common::workspace_host::{TabId, TabKind, Tabs, Workspace};
use ide_ui_settings::form as page;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControlTextEditingDelegate, NSScrollView, NSTextDelegate, NSTextFieldDelegate, NSTextViewDelegate, NSView,
};
use objc2_foundation::{NSNotification, NSObjectNSDelayedPerforming, NSObjectProtocol, NSSize};
use serde::{Deserialize, Serialize};
use splat_i18n::{t, tf};

use crate::host::{Answer, Place, State, changed, host};
use crate::model::Draft;

mod form;
mod history;

use form::{About, Form};
use history::History;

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

/// What the layout keeps of the tab with `key`; none for a new automation nobody saved.
pub fn kept_tab(state: &State, key: &str) -> Option<KeptAutomation> {
    let id = key.strip_prefix("automation:")?;
    let is_new = |tab: &Retained<AutomationTab>| tab.ivars().id == id && tab.ivars().saved.borrow().is_none();
    let unsaved = state.tabs.live().iter().any(is_new) && state.drafts.borrow().contains_key(id);
    (!unsaved).then(|| KeptAutomation {
        automation: id.to_owned(),
    })
}

/// Opens the tab of `kept` that came back with the layout; whether it opened.
pub fn reopen(state: &Rc<State>, window: Workspace, kept: &KeptAutomation) -> bool {
    show(state, window, &kept.automation, false)
}

/// Opens the tab of a new automation.
pub(crate) fn add(state: &Rc<State>, window: Workspace) {
    show(state, window, &crate::new_id(), true);
}

/// Opens the tab of the automation `id`, or brings it to the front.
pub(crate) fn open(state: &Rc<State>, window: Workspace, id: &str) {
    show(state, window, id, false);
}

fn show(state: &Rc<State>, window: Workspace, id: &str, new: bool) -> bool {
    let key = tab_key(id);
    if window.select_tab(&key) {
        return true;
    }
    let tab = AutomationTab::new(state, window, id.to_owned(), new);
    let title = if new { t("Neue Automation") } else { t("Automation") };
    let Some(shown) = window.add_tab(TabKind::Automation, Some(key), title, Retained::into_super(tab.clone())) else {
        return false;
    };
    tab.ivars().tab.set(Some(shown));
    state.tabs.insert(state.tabs.next_id(), Weak::from_retained(&tab));
    tab.read();
    true
}

pub(crate) struct Ivars {
    state: rc::Weak<State>,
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

        #[unsafe(method(ideAutomationSave:))]
        fn save_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.save());
        }

        #[unsafe(method(ideAutomationRevert:))]
        fn revert_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.revert());
        }

        #[unsafe(method(ideAutomationRunNow:))]
        fn run_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let id = self.ivars().id.clone();
                self.change(Call::Run { id, once: crate::new_id() });
            });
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

        #[unsafe(method(ideAutomationRunSeen:))]
        fn seen_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(run) = self.run_of(sender) {
                    let id = self.ivars().id.clone();
                    self.change(Call::Seen { id, started: run.started });
                }
            });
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
    fn new(state: &Rc<State>, window: Workspace, id: String, new: bool) -> Retained<AutomationTab> {
        let mtm = window.mtm();
        let ivars = Ivars {
            state: Rc::downgrade(state),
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
        };
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let tab: Retained<AutomationTab> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(ivars)), init] };
        let document = flipped(mtm);
        document.setTranslatesAutoresizingMaskIntoConstraints(false);
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&document));
        document
            .widthAnchor()
            .constraintEqualToAnchor(&scroll.contentView().widthAnchor())
            .setActive(true);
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

    /// Shows `views` in place of what the tab showed, centred in its width.
    fn fill(&self, views: &[Retained<NSView>]) {
        let Some(document) = self.ivars().document.get() else {
            return;
        };
        for old in document.subviews().iter() {
            old.removeFromSuperview();
        }
        let content = page::page(self.mtm(), &page::stack(self.mtm(), views));
        ide_ui_common::scale::follow(&content);
        document.addSubview(&content);
        ide_ui_common::util::auto_layout(&[&content]);
        ide_ui_common::util::activate([
            content
                .topAnchor()
                .constraintEqualToAnchor_constant(&document.topAnchor(), style::space::L),
            content.bottomAnchor().constraintEqualToAnchor(&document.bottomAnchor()),
            content
                .centerXAnchor()
                .constraintEqualToAnchor(&document.centerXAnchor()),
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
        self.ask(Call::List {}, |me, answer| match answer {
            Ok(Answer::List(listed)) => me.listed(listed),
            Ok(_) => {}
            Err(why) if me.ivars().form.borrow().is_none() => me.say(&why.0),
            Err(_) => {}
        });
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
                    let kept = (ivars.state.upgrade()).and_then(|state| state.drafts.borrow().get(&ivars.id).cloned());
                    self.edit(kept.unwrap_or(saved));
                }
            }
            None => {
                let workspace = self.place().map(|place| place.workspace).unwrap_or_default();
                if ivars.draft.borrow().is_none() {
                    self.edit(Draft::new(ivars.id.clone(), workspace, agent, soon));
                }
            }
        }
        self.name_tab();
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
        let about = {
            let listed = self.ivars().listed.borrow();
            let Some(listed) = listed.as_ref() else { return };
            About {
                new: self.ivars().new.get(),
                offset: listed.offset,
                agents: listed.agents.clone(),
                orders: listed.orders,
                on_this_mac: self.place().is_some_and(|place| place.server.is_none()),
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
        self.arrange();
    }

    /// Keeps `draft` as what the user has not saved yet; none forgets it.
    fn keep(&self, draft: Option<Draft>) {
        let ivars = self.ivars();
        let Some(state) = ivars.state.upgrade() else { return };
        let mut drafts = state.drafts.borrow_mut();
        match draft {
            Some(draft) => drafts.insert(ivars.id.clone(), draft),
            None => drafts.remove(&ivars.id),
        };
    }

    fn changed(&self) {
        if let Some(state) = self.ivars().state.upgrade() {
            changed(&state);
        }
    }

    fn arrange(&self) {
        let (form, draft) = (self.ivars().form.borrow(), self.ivars().draft.borrow());
        if let (Some(form), Some(draft)) = (form.as_ref(), draft.as_ref()) {
            let new = self.ivars().new.get();
            form.arrange(draft, (new || self.unsaved()) && !self.ivars().waits.get(), new);
        }
    }

    fn say_problem(&self, problem: Option<&str>) {
        if let Some(form) = self.ivars().form.borrow().as_ref() {
            form.say(problem);
        }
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
        self.edited();
        let made = self.ivars().draft.borrow().as_ref().map(Draft::automation);
        let automation = match made {
            Some(Ok(automation)) => automation,
            Some(Err(missing)) => return self.say_problem(Some(missing)),
            None => return,
        };
        self.say_problem(None);
        self.ivars().waits.set(true);
        self.arrange();
        self.ask(Call::Set { automation }, |me, answer| {
            me.ivars().waits.set(false);
            match answer {
                Ok(Answer::List(listed)) => me.saved(listed),
                Ok(_) => me.arrange(),
                Err(why) => {
                    me.arrange();
                    me.say_problem(Some(&why.0));
                }
            }
        });
    }

    fn saved(&self, listed: AutomationList) {
        let ivars = self.ivars();
        self.keep(None);
        ivars.new.set(false);
        ivars.saved.take();
        ivars.draft.take();
        self.listed(listed);
        self.changed();
    }

    fn change(&self, call: Call) {
        self.ask(call, |me, answer| match answer {
            Ok(_) => me.changed(),
            Err(why) => me.tell(t("Das hat der Server nicht ausgeführt"), &why.0),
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

    /// The runs the tab lists, the latest first.
    fn runs(&self) -> Vec<Run> {
        match &*self.ivars().runs.borrow() {
            Some(runs) => runs.clone(),
            None => self.entry().and_then(|entry| entry.last).into_iter().collect(),
        }
    }

    fn draw_history(&self) {
        if let Some(history) = self.ivars().history.get() {
            let entry = self.entry();
            let paused = self
                .ivars()
                .listed
                .borrow()
                .as_ref()
                .is_some_and(|listed| listed.paused);
            history.show(self, entry.as_ref(), paused, &self.runs());
        }
    }

    /// The run whose row the button `sender` is in.
    fn run_of(&self, sender: Option<&AnyObject>) -> Option<Run> {
        let place = ide_ui_common::build::place_of(sender)?;
        self.runs().into_iter().nth(place)
    }

    fn show_run(&self, run: &Run) {
        let window = self.ivars().window.id();
        let shown = (run.orders.first()).is_some_and(|order| host().show_order(window, &order.id))
            || (run.tab.as_ref()).is_some_and(|tab| host().show_tab(window, tab));
        if !shown {
            self.tell(
                t("Der Tab dieses Laufs ist nicht mehr offen"),
                t("Der nächste Lauf ersetzt den Tab des vorigen. Die Ausgabe bleibt im Verlauf."),
            );
        }
    }

    fn show_output(&self, started: u64) {
        let id = self.ivars().id.clone();
        let started = Some(started);
        self.ask(Call::Output { id, started }, |me, answer| match answer {
            Ok(Answer::Run(run)) => me.show_text(&run.output),
            Ok(_) => {}
            Err(why) => me.tell(t("Das hat der Server nicht ausgeführt"), &why.0),
        });
    }

    fn show_text(&self, output: &str) {
        let Some(window) = self.ivars().window.window() else {
            return;
        };
        let mtm = self.mtm();
        let text = if output.trim().is_empty() {
            t("Keine Ausgabe.")
        } else {
            output
        };
        let font = style::mono(style::SMALL);
        let field = ide_ui_common::alert::text::field(mtm, NSSize::new(480.0, 260.0), &font, text, Some(t("Ausgabe")));
        let name = self.entry().map(|entry| entry.automation.name).unwrap_or_default();
        Alert::new(mtm, &tf("Ausgabe von „{}“", &[&name]))
            .accessory(&field)
            .button(t("OK"), Role::Plain)
            .sheet(&window, |_| {});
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
