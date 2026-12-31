//! The tab with the automations of every project the central workspace sees and with its own: its reports and reminders
//! are proposed, switched, run, changed and removed here, those of a project open there.

mod sheet;
mod views;

use std::cell::{Cell, OnceCell, RefCell};
use std::time::{SystemTime, UNIX_EPOCH};

use ide_automations::wire::ListedAutomation;
use ide_automations::{Automation, Work};
use ide_central::model::plans::{self as model, PlanDraft};
use ide_central::model::{Line, Tone};
use ide_central::wire::{AutomationPlace, Call, EntryPlace, Plans};
use ide_core::explain::Explained;
use ide_ui_common::alert::confirm_delete;
use ide_ui_common::build::place_of;
use ide_ui_common::panel::{announce, out_of_view, watch_view};
use ide_ui_common::style::space;
use ide_ui_common::util::{Observation, activate, auto_layout, guarded, observe, pin_edges};
use ide_ui_common::workspace_host::Workspace;
use ide_ui_settings::form;
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{
    NSControl, NSLayoutConstraintOrientation, NSLineBreakMode, NSMenuItem, NSScrollView, NSStackView, NSTextField,
    NSView, NSWindow,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSString, NSUUID};
use splat_i18n::{t, tf};

use crate::host::{ask, host};
use crate::log::Log;

/// The least width the rows keep before the tab scrolls sideways.
const LEAST: f64 = 360.0;

pub(crate) struct Ivars {
    window: Workspace,
    document: OnceCell<Retained<NSView>>,
    plans: RefCell<Option<Plans>>,
    problem: RefCell<Option<String>>,
    /// It shows that the server is away.
    drawn_away: Cell<bool>,
    /// The own automation to bring into view once it is there.
    sought: RefCell<Option<String>>,
    /// Counts what was asked, so an answer that was overtaken shows nothing.
    asked: Cell<u64>,
    changes: OnceCell<Vec<Observation>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `PlansView` does not implement Drop; objc2 drops its ivars.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralPlans"]
    #[ivars = Ivars]
    pub(crate) struct PlansView;

    unsafe impl NSObjectProtocol for PlansView {}

    impl PlansView {
        #[unsafe(method(idePlanSwitch:))]
        fn switch_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(entry) = self.own(sender) {
                    let on = form::is_on(sender);
                    self.act(Call::SwitchPlan { plan: entry.automation.id, on });
                }
            });
        }

        #[unsafe(method(idePlanRun:))]
        fn run_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(entry) = self.own(sender) {
                    self.act(Call::RunPlan { plan: entry.automation.id });
                }
            });
        }

        #[unsafe(method(idePlanChange:))]
        fn change_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(entry) = self.own(sender) {
                    self.edit(&entry.automation, if entry.waits { sheet::Way::Agree } else { sheet::Way::Change });
                }
            });
        }

        #[unsafe(method(idePlanRemove:))]
        fn remove_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(entry) = self.own(sender) {
                    self.remove(&entry);
                }
            });
        }

        #[unsafe(method(idePlanRead:))]
        fn read_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(entry) = self.own(sender) {
                    self.read_run(&entry);
                }
            });
        }

        #[unsafe(method(idePlanSeen:))]
        fn seen_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(entry) = self.own(sender) {
                    self.see(&entry);
                }
            });
        }

        #[unsafe(method(idePlanTemplate:))]
        fn template_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let template = place_of(sender)
                    .and_then(|place| self.ivars().plans.borrow().as_ref()?.templates.get(place).cloned());
                if let Some(template) = template {
                    let automation = Automation { on: true, ..template.automation };
                    self.edit(&automation, sheet::Way::SetUp);
                }
            });
        }

        #[unsafe(method(idePlanServers:))]
        fn servers_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().show_servers());
        }

        #[unsafe(method(idePlanRemind:))]
        fn remind_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let id = NSUUID::UUID().UUIDString().to_string();
                self.show_sheet(PlanDraft::reminder(id, now()), sheet::Way::SetUp);
            });
        }

        #[unsafe(method(idePlanOpen:))]
        fn open_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(line) = place_of(sender).and_then(|place| self.of_project(place)) {
                    host().open(self.ivars().window.id(), &line);
                }
            });
        }
    }
);

impl PlansView {
    pub(crate) fn new(mtm: MainThreadMarker, window: Workspace) -> Retained<PlansView> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            document: OnceCell::new(),
            plans: RefCell::default(),
            problem: RefCell::default(),
            drawn_away: Cell::default(),
            sought: RefCell::default(),
            asked: Cell::default(),
            changes: OnceCell::new(),
        });
        // SAFETY: NSView's plain initializer, called once on the newly allocated view.
        let this: Retained<PlansView> = unsafe { msg_send![super(this), init] };
        this.setFrame(ide_ui_common::style::START_FRAME);
        this.build(mtm);
        let me = Weak::from(&*this);
        let read = move || {
            if let Some(me) = me.load() {
                me.read();
            }
        };
        let follow = |name: &str| {
            let read = read.clone();
            observe(mtm, &NSString::from_str(name), None, move |_: &NSNotification| read())
        };
        let changes = vec![follow(crate::PLANS_CHANGED), follow(crate::CHANGED)];
        let _ = this.ivars().changes.set(changes);
        watch_view(&this, read, None);
        this.draw();
        this
    }

    fn build(&self, mtm: MainThreadMarker) {
        let document = ide_ui_common::util::flipped(mtm);
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&document));
        self.addSubview(&scroll);
        auto_layout(&[&document, &scroll]);
        pin_edges(&scroll, self);
        let clip = scroll.contentView();
        // Below the least width of a row the user scrolls to both edges.
        let width = document.widthAnchor().constraintEqualToAnchor(&clip.widthAnchor());
        width.setPriority(999.0);
        activate([
            document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
            document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
            width,
        ]);
        let _ = self.ivars().document.set(document);
    }

    /// Reads the automations, while the tab is in view.
    pub(crate) fn read(&self) {
        if host().is_away() {
            // Another server may have the central workspace afterwards, with automations of its own.
            self.ivars().plans.take();
            return self.draw();
        }
        if !out_of_view(self) {
            self.ask(Call::Plans {}, None);
        }
    }

    /// Asks `call` and shows its answer; one that fails says why, and what the server has by then is read.
    fn act(&self, call: Call) {
        self.forget_problem();
        self.ask(call, Some(PlansView::fail));
    }

    fn ask(&self, call: Call, failed: Option<fn(&PlansView, String)>) {
        let ivars = self.ivars();
        let turn = ivars.asked.get() + 1;
        ivars.asked.set(turn);
        let me = Weak::from(self);
        ask(call, move |answer: Result<Plans, Explained>| {
            let Some(me) = me.load() else { return };
            match (answer, failed) {
                (Ok(plans), _) => me.take(turn, plans),
                (Err(why), Some(failed)) => failed(&me, why.0),
                (Err(why), None) if me.ivars().plans.borrow().is_none() => {
                    me.ivars().problem.replace(Some(why.0));
                    me.draw();
                }
                (Err(why), None) => ide_core::diag::report("reading the automations of every project", why),
            }
        });
    }

    fn forget_problem(&self) {
        if self.ivars().problem.take().is_some() {
            self.draw();
        }
    }

    fn fail(&self, why: String) {
        announce(self.mtm(), &why);
        self.ivars().problem.replace(Some(why));
        self.draw();
        // The switches go back to what the server says, below the reason.
        let turn = self.ivars().asked.get() + 1;
        self.ivars().asked.set(turn);
        let me = Weak::from(self);
        ask(Call::Plans {}, move |answer: Result<Plans, Explained>| {
            if let (Some(me), Ok(plans)) = (me.load(), answer) {
                me.take(turn, plans);
            }
        });
    }

    fn take(&self, turn: u64, plans: Plans) {
        if self.ivars().asked.get() != turn {
            return;
        }
        let plans = Some(plans);
        // A menu that is open belongs to what is drawn.
        if *self.ivars().plans.borrow() != plans || self.ivars().drawn_away.get() {
            if self.ivars().plans.replace(plans).is_none() {
                self.ivars().problem.take();
            }
            self.draw();
        }
        self.show_sought();
    }

    /// Brings the own automation `plan` into view, once it was read.
    pub(crate) fn reveal(&self, plan: &str) {
        self.ivars().sought.replace(Some(plan.to_owned()));
        self.show_sought();
    }

    fn show_sought(&self) {
        let sought = self.ivars().sought.borrow().clone();
        let Some((sought, document)) = sought.zip(self.ivars().document.get()) else {
            return;
        };
        let row = views::find(document, &views::row_id(&sought));
        if let Some(row) = row {
            self.ivars().sought.replace(None);
            self.layoutSubtreeIfNeeded();
            row.scrollRectToVisible(row.bounds());
        }
    }

    fn draw(&self) {
        let Some(document) = self.ivars().document.get() else {
            return;
        };
        self.ivars().drawn_away.set(host().is_away());
        let views = views::of(self);
        crate::focus::keeping(document, || self.lay(document, &views));
    }

    fn lay(&self, document: &NSView, views: &[Retained<NSView>]) {
        for old in document.subviews().iter() {
            old.removeFromSuperview();
        }
        let content = sections(self.mtm(), views);
        ide_ui_common::scale::follow(&content);
        document.addSubview(&content);
        auto_layout(&[&content]);
        activate([
            content.widthAnchor().constraintGreaterThanOrEqualToConstant(LEAST),
            (content.topAnchor()).constraintEqualToAnchor_constant(&document.topAnchor(), space::L),
            (content.bottomAnchor()).constraintEqualToAnchor_constant(&document.bottomAnchor(), -space::L),
            (content.leadingAnchor()).constraintEqualToAnchor_constant(&document.leadingAnchor(), space::L),
            (content.trailingAnchor()).constraintEqualToAnchor_constant(&document.trailingAnchor(), -space::L),
        ]);
    }

    /// The own automation whose control or menu item `sender` is.
    fn own(&self, sender: Option<&AnyObject>) -> Option<ListedAutomation> {
        let plans = self.ivars().plans.borrow();
        let own = &plans.as_ref()?.own;
        let named = sender
            .and_then(|sender| sender.downcast_ref::<NSMenuItem>())
            .and_then(NSMenuItem::representedObject)
            .and_then(|id| id.downcast::<NSString>().ok());
        match named {
            // A menu may be open while the list changes under it.
            Some(id) => own.iter().find(|entry| entry.automation.id == id.to_string()).cloned(),
            None => own.get(place_of(sender)?).cloned(),
        }
    }

    /// The automation of a project at `place`, counted over all of them, as an entry that opens there.
    fn of_project(&self, place: usize) -> Option<Line> {
        let plans = self.ivars().plans.borrow();
        let all = plans.as_ref()?.projects.iter();
        let (project, entry) = all
            .flat_map(|project| project.automations.iter().map(|entry| (&project.project, entry)))
            .nth(place)?;
        let automation = AutomationPlace {
            automation: entry.automation.id.clone(),
            name: entry.automation.name.clone(),
            run: None,
        };
        Some(Line {
            id: format!("plan:{}", entry.automation.id),
            symbol: "clock",
            state: String::new(),
            tone: Tone::Quiet,
            title: entry.automation.name.clone(),
            project: project.name.clone(),
            detail: String::new(),
            when: None,
            offer: None,
            place: EntryPlace {
                workspace: project.workspace.clone(),
                project: project.name.clone(),
                automation: Some(automation),
                ..EntryPlace::default()
            },
        })
    }

    fn edit(&self, automation: &Automation, way: sheet::Way) {
        match PlanDraft::of(automation, now()) {
            Some(mut draft) => {
                draft.on |= way == sheet::Way::Agree;
                self.show_sheet(draft, way);
            }
            None => self.fail(
                t("Diese Automation stammt aus einer neueren Version und lässt sich hier nicht ändern.").to_owned(),
            ),
        }
    }

    fn show_sheet(&self, draft: PlanDraft, way: sheet::Way) {
        let me = Weak::from(self);
        let taken = move |plans: Option<Plans>| {
            let Some(me) = me.load() else { return };
            match plans {
                Some(plans) => {
                    me.forget_problem();
                    let turn = me.ivars().asked.get() + 1;
                    me.ivars().asked.set(turn);
                    me.take(turn, plans);
                }
                None => me.read(),
            }
        };
        if let Some(window) = self.free_window() {
            sheet::show(&window, draft, way, Box::new(taken));
        }
    }

    fn free_window(&self) -> Option<Retained<NSWindow>> {
        self.window().filter(|window| window.attachedSheet().is_none())
    }

    fn remove(&self, entry: &ListedAutomation) {
        let Some(window) = self.free_window() else { return };
        let automation = &entry.automation;
        let is_reminder = matches!(automation.work, Work::Reminder { .. });
        let title = tf("„{}“ entfernen?", &[&automation.name]);
        let detail = if is_reminder {
            t("Du wirst daran nicht mehr erinnert. Das lässt sich nicht widerrufen.")
        } else {
            t("Der Bericht läuft nicht mehr, und seine Ergebnisse werden gelöscht. Das lässt sich nicht widerrufen.")
        };
        let (me, plan) = (Weak::from(self), automation.id.clone());
        confirm_delete(&window, &title, detail, t("Entfernen"), move || {
            if let Some(me) = me.load() {
                me.act(Call::RemovePlan { plan });
            }
        });
    }

    /// Shows what the last run brought, or the one the user has not seen, which counts as seen then.
    fn read_run(&self, entry: &ListedAutomation) {
        let run = model::unseen(entry).or(entry.last.as_ref());
        if let Some((run, window)) = run.zip(self.free_window()) {
            crate::log::show(&window, Log::of_plan(&entry.automation, run));
            self.see(entry);
        }
    }

    fn see(&self, entry: &ListedAutomation) {
        if let Some(run) = model::unseen(entry) {
            self.act(Call::SeePlan {
                plan: entry.automation.id.clone(),
                started: run.started,
            });
        }
    }
}

/// Shows the own automation `plan` in the tab that `window` has in front.
pub(crate) fn reveal(window: &NSWindow, plan: &str) {
    let view = window.contentView().and_then(|content| shown(&content));
    if let Some(view) = view {
        view.reveal(plan);
    }
}

/// The tab of the automations in `view`.
pub(crate) fn shown(view: &NSView) -> Option<Retained<PlansView>> {
    match view.downcast_ref::<PlansView>() {
        Some(found) => Some(found.retain()),
        None => view.subviews().iter().find_map(|part| shown(&part)),
    }
}

/// `views` as the sections of a page, the groups and texts as wide as it.
fn sections(mtm: MainThreadMarker, views: &[Retained<NSView>]) -> Retained<NSStackView> {
    let stack = form::stack(mtm, views);
    for view in views {
        match view.downcast_ref::<NSTextField>() {
            Some(text) if text.cell().is_some_and(|cell| cell.wraps()) => form::wrap_at_own_width(text),
            Some(heading) => {
                heading.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                heading.setAllowsExpansionToolTips(true);
                heading.setContentCompressionResistancePriority_forOrientation(
                    1.0,
                    NSLayoutConstraintOrientation::Horizontal,
                );
            }
            None if view.downcast_ref::<NSControl>().is_some() => continue,
            None => {}
        }
        (view.widthAnchor())
            .constraintEqualToAnchor(&stack.widthAnchor())
            .setActive(true);
    }
    stack
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
