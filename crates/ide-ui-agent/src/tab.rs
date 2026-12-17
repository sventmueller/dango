//! One agent tab: its session, the views showing it, and how session events reach them.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use ide_session::Handle;
use ide_thread::{Change, Status, Thread, ThreadId};
use ide_ui_common::workspace_host::AgentStatus;
use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBitmapImageRep, NSColor, NSEvent, NSLayoutConstraint, NSStackView, NSView};
use objc2_foundation::{NSNotificationCenter, NSObjectProtocol, NSRect};
use splat_i18n::t;

use super::AgentKey;
use super::acp::{Agent, AgentLook};
use super::composer::Composer;
use super::header::Header;
use super::model::State;
use super::source::{Problem, Resume, Source};
use super::status::StatusLine;
use super::target::AgentTarget;
use super::timeline::Timeline;
use super::{overlay, ui};
use ide_ui_common::util::{FlagGuard, activate, auto_layout, guarded, main_soon};
use ide_ui_common::workspace_host::{Notices, TabDecor, TabId, TabKind, Tabs, Workspace};
#[cfg(feature = "selftest")]
mod selftest_probe;

/// The room on either side of the conversation, which takes the rest of the tab's width.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub const SIDE_MARGIN: f64 = 16.0;
/// The widest the composer gets; it stands in the middle below a wider conversation.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub const INPUT_WIDTH: f64 = 852.0;
/// The room between the composer and the conversation's edges.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub const INPUT_INSET: f64 = 14.0;
/// How strongly the composer fills the conversation's width up to `INPUT_WIDTH`: above the content's hugging and the
/// holding priority of the window's content, below the sidebar's, so a wide window neither narrows nor moves it.
const FILL_PRIORITY: f32 = 255.0;

pub(crate) struct RootIvars {
    key: AgentKey,
    /// The state that holds the agent tabs.
    agents: std::rc::Weak<crate::State>,
    /// A picture of the view is being taken, which draws it instead of showing its layer's colour.
    picturing: Cell<bool>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `AgentRoot` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentRoot"]
    #[ivars = RootIvars]
    pub(crate) struct AgentRoot;

    unsafe impl NSObjectProtocol for AgentRoot {}

    impl AgentRoot {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            guarded((), || {
                NSColor::textBackgroundColor().setFill();
                objc2_app_kit::NSBezierPath::fillRect(self.bounds());
            });
        }

        /// A colour of the layer costs nothing; a drawn one costs a backing store of the whole tab, kept while hidden.
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            !self.ivars().picturing.get()
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            guarded((), || {
                if let Some(layer) = self.layer() {
                    layer.setBackgroundColor(Some(&NSColor::textBackgroundColor().CGColor()));
                }
            });
        }

        #[unsafe(method(cacheDisplayInRect:toBitmapImageRep:))]
        fn cache_display(&self, rect: NSRect, bitmap: &NSBitmapImageRep) {
            let _picturing = guarded(None, || Some(FlagGuard::raise(&self.ivars().picturing)));
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let () = unsafe { msg_send![super(self), cacheDisplayInRect: rect, toBitmapImageRep: bitmap] };
        }

        /// A click on the composer's card that no control in it took, such as on its margin, goes into its text.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let taken = guarded(false, || {
                let tab = self.ivars().agents.upgrade().and_then(|agents| agents.tab(self.ivars().key));
                let Some(tab) = tab else {
                    return false;
                };
                let card = &tab.composer.card;
                let inside = card.convertPoint_fromView(event.locationInWindow(), None);
                if !objc2_foundation::NSPointInRect(inside, card.bounds()) {
                    return false;
                }
                tab.focus_composer();
                true
            });
            if !taken {
                // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
                let () = unsafe { msg_send![super(self), mouseDown: event] };
            }
        }

        /// A tab that leaves its window for good was closed: its session ends with it. One whose window went as its
        /// workspace stayed off screen is still open and keeps its session.
        #[unsafe(method(viewDidMoveToWindow))]
        fn did_move_to_window(&self) {
            guarded((), || {
                if self.window().is_some() {
                    return;
                }
                let key = self.ivars().key;
                main_soon(move || {
                    let state = crate::host::state();
                    if state.tab(key).is_some_and(|tab| tab.root.window().is_none() && !tab.still_open()) {
                        super::remove(&state, key);
                    }
                });
            });
        }
    }
);

/// An agent tab: one session with an agent, its timeline and its composer.
pub struct AgentTab {
    /// The tab's number, which the app's registry of agent tabs keeps it under.
    pub key: AgentKey,
    /// The agent the tab runs, for good.
    pub(super) agent: Agent,
    pub(super) mtm: MainThreadMarker,
    pub(super) controller: Workspace,
    pub(super) tab_id: std::cell::Cell<Option<TabId>>,
    pub(super) cwd: PathBuf,
    pub(super) thread_id: ThreadId,
    pub(super) target: Retained<AgentTarget>,
    pub(super) root: Retained<AgentRoot>,
    pub(super) header: Header,
    pub(super) timeline: Timeline,
    pub(super) composer: Composer,
    pub(super) status: StatusLine,
    pub(super) problem_holder: Retained<NSView>,
    pub(super) trust_note: super::tab_trust::TrustNote,
    /// The bar that offers the review of the last turn's changes (E356).
    #[cfg(feature = "checkpoints")]
    pub(crate) turn_bar: crate::checkpoint::review::TurnBar,
    pub(super) queue_view: Retained<NSStackView>,
    pub(super) state: RefCell<State>,
    /// What the window last read of the session.
    pub(super) in_window: super::refresh::Shown,
    pub(super) parking: super::tab_parking::Parking,
    pub(super) plan_plus: super::plan_plus::PlanPlus,
    pub(super) attention: super::attention::Attention,
    pub(super) menus: super::menus::Menus,
    pub(super) overlays: super::dialogs::Overlays,
    /// The tab itself, for what holds on to it without keeping it open, such as its overlay.
    pub(super) me: RefCell<std::rc::Weak<AgentTab>>,
    /// The state that holds the agent tabs.
    pub(super) agents: std::rc::Weak<crate::State>,
    /// The tabs that show the output of a background task, by task id.
    pub(super) outputs: RefCell<std::collections::HashMap<String, Weak<super::output_tab::OutputTab>>>,
    pub(super) launcher: super::tab_session::Launcher,
    /// The action in progress while Codex Remote Control starts or moves its thread.
    pub(super) codex_remote: super::codex::remote::CodexRemote,
    /// Lays the tab out anew when the user changes the text size.
    text_size: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
}

impl Drop for AgentTab {
    fn drop(&mut self) {
        if let Some(observer) = self.text_size.take() {
            // SAFETY: An observer this center handed out.
            unsafe { NSNotificationCenter::defaultCenter().removeObserver(observer.as_ref()) };
        }
    }
}

impl AgentTab {
    /// The state that holds the agent tabs, while the app runs.
    pub(crate) fn agents(&self) -> Option<Rc<crate::State>> {
        self.agents.upgrade()
    }

    /// Whether the workspace still holds the tab, as it does while the window of a workspace off screen went.
    fn still_open(&self) -> bool {
        self.tab_id.get().is_some_and(|tab| self.controller.holds_tab(tab))
    }

    /// A new tab in the workspace's base path running `agent`, not started yet; `state` holds the agent tabs.
    pub(crate) fn open(
        controller: &Workspace,
        state: &Rc<crate::State>,
        agent: Agent,
        resume: Option<Resume>,
    ) -> Option<Rc<AgentTab>> {
        let cwd = controller.project_root().or_else(|| controller.project())?;
        AgentTab::open_in(controller, state, agent, cwd, resume)
    }

    /// A new tab of the workspace running `agent` in `cwd`, not started yet.
    pub(crate) fn open_in(
        controller: &Workspace,
        state: &Rc<crate::State>,
        agent: Agent,
        cwd: PathBuf,
        resume: Option<Resume>,
    ) -> Option<Rc<AgentTab>> {
        let thread_id = resume.as_ref().and_then(|r| r.thread.clone()).unwrap_or_default();
        let thread = Thread::new(thread_id, agent.id(), &cwd);
        let tab = AgentTab::shared(AgentTab::build(controller, state, agent, cwd, thread, Source::Idle));
        let bookmarked = crate::agent_panel::is_bookmarked_in(state, &tab.thread_id);
        tab.state.borrow_mut().opened(resume, bookmarked);
        crate::agent_panel::read_past(state, &tab.cwd);
        tab.add_to_window(state, controller);
        Some(tab)
    }

    /// A tab in `controller`'s window on `thread` of `agent` in `cwd`, whose session `source` runs; `agents` holds the
    /// agent tabs and the app's session registry.
    pub(super) fn build(
        controller: &Workspace,
        agents: &Rc<crate::State>,
        agent: Agent,
        cwd: PathBuf,
        thread: Thread,
        source: Source,
    ) -> AgentTab {
        let mtm = controller.mtm();
        let thread_id = thread.id().clone();
        let thread = Arc::new(thread);
        let (key, sessions) = agents.admit();

        let target = AgentTarget::new(mtm, key, agents);
        let this = AgentRoot::alloc(mtm).set_ivars(RootIvars {
            key,
            agents: Rc::downgrade(agents),
            picturing: Cell::new(false),
        });
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let root: Retained<AgentRoot> = unsafe { msg_send![super(this), init] };
        let header = Header::new(mtm, &target);
        let abilities = crate::timeline::Abilities::of(&agent, matches!(source, Source::Driven(_)));
        let timeline = Timeline::new(
            mtm,
            key,
            &target,
            thread.clone(),
            cwd.clone(),
            abilities,
            agents.figures.clone(),
        );
        let field = super::field::ComposeField::build(
            mtm,
            super::field::ComposerSetup {
                cwd: cwd.clone(),
                workspace: Some(controller.id()),
                return_sends: true,
                placeholder: t("⌘Esc zum Fokussieren oder Verlassen").to_string(),
                outside_as_files: false,
                markdown: false,
            },
            super::composer::GROWS,
            timeline.inputs().borrow().pictures.clone(),
            crate::host::host().dictation(mtm),
        );
        let composer = Composer::new(mtm, field, &target);
        let mic = composer.field.mic.as_ref();
        let status = StatusLine::new(mtm, key, &agents.context_gauges, mic.map(|mic| &*mic.line));
        if let Some(mic) = mic {
            let tabs = Rc::downgrade(agents);
            let notice = move |text: &str| {
                let controller = (tabs.upgrade())
                    .and_then(|tabs| tabs.tab(key))
                    .and_then(|tab| tab.controller());
                controller.inspect(|controller| controller.show_notice(text)).is_some()
            };
            crate::host::host().dictate_into(mic, &composer.field.text_view, Rc::new(notice));
        }
        let problem_holder = NSView::new(mtm);
        let trust_note = super::tab_trust::TrustNote::new(mtm, &target);
        let queue_view = ui::column(mtm, 4.0, &[]);
        // ACP agents take the user's last picks once their session runs.
        let choice = if matches!(agent, Agent::Claude) {
            super::choices::of(agent.id())
        } else {
            crate::AgentChoice::default()
        };
        let state = RefCell::new(State::new(&agent, source, thread, choice));
        let tab = AgentTab {
            key,
            mtm,
            controller: *controller,
            tab_id: std::cell::Cell::new(None),
            cwd,
            thread_id,
            target,
            root,
            header,
            timeline,
            composer,
            status,
            problem_holder,
            trust_note,
            #[cfg(feature = "checkpoints")]
            turn_bar: crate::checkpoint::review::TurnBar::new(mtm),
            queue_view,
            agent,
            state,
            in_window: super::refresh::Shown::default(),
            parking: super::tab_parking::Parking::default(),
            plan_plus: super::plan_plus::PlanPlus::default(),
            attention: super::attention::Attention::default(),
            menus: super::menus::Menus::default(),
            overlays: super::dialogs::Overlays::default(),
            me: RefCell::new(std::rc::Weak::new()),
            agents: Rc::downgrade(agents),
            outputs: RefCell::default(),
            launcher: super::tab_session::Launcher::new(sessions),
            codex_remote: super::codex::remote::CodexRemote::default(),
            text_size: RefCell::new(None),
        };
        tab.lay_out();
        tab
    }

    /// `tab` shared, knowing itself.
    pub(super) fn shared(tab: AgentTab) -> Rc<AgentTab> {
        let tab = Rc::new(tab);
        *tab.me.borrow_mut() = Rc::downgrade(&tab);
        let hooks: std::rc::Weak<AgentTab> = Rc::downgrade(&tab);
        tab.composer.field.set_hooks(hooks);
        tab.timeline.table.set_tab(Rc::downgrade(&tab));
        #[cfg(feature = "checkpoints")]
        tab.turn_bar.attach(Rc::downgrade(&tab));
        *tab.text_size.borrow_mut() = Some(crate::text_size::follow(&tab));
        crate::timeline::Timeline::watch(&tab);
        super::compose::OutboxFile::restore(&tab);
        tab
    }

    fn lay_out(&self) {
        let mtm = self.mtm;
        let root: &NSView = &self.root;
        let line = ui::separator(mtm);
        let column = NSView::new(mtm);
        column.setTranslatesAutoresizingMaskIntoConstraints(false);
        let bottom = ui::column(
            mtm,
            6.0,
            &[
                #[cfg(feature = "checkpoints")]
                self.turn_bar.view(),
                &self.queue_view,
                &self.composer.field.suggestions.view,
                self.trust_note.view(),
                &self.composer.card,
                &self.status.view,
            ],
        );
        self.status.view.setEdgeInsets(objc2_foundation::NSEdgeInsets {
            top: 0.0,
            left: 4.0,
            bottom: 0.0,
            right: 4.0,
        });
        for view in [&*self.header.view as &NSView, &line, &column] {
            root.addSubview(view);
        }
        for view in [self.timeline.view() as &NSView, &self.problem_holder, &bottom] {
            column.addSubview(view);
        }
        auto_layout(&[&self.problem_holder]);
        let scroll = self.timeline.view();
        let constraints: Vec<Retained<NSLayoutConstraint>> = vec![
            self.header.view.topAnchor().constraintEqualToAnchor(&root.topAnchor()),
            self.header
                .view
                .leadingAnchor()
                .constraintEqualToAnchor(&root.leadingAnchor()),
            self.header
                .view
                .trailingAnchor()
                .constraintEqualToAnchor(&root.trailingAnchor()),
            line.topAnchor()
                .constraintEqualToAnchor(&self.header.view.bottomAnchor()),
            line.leadingAnchor().constraintEqualToAnchor(&root.leadingAnchor()),
            line.trailingAnchor().constraintEqualToAnchor(&root.trailingAnchor()),
            column.topAnchor().constraintEqualToAnchor(&line.bottomAnchor()),
            column.bottomAnchor().constraintEqualToAnchor(&root.bottomAnchor()),
            column
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&root.leadingAnchor(), SIDE_MARGIN),
            column
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&root.trailingAnchor(), -SIDE_MARGIN),
            scroll.topAnchor().constraintEqualToAnchor(&column.topAnchor()),
            scroll.leadingAnchor().constraintEqualToAnchor(&column.leadingAnchor()),
            scroll
                .trailingAnchor()
                .constraintEqualToAnchor(&column.trailingAnchor()),
            scroll
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&bottom.topAnchor(), -6.0),
            self.problem_holder
                .centerXAnchor()
                .constraintEqualToAnchor(&scroll.centerXAnchor()),
            self.problem_holder
                .centerYAnchor()
                .constraintEqualToAnchor(&scroll.centerYAnchor()),
            self.problem_holder
                .widthAnchor()
                .constraintLessThanOrEqualToAnchor(&scroll.widthAnchor()),
        ];
        activate(constraints.into_iter().chain(input_constraints(&bottom, &column)));
    }

    /// Adds the tab to the window's tab bar and shows it as `state` has the app's part of it.
    pub(super) fn add_to_window(&self, state: &crate::State, controller: &Workspace) {
        let view: Retained<NSView> = self.root();
        let id = controller.add_tab(TabKind::Agent, Some(self.tab_key()), self.agent.name(), view);
        self.tab_id.set(id);
        if let Some(id) = id {
            controller.set_tab_tint(id, &self.agent.colour());
            if let Some(colors) = self.agent.four_colours() {
                controller.set_tab_four_colours(id, colors);
            }
        }
        self.composer.set_agent(self.agent.name());
        self.refresh_in(state);
    }

    /// The key the window's document tabs know the tab by.
    pub fn tab_key(&self) -> String {
        format!("agent:{}", self.key.get())
    }

    /// The view the window shows as the tab.
    pub fn root(&self) -> Retained<NSView> {
        Retained::into_super(self.root.clone())
    }

    /// The conversation's entries as the tab shows them.
    pub fn timeline(&self) -> &Timeline {
        &self.timeline
    }

    pub(crate) fn controller(&self) -> Option<Workspace> {
        self.controller.load()
    }

    pub(crate) fn belongs_to(&self, controller: &Workspace) -> bool {
        self.controller.is_open() && self.controller == *controller
    }

    /// The agent's id for the conversation, once it has one, which the restored state keeps (`KeptSession`).
    pub fn session_id(&self) -> Option<String> {
        let state = self.state.borrow();
        state
            .thread()
            .session()
            .map(str::to_string)
            .or_else(|| state.resume().map(|r| r.session.clone()))
    }

    /// The thread the session belongs to in the agents panel.
    pub fn thread_id(&self) -> &ThreadId {
        &self.thread_id
    }

    /// The folder the session works in: the workspace's base path.
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// Names the thread `title`, as the user would rename it, and shows it as `state` has the app's part of it.
    pub(crate) fn set_custom_title(&self, state: &crate::State, title: &str) {
        self.state.borrow_mut().set_custom_title(title.to_string());
        self.refresh_in(state);
    }

    /// The title the tab and the session list show.
    pub fn title(&self) -> String {
        self.state.borrow().title(&untitled(&self.agent))
    }

    pub fn snapshot(&self) -> Thread {
        self.state.borrow().thread().as_ref().clone()
    }

    /// The last state received by the UI, shared without copying its history.
    pub fn view_snapshot(&self) -> Arc<Thread> {
        self.state.borrow().thread().clone()
    }

    /// Why the session could not start or ended, in the user's words.
    pub fn problem_words(&self) -> Option<String> {
        self.state.borrow().problem().and_then(|p| p.words()).map(str::to_owned)
    }

    /// The window tab that shows it, once it has one.
    pub fn tab(&self) -> Option<TabId> {
        self.tab_id.get()
    }

    /// The running Claude session, if there is one.
    pub(crate) fn session(&self) -> Option<Handle> {
        self.state.borrow().source().session().filter(|s| !s.is_ended())
    }

    /// What the session is doing, as the tab's symbol and the agents panel show it.
    pub fn status(&self) -> Status {
        self.state.borrow().status()
    }

    /// Whether the tab is the one showing in its window.
    pub(crate) fn is_shown(&self) -> bool {
        self.root.window().is_some_and(|w| crate::in_view::in_front(&w)) && !self.root.isHiddenOrHasHiddenAncestor()
    }

    /// Brings the tab and its window to the front.
    pub fn select(&self) {
        if let Some(controller) = self.controller() {
            controller.select_tab(&self.tab_key());
            if let Some(window) = controller.window() {
                window.makeKeyAndOrderFront(None);
            }
        }
    }

    /// Resumes presentation and live labels after a background tab comes back into view.
    pub(crate) fn show_pending(&self) {
        self.parking.seen();
        if self.attention.seen() {
            self.refresh_tab_mark();
        }
        self.timeline.show_pending();
        self.attention.start_ticking(self);
        self.parking.wake_deferred(self);
    }

    /// Shows the head, the timeline, the composer and the status line at the text size the user chose.
    pub(crate) fn text_size_changed(&self) {
        self.header.text_size_changed();
        self.timeline.text_size_changed();
        self.composer.text_size_changed();
        self.status.text_size_changed();
        self.refresh_chips();
        self.refresh_queue();
    }

    /// Shows the thread as `snapshot` has it and reacts to how its status moved.
    pub(super) fn absorb(&self, snapshot: impl Into<Arc<Thread>>, changes: &[Change]) {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("agent update"));
        let Some(cx) = self.agents() else { return };
        let snapshot: Arc<Thread> = snapshot.into();
        let refresh = super::refresh::Refresh::of(&snapshot, changes);
        let before = self.state.borrow().status();
        let now = snapshot.status();
        if now != Status::Idle || snapshot.background().iter().any(|task| !task.status.is_final()) {
            self.parking.seen();
        }
        let delegated_before = delegates(self.state.borrow().thread());
        let delegated_now = delegates(&snapshot);
        let title_changed = snapshot.title() != self.state.borrow().thread().title();
        let (busy_before, compacting_before) = (self.state.borrow().busy(), self.state.borrow().compacting());
        self.state.borrow_mut().absorbed(snapshot.clone());
        super::menus::keep_confirmed(self);
        if before != now && now == Status::Idle && self.agent.is_acp() {
            super::acp::acp_apply_choice(self);
        }
        let (busy_now, compacting_now) = (self.state.borrow().busy(), self.state.borrow().compacting());
        let had_rows = self.timeline.count() > 0;
        self.timeline.inputs().borrow_mut().forget_answered(&snapshot, changes);
        self.timeline.apply(snapshot, changes);
        if refresh.controls
            || changes.is_empty()
            || title_changed
            || before != now
            || busy_before != busy_now
            || had_rows != (self.timeline.count() > 0)
        {
            self.refresh_in(&cx);
        } else if refresh.status {
            self.status
                .show(&cx, self.state.borrow().thread(), &self.launcher.account());
        }
        if refresh.plans {
            crate::plan::refresh_plan_docs(self, &cx);
        }
        if refresh.tool_ended
            && let Some(controller) = self.controller()
        {
            crate::host::host().tool_ended(controller.id(), &self.cwd);
        }
        self.plan_plus.moved(self);
        if before != now {
            self.attention.status_moved(self, before, now);
        }
        if delegated_before != delegated_now {
            self.refresh_tab_mark();
        }
        self.attention.work_moved(
            self,
            busy_before || delegated_before,
            busy_now || delegated_now,
            delegated_now,
        );
        if compacting_before != compacting_now {
            self.refresh_queue();
        }
        // A compaction outside a turn ends without a status of its own, which would leave the queue waiting (E286).
        if before == now && busy_before && !busy_now {
            self.send_queued();
        }
        if title_changed || before != now {
            self.persist();
        }
        if now != Status::Idle {
            self.attention.start_ticking(self);
        }
        if refresh.overview {
            self.refresh_work();
            if refresh.sessions
                && let Some(controller) = self.controller()
            {
                crate::agent_panel::refresh(&cx, &controller);
            }
            self.activity_changed();
        }
        crate::host::host().thread_changed(self);
    }

    /// Has the window read again what it shows of the session, its tab's title and mark, where that changed.
    pub(super) fn activity_changed(&self) {
        let now = (super::format::first_line(&self.title(), 32), self.agent_status());
        if self.in_window.moved(now)
            && let Some(controller) = self.controller()
        {
            controller.refresh_activity();
        }
    }

    /// Records the session in the thread index, which the past sessions read.
    pub(super) fn persist(&self) {
        let state = self.state.borrow();
        if state.thread().session().is_none() && state.thread().entries(&ide_thread::Lane::Main).is_empty() {
            return;
        }
        crate::agent_panel::record(
            ide_thread::IndexEntry::of(state.thread(), SystemTime::now()),
            state.thread().usage().subscription,
            state.custom_title().map(str::to_string),
        );
    }

    /// Takes in the bookmarks `state` read after the tab opened.
    pub(super) fn bookmarks_read(&self, state: &crate::State) {
        let on = crate::agent_panel::is_bookmarked_in(state, &self.thread_id);
        self.state.borrow_mut().set_bookmarked(on);
        self.header.set_bookmarked(on);
    }

    pub(crate) fn set_problem(&self, problem: Option<Problem>) {
        self.state.borrow_mut().set_problem(problem);
        self.refresh();
    }

    /// Shows that the session did not start, for `problem`.
    pub(super) fn start_failed(&self, problem: Problem) {
        let replaced = self.state.borrow_mut().failed(problem);
        replaced.end();
        self.refresh();
    }

    /// Brings the head, the composer, the status line and the overlays up to date with the state.
    pub(crate) fn refresh(&self) {
        if let Some(cx) = self.agents() {
            self.refresh_in(&cx);
        }
    }

    /// `refresh` with the plan's usage and the context breakdown that `cx` keeps.
    pub(crate) fn refresh_in(&self, cx: &crate::State) {
        let (problem, thread, title) = {
            let state = self.state.borrow();
            (
                state.problem().cloned(),
                state.thread().clone(),
                state.title(&untitled(&self.agent)),
            )
        };
        self.header.set_title(&title);
        self.header.set_bookmarked(self.state.borrow().bookmarked());
        self.refresh_remote();
        self.refresh_work();
        if let (Some(controller), Some(tab)) = (self.controller(), self.tab_id.get()) {
            controller.set_tab_title(tab, &super::format::first_line(&title, 32));
        }
        if matches!(self.agent, Agent::Claude)
            && let Some(session) = self.session()
        {
            super::usage::fetch(cx, &session, &self.launcher.account());
        }
        self.status.show(cx, &thread, &self.launcher.account());
        self.refresh_composer();
        for view in self.problem_holder.subviews().iter() {
            view.removeFromSuperview();
        }
        self.launcher.show_install(None);
        if let Some(problem) = &problem {
            let methods = self.state.borrow().acp_caps().cloned().unwrap_or_default().auth_methods;
            let (view, progress) = overlay::problem(self.mtm, &self.target, problem, self.agent.name(), &methods);
            self.launcher.show_install(progress.as_deref());
            self.problem_holder.addSubview(&view);
            ide_ui_common::util::pin_edges(&view, &self.problem_holder);
        }
        self.problem_holder.setHidden(problem.is_none());
        self.trust_note.show(self, problem.as_ref());
        let blocked = matches!(problem, Some(Problem::Untrusted(_) | Problem::NotFound));
        self.composer.card.setHidden(blocked);
        self.refresh_tab_mark();
    }

    pub(super) fn refresh_remote(&self) {
        use super::header::{Reach, Remote};

        if let Some(session) = self.codex_remote.session(self) {
            self.header.set_remote(&self.codex_remote.shown(&session), Reach::Codex);
            return;
        }
        let remote = self.session().map(|s| s.remote_control()).unwrap_or_default();
        self.header.set_remote(&Remote::of(&remote), Reach::Claude);
    }

    pub(super) fn refresh_tab_mark(&self) {
        let (Some(controller), Some(tab)) = (self.controller(), self.tab_id.get()) else {
            return;
        };
        if self.attention.wanted() && self.is_shown() && !crate::notify::user_looks_elsewhere(true) {
            self.attention.seen();
        }
        controller.set_tab_status(tab, self.agent_status());
    }

    /// What the tab and the workspace's row in the sidebar show: the session waits for the user, works, could not
    /// start or ended with an error, finished a turn while the user looked elsewhere, or rests.
    pub fn agent_status(&self) -> AgentStatus {
        let state = self.state.borrow();
        match state.status() {
            Status::RequiresAction => AgentStatus::Waiting,
            Status::Running => AgentStatus::Running,
            Status::Idle if state.busy() || delegates(state.thread()) => AgentStatus::Running,
            Status::Idle if state.problem().is_some() => AgentStatus::Failed,
            Status::Idle if self.attention.wanted() => AgentStatus::Attention,
            Status::Idle => AgentStatus::Idle,
        }
    }

    /// Ends the session, as the tab closes, and lets go of the timeline's cards.
    pub(crate) fn close(&self) {
        self.persist();
        self.composer.outbox.close(self);
        let source = self.state.borrow_mut().end();
        source.end();
        self.timeline().closed();
    }

    /// Stops the current turn, as `by` asked; background work goes on. The window's foot says what stopped it.
    pub fn stop_turn(&self, by: super::Stop) {
        if self.status() == Status::Idle {
            return;
        }
        ide_core::diag::report("stopping a turn", format!("{by:?}"));
        super::stop::record(by, self.agent.id(), self.thread_id.as_str());
        self.controller.show_notice(by.notice());
        self.state.borrow().source().interrupt();
    }

    /// Whether the keyboard focus is in the composer.
    pub fn composer_has_focus(&self) -> bool {
        self.composer.has_focus()
    }

    /// Puts `text` into the composer for the user to read and send, and moves the keyboard focus there.
    pub fn set_draft(&self, text: &str) {
        self.composer.set_text(text);
        self.focus_composer();
    }

    /// Adds text from outside to the next message, such as a CI log.
    pub fn attach_outside(&self, attachment: ide_thread::Attachment) {
        self.composer.field.push([attachment]);
        self.refresh_chips();
    }

    /// Moves the keyboard focus to the composer, remembering where it was.
    pub fn focus_composer(&self) {
        if let Some(window) = self.root.window() {
            self.composer.take_focus(&window);
        }
    }

    /// Gives the keyboard focus back to where it was before ⌘Esc moved it into the composer.
    pub(crate) fn leave_focus(&self) {
        if let Some(window) = self.root.window() {
            self.composer.give_back_focus(&window);
        }
    }
}

/// Whether work of `thread` runs on beside its turn: a subagent, a workflow or a background command, but not the
/// agent's own housekeeping.
pub(crate) fn delegates(thread: &Thread) -> bool {
    ide_agent_host::finish::delegates(thread)
}

/// The composer and what stands above and below it at the foot of `column`: as wide as the column but for its inset,
/// at most `INPUT_WIDTH`, in the middle.
fn input_constraints(bottom: &NSView, column: &NSView) -> Vec<Retained<NSLayoutConstraint>> {
    let fill = bottom
        .widthAnchor()
        .constraintEqualToAnchor_constant(&column.widthAnchor(), -2.0 * INPUT_INSET);
    fill.setPriority(FILL_PRIORITY);
    vec![
        bottom.centerXAnchor().constraintEqualToAnchor(&column.centerXAnchor()),
        bottom
            .leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&column.leadingAnchor(), INPUT_INSET),
        bottom.widthAnchor().constraintLessThanOrEqualToConstant(INPUT_WIDTH),
        fill,
        bottom
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&column.bottomAnchor(), -8.0),
    ]
}

/// What a session is called before anything names it.
fn untitled(agent: &Agent) -> String {
    match agent {
        Agent::Claude => t("Neue Sitzung").to_string(),
        other => other.name().to_string(),
    }
}
