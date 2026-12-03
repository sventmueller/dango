//! The popover: what opens it, how its rows keep their views while only their texts change, and the toolbar items.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::time::Duration;

use ide_process::Supervisor;
use ide_ui_common::style;
use ide_ui_common::util::{
    flipped, guarded, main_after, main_soon, ns, pin_edges, section_label, set_action, set_label, symbol,
};
use ide_ui_common::workspace_host::{Workspace, WorkspaceId};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSLayoutAttribute, NSPopover, NSPopoverBehavior, NSScrollView, NSStackView,
    NSToolbarItem, NSView, NSViewController,
};
use objc2_foundation::{NSObjectProtocol, NSRectEdge, NSSize};
use splat_i18n::{t, tf};

use crate::host::{State, host};
use crate::model::{Action, Line, Section, Shape, Tint, identities, same_or_next, shape_of};

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

const ID: &str = "ide.activity";
const WIDTH: f64 = 420.0;

/// What the popover lists.
#[derive(Clone)]
enum Source {
    /// What runs in a workspace, or everywhere, as the app answers it.
    Toolbar(Option<WorkspaceId>),
    /// The list of its owner, such as an agent tab.
    List {
        owner: u64,
        sections: Rc<dyn Fn() -> Vec<Section>>,
    },
}

pub(crate) struct ActivityIvars {
    /// The items of [`toolbar_item`], one per tab of a workspace's window.
    items: RefCell<Vec<(WorkspaceId, Weak<NSToolbarItem>)>>,
    popover: RefCell<Option<Retained<NSPopover>>>,
    actions: RefCell<Vec<Action>>,
    scheduled: Cell<bool>,
    ticking: Cell<bool>,
    source: RefCell<Option<Source>>,
    /// The rows the popover shows, to change their texts in place.
    shown: RefCell<Option<Shown>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Activity` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEActivity"]
    #[ivars = ActivityIvars]
    pub(crate) struct Activity;

    unsafe impl NSObjectProtocol for Activity {}

    impl Activity {
        #[unsafe(method(ideShowActivity:))]
        fn show_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(workspace) = self.workspace_of(sender) {
                    self.toggle(workspace);
                }
            });
        }

        #[unsafe(method(ideActivityAction:))]
        fn action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let tag = sender.and_then(|s| s.downcast_ref::<NSButton>()).map_or(-1, |b| b.tag());
                let action = usize::try_from(tag).ok().and_then(|i| self.ivars().actions.borrow().get(i).cloned());
                if let Some(action) = action {
                    action.run();
                    self.all_changed();
                }
            });
        }
    }
);

/// The activity view, once something made it.
fn of() -> Option<Retained<Activity>> {
    host()?.state().activity.borrow().clone()
}

/// The activity view, made as its first toolbar item or list needs it.
fn made(state: &State, mtm: MainThreadMarker) -> Retained<Activity> {
    state
        .activity
        .borrow_mut()
        .get_or_insert_with(|| {
            let ivars = ActivityIvars {
                items: RefCell::new(Vec::new()),
                popover: RefCell::new(None),
                actions: RefCell::new(Vec::new()),
                scheduled: Cell::new(false),
                ticking: Cell::new(false),
                source: RefCell::new(None),
                shown: RefCell::new(None),
            };
            // SAFETY: NSObject's initializer, called once on the newly allocated object.
            unsafe { msg_send![super(Activity::alloc(mtm).set_ivars(ivars)), init] }
        })
        .clone()
}

/// The toolbar item of a tab of `workspace`'s window, where `count` things run; the window may not be open yet.
pub fn toolbar_item(
    state: &State,
    workspace: WorkspaceId,
    count: usize,
    mtm: MainThreadMarker,
) -> Retained<NSToolbarItem> {
    watch_supervisor();
    let activity = made(state, mtm);
    let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), &ns(ID));
    item.setImage(symbol("list.bullet.rectangle", t("Aktivität")).as_deref());
    item.setLabel(&ns(t("Aktivität")));
    set_count(&item, count);
    // SAFETY: The activity object answers ideShowActivity: with a method that takes the sender; the toolbar item
    // holds its target weakly and the app's state keeps the object.
    unsafe {
        item.setTarget(Some(&activity));
        item.setAction(Some(sel!(ideShowActivity:)));
    }
    activity
        .ivars()
        .items
        .borrow_mut()
        .push((workspace, Weak::from(&*item)));
    item
}

fn set_count(item: &NSToolbarItem, count: usize) {
    item.setToolTip(Some(&ns(&tf("Was gerade läuft: {}", &[&count.to_string()]))));
}

/// Opens the popover with what runs everywhere below `item`, a toolbar item of the app's own, or closes it.
pub fn toggle(state: &State, item: &NSToolbarItem) {
    let activity = made(state, item.mtm());
    if activity.is_shown() && matches!(*activity.ivars().source.borrow(), Some(Source::Toolbar(_))) {
        return activity.close();
    }
    activity.open(Source::Toolbar(None), |popover| popover.showRelativeToToolbarItem(item));
}

/// Opens the popover with the list of `owner` below `anchor`.
pub fn show_list(owner: u64, sections: Rc<dyn Fn() -> Vec<Section>>, anchor: &NSView) {
    let Some(host) = host() else { return };
    let activity = made(&host.state(), anchor.mtm());
    activity.open(Source::List { owner, sections }, |popover| {
        popover.showRelativeToRect_ofView_preferredEdge(anchor.bounds(), anchor, NSRectEdge::MaxY);
    });
}

/// `workspace`'s window closed: its toolbar items go, and its list if it shows.
pub fn workspace_closed(state: &State, workspace: WorkspaceId) {
    let Some(activity) = state.activity.borrow().clone() else {
        return;
    };
    activity.ivars().items.borrow_mut().retain(|(of, _)| *of != workspace);
    if activity.lists(workspace) {
        activity.close();
        *activity.ivars().source.borrow_mut() = None;
    }
}

/// Tells the activity view that what runs in `workspace` changed.
pub fn changed(state: &State, workspace: WorkspaceId) {
    let Some(activity) = state.activity.borrow().clone() else {
        return;
    };
    activity.update_count(workspace);
    if activity.lists(workspace) {
        activity.refill_soon();
    }
}

/// Tells the activity view that the list of `owner` changed, which the toolbar's list shows too.
pub fn list_changed(owner: u64) {
    let Some(activity) = of() else { return };
    let shown = match &*activity.ivars().source.borrow() {
        Some(Source::Toolbar(_)) => true,
        Some(Source::List { owner: shown, .. }) => *shown == owner,
        None => false,
    };
    if shown {
        activity.refill_soon();
    }
}

/// Hears from the supervisor when processes start or end, once for the app.
fn watch_supervisor() {
    static WATCH: Once = Once::new();
    WATCH.call_once(|| {
        let pending = Arc::new(AtomicBool::new(false));
        Supervisor::global()
            .subscribe(move |_| {
                // Every git call starts and ends a process, so events come in bursts that one hop serves.
                if pending.swap(true, Ordering::AcqRel) {
                    return;
                }
                let pending = pending.clone();
                main_soon(move || {
                    pending.store(false, Ordering::Release);
                    if let Some(activity) = of() {
                        activity.all_changed();
                    }
                });
            })
            .keep();
    });
}

fn color(tint: Tint) -> Retained<NSColor> {
    match tint {
        Tint::Accent => NSColor::controlAccentColor(),
        Tint::Orange => NSColor::systemOrangeColor(),
        Tint::Secondary => NSColor::secondaryLabelColor(),
        Tint::Tertiary => NSColor::tertiaryLabelColor(),
    }
}

/// The views of a line whose texts change in place.
struct LineViews {
    icon: Retained<objc2_app_kit::NSImageView>,
    title: Retained<objc2_app_kit::NSTextField>,
    detail: Retained<objc2_app_kit::NSTextField>,
    buttons: Vec<(Retained<NSButton>, &'static str)>,
}

impl LineViews {
    fn update(&self, line: &Line) {
        if self.title.stringValue().to_string() != line.title() {
            self.title.setStringValue(&ns(line.title()));
            self.icon.setImage(symbol(line.symbol(), line.title()).as_deref());
            for (button, title) in &self.buttons {
                set_label(button, Some(&format!("{title}: {}", line.title())));
            }
        }
        if self.detail.stringValue().to_string() != line.detail() {
            self.detail.setStringValue(&ns(line.detail()));
        }
        self.icon.setContentTintColor(Some(&color(line.tint())));
    }
}

/// The popover's rows and what they were built from.
struct Shown {
    shape: Vec<Shape>,
    lines: Vec<LineViews>,
}

impl Shown {
    /// The row and the button of it with the keyboard focus in `window`.
    fn focused(&self, window: &objc2_app_kit::NSWindow) -> Option<(usize, usize)> {
        let focus = window.firstResponder()?;
        let focus: &AnyObject = focus.as_ref();
        self.lines.iter().enumerate().find_map(|(row, line)| {
            line.buttons
                .iter()
                .position(|(button, _)| {
                    let button: &AnyObject = button.as_ref();
                    std::ptr::eq(button, focus)
                })
                .map(|at| (row, at))
        })
    }
}

impl Activity {
    fn is_shown(&self) -> bool {
        self.ivars().popover.borrow().as_ref().is_some_and(|p| p.isShown())
    }

    /// Whether the popover lists `workspace`, as the toolbar opens it.
    fn lists(&self, workspace: WorkspaceId) -> bool {
        match &*self.ivars().source.borrow() {
            Some(Source::Toolbar(listed)) => listed.is_none_or(|listed| listed == workspace),
            _ => false,
        }
    }

    /// The workspace of the toolbar item `sender`, else the one in front.
    fn workspace_of(&self, sender: Option<&AnyObject>) -> Option<WorkspaceId> {
        let sender = sender.and_then(|s| s.downcast_ref::<NSToolbarItem>());
        let items = self.ivars().items.borrow();
        let own = sender.and_then(|sender| {
            items
                .iter()
                .find(|(_, item)| item.load().is_some_and(|item| std::ptr::eq(&*item, sender)))
                .map(|(workspace, _)| *workspace)
        });
        own.or_else(|| Workspace::frontmost().map(Workspace::id))
    }

    /// Updates the tooltips and the popover soon, whatever it lists.
    fn all_changed(&self) {
        let mut workspaces: Vec<WorkspaceId> = self.ivars().items.borrow().iter().map(|(of, _)| *of).collect();
        workspaces.sort_unstable();
        workspaces.dedup();
        for workspace in workspaces {
            self.update_count(workspace);
        }
        self.refill_soon();
    }

    /// Updates the popover soon, if it shows.
    fn refill_soon(&self) {
        if self.is_shown() && !self.ivars().scheduled.replace(true) {
            main_after(Duration::from_millis(300), || {
                if let Some(activity) = of() {
                    activity.ivars().scheduled.set(false);
                    activity.fill();
                }
            });
        }
    }

    /// The toolbar items of `workspace` that are still there.
    fn items(&self, workspace: WorkspaceId) -> Vec<Retained<NSToolbarItem>> {
        let mut items = self.ivars().items.borrow_mut();
        items.retain(|(_, item)| item.load().is_some());
        items
            .iter()
            .filter(|(of, _)| *of == workspace)
            .filter_map(|(_, item)| item.load())
            .collect()
    }

    fn update_count(&self, workspace: WorkspaceId) {
        let Some(host) = host() else { return };
        let count = host.count(workspace);
        for item in self.items(workspace) {
            set_count(&item, count);
        }
    }

    fn close(&self) {
        let popover = self.ivars().popover.borrow().clone();
        if let Some(popover) = popover {
            // SAFETY: Closing takes any sender; none is given.
            unsafe { popover.performClose(None) };
        }
    }

    fn toggle(&self, workspace: WorkspaceId) {
        if self.is_shown() && self.lists(workspace) {
            return self.close();
        }
        self.show(workspace);
    }

    /// Opens the popover with what runs in `workspace` below its toolbar item, else over its window's content.
    fn show(&self, workspace: WorkspaceId) {
        let window = Workspace::new(workspace).window();
        let toolbar = window.as_ref().and_then(|window| window.toolbar());
        let item = self.items(workspace).into_iter().find(|item| {
            item.toolbar()
                .zip(toolbar.as_ref())
                .is_some_and(|(own, front)| std::ptr::eq(&*own, &**front))
        });
        self.open(Source::Toolbar(Some(workspace)), |popover| {
            if let Some(item) = item {
                popover.showRelativeToToolbarItem(&item);
            } else if let Some(view) = window.and_then(|w| w.contentView()) {
                popover.showRelativeToRect_ofView_preferredEdge(view.bounds(), &view, NSRectEdge::MaxY);
            }
        });
    }

    /// Fills the popover from `source` and has `show` place it.
    fn open(&self, source: Source, show: impl FnOnce(&NSPopover)) {
        let mtm = self.mtm();
        *self.ivars().source.borrow_mut() = Some(source);
        let popover = self
            .ivars()
            .popover
            .borrow_mut()
            .get_or_insert_with(|| {
                let popover = NSPopover::new(mtm);
                popover.setBehavior(NSPopoverBehavior::Transient);
                popover.setContentViewController(Some(&NSViewController::new(mtm)));
                popover
            })
            .clone();
        self.fill();
        show(&popover);
        relink(&popover);
        self.tick();
    }

    /// Keeps the running times of an open popover current.
    fn tick(&self) {
        if self.ivars().ticking.replace(true) {
            return;
        }
        main_after(Duration::from_secs(1), || {
            if let Some(activity) = of() {
                activity.ivars().ticking.set(false);
                if activity.is_shown() {
                    activity.fill();
                    activity.tick();
                }
            }
        });
    }

    /// What the popover lists now.
    fn sections(&self) -> Vec<Section> {
        let source = self.ivars().source.borrow().clone();
        match source {
            Some(Source::Toolbar(workspace)) => host().map_or_else(Vec::new, |host| host.sections(workspace)),
            Some(Source::List { sections, .. }) => sections(),
            None => Vec::new(),
        }
    }

    /// Shows what runs now: in the rows there are, while the same rows would show, else in rows built anew.
    fn fill(&self) {
        let sections = self.sections();
        let shape = shape_of(&sections);
        if let Some(shown) = self.ivars().shown.borrow().as_ref()
            && shown.shape == shape
        {
            let lines = sections.iter().flat_map(Section::lines);
            for (views, line) in shown.lines.iter().zip(lines) {
                views.update(line);
            }
            #[cfg(feature = "selftest")]
            selftest_probe::UPDATED.fetch_add(1, Ordering::Relaxed);
            return;
        }
        self.build(self.mtm(), &sections, shape);
    }

    /// Builds the popover's rows anew.
    fn build(&self, mtm: MainThreadMarker, sections: &[Section], shape: Vec<Shape>) {
        let mut actions = Vec::new();
        let mut shown = Vec::new();
        let stack = NSStackView::new(mtm);
        stack.setOrientation(objc2_app_kit::NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::Leading);
        stack.setSpacing(style::space::XS);
        stack.setEdgeInsets(objc2_foundation::NSEdgeInsets {
            top: 12.0,
            left: 12.0,
            bottom: 12.0,
            right: 12.0,
        });
        for section in sections.iter().filter(|section| !section.lines().is_empty()) {
            let heading = section_label(mtm, section.title());
            stack.addArrangedSubview(&heading);
            for line in section.lines() {
                let (view, views) = self.line_view(mtm, line, &mut actions);
                shown.push(views);
                stack.addArrangedSubview(&view);
                view.setTranslatesAutoresizingMaskIntoConstraints(false);
                view.widthAnchor()
                    .constraintEqualToConstant(WIDTH - 24.0)
                    .setActive(true);
            }
            if let Some(last) = stack.arrangedSubviews().lastObject() {
                stack.setCustomSpacing_afterView(style::space::XL, &last);
            }
        }
        if shape.is_empty() {
            let label = objc2_app_kit::NSTextField::labelWithString(&ns(t("Gerade läuft nichts.")), mtm);
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            stack.addArrangedSubview(&label);
        }
        *self.ivars().actions.borrow_mut() = actions;
        let focused = self.focused_row();
        *self.ivars().shown.borrow_mut() = Some(Shown { shape, lines: shown });
        self.show_rows(mtm, &stack);
        if let Some(focused) = focused {
            self.refocus(focused);
        }
    }

    fn window(&self) -> Option<Retained<objc2_app_kit::NSWindow>> {
        let popover = self.ivars().popover.borrow();
        popover.as_ref()?.contentViewController()?.view().window()
    }

    /// The rows as they show, with the row and the button of it with the keyboard focus.
    fn focused_row(&self) -> Option<(Vec<Option<Action>>, usize, usize)> {
        let window = self.window()?;
        let shown = self.ivars().shown.borrow();
        let shown = shown.as_ref()?;
        let (row, button) = shown.focused(&window)?;
        Some((identities(&shown.shape), row, button))
    }

    /// Gives the keyboard focus back to the row it was on before the rows were built anew, by what the row is, else
    /// to the nearest row after it: the popover never sends the focus back to its start.
    fn refocus(&self, (before, row, button): (Vec<Option<Action>>, usize, usize)) {
        let Some(window) = self.window() else { return };
        let shown = self.ivars().shown.borrow();
        let Some(shown) = shown.as_ref() else { return };
        let Some(line) = same_or_next(&before, row, &identities(&shown.shape)).and_then(|at| shown.lines.get(at))
        else {
            return;
        };
        if let Some((button, _)) = line.buttons.get(button).or_else(|| line.buttons.last()) {
            window.makeFirstResponder(Some(button));
        }
    }

    /// Puts `stack` into the popover, scrolling beyond its greatest height.
    fn show_rows(&self, mtm: MainThreadMarker, stack: &NSStackView) {
        let height = stack.fittingSize().height.min(520.0);
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        let document = flipped(mtm);
        document.addSubview(stack);
        pin_edges(stack, &document);
        scroll.setDocumentView(Some(&document));
        document.setTranslatesAutoresizingMaskIntoConstraints(false);
        let clip = scroll.contentView();
        document
            .widthAnchor()
            .constraintEqualToAnchor(&clip.widthAnchor())
            .setActive(true);
        let size = NSSize::new(WIDTH, height.max(60.0));
        scroll.setFrameSize(size);
        if let Some(popover) = self.ivars().popover.borrow().as_ref()
            && let Some(controller) = popover.contentViewController()
        {
            controller.setView(&scroll);
            // A popover takes its size from its view controller, not from its own content size.
            controller.setPreferredContentSize(size);
            popover.setContentSize(size);
            relink(popover);
        }
        scroll.setAccessibilityLabel(Some(&ns(t("Aktivität"))));
    }

    fn line_view(
        &self,
        mtm: MainThreadMarker,
        line: &Line,
        actions: &mut Vec<Action>,
    ) -> (Retained<NSView>, LineViews) {
        let icon = objc2_app_kit::NSImageView::new(mtm);
        icon.setImage(symbol(line.symbol(), line.title()).as_deref());
        icon.setContentTintColor(Some(&color(line.tint())));
        icon.setContentHuggingPriority_forOrientation(750.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        let title = objc2_app_kit::NSTextField::labelWithString(&ns(line.title()), mtm);
        title.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
        title.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize(style::LABEL)));
        let detail = objc2_app_kit::NSTextField::labelWithString(&ns(line.detail()), mtm);
        detail.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
        detail.setFont(Some(&style::small()));
        detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
        for label in [&title, &detail] {
            label.setContentCompressionResistancePriority_forOrientation(
                250.0,
                objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
            );
        }
        let texts = NSStackView::new(mtm);
        texts.setOrientation(objc2_app_kit::NSUserInterfaceLayoutOrientation::Vertical);
        texts.setAlignment(NSLayoutAttribute::Leading);
        texts.setSpacing(style::space::HAIR);
        texts.addArrangedSubview(&title);
        texts.addArrangedSubview(&detail);
        let row = NSStackView::new(mtm);
        row.setOrientation(objc2_app_kit::NSUserInterfaceLayoutOrientation::Horizontal);
        row.setAlignment(NSLayoutAttribute::CenterY);
        row.setSpacing(style::space::S);
        row.setEdgeInsets(objc2_foundation::NSEdgeInsets {
            top: 2.0,
            left: if line.is_indented() { 18.0 } else { 0.0 },
            bottom: 2.0,
            right: 0.0,
        });
        row.addArrangedSubview(&icon);
        row.addArrangedSubview(&texts);
        let spacer = NSView::new(mtm);
        spacer.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
        row.addArrangedSubview(&spacer);
        let mut buttons = Vec::new();
        for (title, action) in line.buttons() {
            // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
            let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
            set_action(&button, self, sel!(ideActivityAction:));
            button.setTag(isize::try_from(actions.len()).unwrap_or(-1));
            button.setControlSize(objc2_app_kit::NSControlSize::Small);
            button.setBezelStyle(objc2_app_kit::NSBezelStyle::Push);
            button.setFont(Some(&style::small()));
            set_label(&button, Some(&format!("{title}: {}", line.title())));
            actions.push(action.clone());
            row.addArrangedSubview(&button);
            buttons.push((button, *title));
        }
        row.setAccessibilityElement(false);
        let views = LineViews {
            icon,
            title,
            detail,
            buttons,
        };
        (Retained::into_super(row), views)
    }
}

/// Links the buttons of a shown popover into its key view loop: AppKit makes the loop once, when the popover opens,
/// and the rows are built anew each second.
fn relink(popover: &NSPopover) {
    if let Some(window) = popover.contentViewController().and_then(|c| c.view().window()) {
        window.recalculateKeyViewLoop();
    }
}
