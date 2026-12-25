//! The output of a background task in a document tab: read again while the task runs, kept at its end unless the user
//! scrolled up.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Weak as RcWeak;
use std::time::{Duration, Instant};

use model::{Reads, Shown};

use dispatch2::MainThreadBound;
use ide_session::Handle;
use ide_thread::Thread;
use ide_ui_common::constant;
use ide_ui_common::disk;
use ide_ui_common::paint;
use ide_ui_common::util::{
    Observation, guarded, label, main_after, main_soon, ns, pin_edges, pin_sides, set_action, with_editing,
};
use ide_ui_common::workspace_host::{Files, TabKind, Tabs, Workspace};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBezelStyle, NSBox, NSBoxType, NSButton, NSControlSize, NSFont, NSLayoutAttribute,
    NSLineBreakMode, NSScrollView, NSStackView, NSStackViewGravity, NSStandardKeyBindingResponding, NSTextField,
    NSTextView, NSUserInterfaceLayoutDirection, NSUserInterfaceLayoutOrientation, NSView, NSWritingDirection,
};
use objc2_foundation::{NSObjectProtocol, NSSize};
use splat_i18n::{t, tf};
use std::sync::Arc;

use super::cards::status_text;
use super::task_output::{self, Change, Found};
use crate::{AgentKey, style, ui};

mod model;

/// How often a shown tab reads the output of a running task again.
const EVERY: Duration = Duration::from_secs(1);

/// The agent tab whose background tasks the tabs show.
pub(crate) trait TaskOwner {
    fn key(&self) -> AgentKey;
    /// The workspace, while it is open.
    fn workspace(&self) -> Option<Workspace>;
    fn thread(&self) -> Arc<Thread>;
    fn cwd(&self) -> &Path;
    /// The running session, if there is one.
    fn session(&self) -> Option<Handle>;
}

pub(crate) struct OutputIvars {
    agent: RcWeak<dyn TaskOwner>,
    task: String,
    ui: OnceCell<OutputUi>,
    shown: RefCell<Shown>,
    reads: RefCell<Reads>,
    /// Whether the next output goes to the end, as when the tab opens.
    to_end: Cell<bool>,
}

pub(crate) struct OutputUi {
    text: Retained<NSTextView>,
    scroll: Retained<NSScrollView>,
    state: Retained<NSTextField>,
    open: Retained<NSButton>,
    name: Retained<NSTextField>,
    /// Has the tab follow the text size.
    _sized: Observation,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `OutputTab` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentOutputTab"]
    #[ivars = OutputIvars]
    pub(crate) struct OutputTab;

    unsafe impl NSObjectProtocol for OutputTab {}

    impl OutputTab {
        #[unsafe(method(ideAgentOutputOpen:))]
        fn open_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_in_editor());
        }
    }
);

/// The tabs that show the output of an agent tab's background tasks, by task id.
#[derive(Default)]
pub(crate) struct Outputs {
    open: RefCell<HashMap<String, Weak<OutputTab>>>,
}

impl Outputs {
    /// Shows the output of `task` of `agent` in its tab, opening one if there is none; at its end either way.
    pub(crate) fn show(&self, agent: &dyn TaskOwner, me: RcWeak<dyn TaskOwner>, mtm: MainThreadMarker, task: &str) {
        let Some(controller) = agent.workspace() else { return };
        let key = format!("task-output:{}:{task}", agent.key().get());
        let open = self.open.borrow().get(task).and_then(Weak::load);
        if let Some(open) = open
            && controller.select_tab(&key)
        {
            open.ivars().to_end.set(true);
            open.scroll_to_end();
            return;
        }
        let label = {
            let thread = agent.thread();
            let item = thread.background().iter().find(|b| b.id == task).cloned();
            item.map_or_else(|| task.to_string(), |b| b.label)
        };
        let tab = OutputTab::new(me, mtm, task, &label);
        self.open.borrow_mut().insert(task.to_string(), Weak::from(&*tab));
        let text = tab.ui().text.clone();
        let _ = controller.add_tab(TabKind::Log, Some(key), &label, Retained::into_super(tab.clone()));
        if let Some(window) = text.window() {
            window.makeFirstResponder(Some(&text));
        }
        tab.tick();
    }
}

/// What a read takes along from the main thread.
struct Look {
    status: Option<ide_thread::TaskStatus>,
    agent_file: Option<PathBuf>,
    streamed: String,
    logs: Vec<PathBuf>,
    started: Option<std::time::SystemTime>,
    session: Option<ide_session::Handle>,
}

impl OutputTab {
    fn new(agent: RcWeak<dyn TaskOwner>, mtm: MainThreadMarker, task: &str, title: &str) -> Retained<OutputTab> {
        let ivars = OutputIvars {
            agent,
            task: task.to_string(),
            ui: OnceCell::new(),
            shown: RefCell::new(Shown::default()),
            reads: RefCell::new(Reads::default()),
            to_end: Cell::new(true),
        };
        let frame = ide_ui_common::style::START_FRAME;
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let tab: Retained<OutputTab> =
            unsafe { msg_send![super(OutputTab::alloc(mtm).set_ivars(ivars)), initWithFrame: frame] };
        let _ = tab.ivars().ui.set(OutputUi::new(mtm, &tab, title));
        tab
    }

    #[expect(
        clippy::expect_used,
        reason = "the view builds its parts when it is made, before anything calls this"
    )]
    fn ui(&self) -> &OutputUi {
        self.ivars().ui.get().expect("the tab builds its views in `new`")
    }

    /// Reads the output when the tab shows and the last read has answered, then waits for the next turn; it stops once
    /// the tab or its agent tab is gone, or the task ended and was read.
    fn tick(&self) {
        let Some(agent) = self.ivars().agent.upgrade() else {
            return;
        };
        if self.ivars().reads.borrow().over() {
            return;
        }
        let waiting = self.ivars().reads.borrow().waiting(Instant::now());
        if !waiting && self.is_shown() {
            self.read(&*agent);
        }
        let me = MainThreadBound::new(Weak::from(self), MainThreadMarker::from(self));
        main_after(EVERY, move || {
            if let Some(tab) = MainThreadMarker::new().and_then(|mtm| me.get(mtm).load()) {
                guarded((), || tab.tick());
            }
        });
    }

    /// Whether the tab is the one in front of its window: a document tab behind others keeps its window.
    fn is_shown(&self) -> bool {
        self.window().is_some_and(|window| crate::in_view::in_front(&window)) && !self.isHiddenOrHasHiddenAncestor()
    }

    fn look(&self, agent: &dyn TaskOwner) -> Look {
        let thread = agent.thread();
        let item = thread.background().iter().find(|b| b.id == self.ivars().task);
        Look {
            status: item.map(|b| b.status),
            agent_file: item.and_then(|b| b.output.path.clone()).map(PathBuf::from),
            streamed: item
                .and_then(|b| b.output.text.as_ref())
                .map(|text| text.to_string())
                .unwrap_or_default(),
            logs: item
                .and_then(|b| task_output::command_line(&thread, b))
                .map(|command| ide_thread::shell::output_files(&command, agent.cwd()))
                .unwrap_or_default(),
            started: item.and_then(|b| b.started),
            session: None,
        }
    }

    fn read(&self, agent: &dyn TaskOwner) {
        let look = self.look(agent);
        // The CLI lists a task it started only with its next list of background work.
        let ended = model::ended(look.status, agent.session().is_some());
        let label = look.status.map_or("", status_text);
        self.ui().state.setStringValue(&ns(label));
        let read = self.ivars().reads.borrow_mut().start(Instant::now(), ended);
        let me = Weak::from(self);
        let agent_file = look.agent_file.clone();
        let notice = notice(agent, &self.ivars().task, ended);
        disk::asked_here(
            MainThreadMarker::from(self),
            &ide_core::lane::PREVIEW,
            "looking for a background task's output",
            move || agent_file.as_deref().is_some_and(Path::is_file),
            move |has_file| {
                if let Some(tab) = me.load() {
                    tab.read_on(read, look, has_file, notice);
                }
            },
        );
    }

    /// Goes on with read `read`, whose agent writes the task's output to a file if it `has_file`, else is asked for it.
    fn read_on(&self, read: u64, mut look: Look, has_file: bool, notice: String) {
        let Some(agent) = self.ivars().agent.upgrade() else {
            return;
        };
        let me = MainThreadBound::new(Weak::from(self), MainThreadMarker::from(self));
        let file = self.ivars().shown.borrow().file.clone();
        look.session = if has_file { None } else { agent.session() };
        // A background task's output is read on the preview lane, so that its polling never holds up a save (E331).
        let found = move |text: String, look: Look| {
            let _ = ide_core::lane::PREVIEW.try_run(move || {
                let at = file.as_ref().map(|(path, read)| (path.as_path(), *read));
                let found = task_output::find(look.agent_file.as_deref(), text, &look.logs, look.started, at);
                main_soon(move || {
                    if let Some(tab) = MainThreadMarker::new().and_then(|mtm| me.get(mtm).load()) {
                        guarded((), || tab.take(read, found, &notice));
                    }
                });
            });
        };
        match look.session.take() {
            Some(session) => session.task_output(&self.ivars().task, move |output| {
                let text = output.unwrap_or_else(|| look.streamed.clone());
                found(text, look);
            }),
            None => found(look.streamed.clone(), look),
        }
    }

    /// Shows what read `read` found, unless a later read started meanwhile.
    fn take(&self, read: u64, found: Found, notice: &str) {
        if !self.ivars().reads.borrow_mut().answered(read) {
            return;
        }
        let change = self.ivars().shown.borrow_mut().take(found);
        self.ui().open.setHidden(self.ivars().shown.borrow().file.is_none());
        self.show(change, notice);
    }

    fn show(&self, change: Change, notice: &str) {
        let ui = self.ui();
        let at_end = self.ivars().to_end.replace(false) || is_at_end(&ui.scroll);
        // SAFETY: The text view keeps its text storage for as long as it lives.
        let Some(storage) = (unsafe { ui.text.textStorage() }) else {
            return;
        };
        match change {
            Change::Same => {}
            Change::Append(added) => {
                with_editing(&storage, || storage.mutableString().appendString(&ns(&added)));
                self.ivars().shown.borrow_mut().appended(storage.length() as u64);
            }
            Change::Replace(text) => {
                let empty = text.is_empty();
                let shown = if empty { notice } else { &text };
                let differs = storage.length() != shown.encode_utf16().count() || storage.string().to_string() != shown;
                if differs {
                    let origin = ui.scroll.contentView().bounds().origin;
                    ui.text.setString(&ns(shown));
                    if !at_end {
                        ui.scroll.contentView().scrollToPoint(origin);
                        ui.scroll.reflectScrolledClipView(&ui.scroll.contentView());
                    }
                }
                let color = if empty { paint::text_muted() } else { paint::text() };
                ui.text.setTextColor(Some(&color));
            }
        }
        if at_end {
            self.scroll_to_end();
        }
    }

    fn scroll_to_end(&self) {
        // SAFETY: A nil sender is what AppKit's own key bindings pass.
        unsafe { self.ui().text.scrollToEndOfDocument(None) };
    }

    /// Opens the file shown in an editor, which takes it again when it is open already: a file outside the project's
    /// folders changes unwatched.
    fn open_in_editor(&self) {
        let path = self.ivars().shown.borrow().file.as_ref().map(|(path, _)| path.clone());
        let controller = self.ivars().agent.upgrade().and_then(|agent| agent.workspace());
        if let (Some(path), Some(controller)) = (path, controller) {
            controller.open_file(&path);
        }
    }
}

/// What the tab says while the task has no output.
fn notice(agent: &dyn TaskOwner, task: &str, ended: bool) -> String {
    let label = agent
        .thread()
        .background()
        .iter()
        .find(|b| b.id == task)
        .map_or_else(|| task.to_string(), |b| b.label.clone());
    if ended {
        tf("„{}“ hat nichts ausgegeben.", &[&label])
    } else {
        tf("„{}“ hat noch nichts ausgegeben.", &[&label])
    }
}

/// Whether `scroll` shows the end of its document, so new output keeps it there.
fn is_at_end(scroll: &NSScrollView) -> bool {
    let Some(document) = scroll.documentView() else {
        return true;
    };
    let visible = scroll.contentView().bounds();
    model::at_end(visible.origin.y + visible.size.height, document.frame().size.height)
}

impl OutputUi {
    fn new(mtm: MainThreadMarker, tab: &OutputTab, title: &str) -> OutputUi {
        let name = label(mtm, title);
        name.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        // The title is often the task's whole command; holding out against compression it would widen the window.
        name.setContentCompressionResistancePriority_forOrientation(
            objc2_app_kit::NSLayoutPriorityDefaultLow,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        let state = label(mtm, "");
        state.setTextColor(Some(&paint::text_muted()));
        // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
        let open = unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Im Editor öffnen")), None, None, mtm) };
        set_action(&open, tab, sel!(ideAgentOutputOpen:));
        open.setBezelStyle(NSBezelStyle::Push);
        open.setHidden(true);
        let header = NSStackView::new(mtm);
        header.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        ui::keep_spacing(&header, ide_ui_common::style::space::M);
        ui::keep_insets(&header, ui::insets(8.0, 12.0, 8.0, 12.0));
        header.addView_inGravity(&name, NSStackViewGravity::Leading);
        header.addView_inGravity(&state, NSStackViewGravity::Leading);
        header.addView_inGravity(&open, NSStackViewGravity::Trailing);
        let (scroll, text) = text_view(mtm, title);
        let line = NSBox::new(mtm);
        line.setBoxType(NSBoxType::Separator);
        let stack = NSStackView::new(mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(ide_ui_common::style::space::NONE);
        for view in [&*header as &NSView, &line, &scroll] {
            stack.addArrangedSubview(view);
            pin_sides(view, &stack, 0.0);
        }
        scroll.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Vertical);
        tab.addSubview(&stack);
        pin_edges(&stack, tab);
        let me = Weak::from(tab);
        let ui = OutputUi {
            text,
            scroll,
            state,
            open,
            name,
            _sized: crate::text_size::watch(mtm, move || {
                if let Some(ui) = me.load().as_ref().and_then(|tab| tab.ivars().ui.get()) {
                    ui.size();
                }
            }),
        };
        ui.size();
        ui
    }

    /// Shows the head and the output at the text size the user chose for the agent tabs.
    fn size(&self) {
        let at_end = is_at_end(&self.scroll);
        let points = style::chat(NSFont::systemFontSize());
        self.name.setFont(Some(&NSFont::boldSystemFontOfSize(points)));
        self.state.setFont(Some(&NSFont::systemFontOfSize(points)));
        ui::size_control(&self.open, NSControlSize::Small);
        self.text.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
            style::chat(style::CODE).max(9.0),
            constant!(objc2_app_kit::NSFontWeightRegular),
        )));
        if at_end {
            // SAFETY: A nil sender is what AppKit's own key bindings pass.
            unsafe { self.text.scrollToEndOfDocument(None) };
        }
    }
}

/// A read-only, monospaced text view with the find bar, left to right whatever the interface's direction.
fn text_view(mtm: MainThreadMarker, title: &str) -> (Retained<NSScrollView>, Retained<NSTextView>) {
    let frame = ide_ui_common::style::START_FRAME;
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setHasVerticalScroller(true);
    scroll.setHasHorizontalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
    let text = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    text.setEditable(false);
    text.setSelectable(true);
    text.setRichText(false);
    text.setUsesFindBar(true);
    text.setIncrementalSearchingEnabled(true);
    text.setTextContainerInset(NSSize::new(8.0, 8.0));
    text.setHorizontallyResizable(true);
    text.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    text.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable);
    // SAFETY: A text view keeps its text container alive as long as it lives.
    if let Some(container) = unsafe { text.textContainer() } {
        container.setWidthTracksTextView(false);
        container.setContainerSize(NSSize::new(f64::MAX, f64::MAX));
    }
    text.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
    text.setBaseWritingDirection(NSWritingDirection::LeftToRight);
    text.setAccessibilityLabel(Some(&ns(title)));
    scroll.setDocumentView(Some(&text));
    ide_ui_common::ground::see_through(&scroll);
    (scroll, text)
}
