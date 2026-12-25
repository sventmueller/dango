//! What lies behind everything in a window (E542): the system's blur of the desktop and one coat of colour over it, or
//! an opaque ground. Views in front of a coat paint no ground of their own where the coat may show through, since two
//! translucent coats would add up.

use std::cell::{Cell, RefCell};

use ide_core::main_thread::guarded;
use ide_theme::{Area, Theme, Transparency};
use objc2::rc::{Retained, Weak};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSColor, NSScrollView, NSTableView, NSTextView, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowDidEnterFullScreenNotification,
    NSWindowDidExitFullScreenNotification, NSWindowOrderingMode, NSWindowStyleMask, NSWindowTitleVisibility,
    NSWorkspace,
};
use objc2_foundation::NSObjectProtocol;

use crate::observe::{Observation, observe};
use crate::paint::{self, Role};
use crate::util::{activate, pin_edges, pin_sides};
use crate::{constant, theme};

thread_local! {
    static SHOWN: Cell<Transparency> = const { Cell::new(Transparency { frame: 0, content: 0 }) };
}

/// Lets the desktop through every window as `transparency` says, at most as far as the theme stays readable; the app
/// calls it as it starts and when the settings change, before the theme is shown.
pub fn set(transparency: Transparency) {
    SHOWN.set(transparency);
}

/// The share of the ground of `area` that lets the desktop through; none while macOS asks for less transparency or more
/// contrast.
pub fn share(area: Area) -> f64 {
    let most = theme::current().map_or(ide_theme::MOST_TRANSPARENT, |look| look.theme().most_transparent(area));
    share_up_to(area, most)
}

/// What [`share`] is for each area once `theme` is shown.
pub(crate) fn shares_under(theme: &Theme) -> theme::Shares {
    let share = |area| share_up_to(area, theme.most_transparent(area));
    theme::Shares {
        frame: share(Area::Frame),
        content: share(Area::Content),
    }
}

/// Whether any part of the windows lets the desktop through.
fn is_through() -> bool {
    Area::ALL.into_iter().any(|area| share(area) > 0.0)
}

fn share_up_to(area: Area, most: u8) -> f64 {
    let workspace = NSWorkspace::sharedWorkspace();
    if workspace.accessibilityDisplayShouldReduceTransparency()
        || workspace.accessibilityDisplayShouldIncreaseContrast()
    {
        return 0.0;
    }
    f64::from(SHOWN.get().of(area).min(most)) / 100.0
}

/// Whether code, chat and terminals leave their ground to the coat behind them.
pub fn behind_documents() -> bool {
    share(Area::Content) > 0.0
}

/// The ground of a view that shows a document: nothing where the coat behind it shows through, else the editor's.
pub fn document() -> Retained<NSColor> {
    if behind_documents() {
        NSColor::clearColor()
    } else {
        paint::editor()
    }
}

/// Leaves the ground of the table or text in `scroll` to the coat behind it, instead of the system's own.
pub fn see_through(scroll: &NSScrollView) {
    scroll.setDrawsBackground(false);
    let Some(shown) = scroll.documentView() else { return };
    if let Some(table) = shown.downcast_ref::<NSTableView>() {
        table.setBackgroundColor(&NSColor::clearColor());
    } else if let Some(text) = shown.downcast_ref::<NSTextView>() {
        text.setDrawsBackground(false);
    }
}

/// Gives the table or text in `scroll`, a box in a page or a panel, the ground of the documents.
pub fn boxed(scroll: &NSScrollView) {
    let ground = paint::editor();
    scroll.setBackgroundColor(&ground);
    let Some(shown) = scroll.documentView() else { return };
    if let Some(table) = shown.downcast_ref::<NSTableView>() {
        table.setBackgroundColor(&ground);
    } else if let Some(text) = shown.downcast_ref::<NSTextView>() {
        text.setBackgroundColor(&ground);
    }
}

/// What a [`Coat`] covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The sidebar, whose glass the system draws while there is neither theme nor transparency.
    Sidebar,
    /// Bars and gaps of a window.
    Window,
    /// The area of the documents.
    Documents,
}

impl Part {
    fn role(self) -> Role {
        match self {
            Part::Sidebar => Role::Sidebar,
            Part::Window => Role::Window,
            Part::Documents => Role::Editor,
        }
    }

    fn area(self) -> Area {
        match self {
            Part::Sidebar | Part::Window => Area::Frame,
            Part::Documents => Area::Content,
        }
    }

    /// Whether the system draws this part's ground itself; in a window that is `through` anywhere its glass would show
    /// the desktop even where the user wants none.
    fn left_to_system(self, through: bool) -> bool {
        self == Part::Sidebar && !through && theme::current().is_none()
    }
}

/// What a coat keeps: its part, and the watches that end with it.
pub struct Ivars {
    part: Part,
    watches: RefCell<Vec<Observation>>,
    /// The documents with a ground of their own, which the coat takes up while they show.
    tints: RefCell<Vec<(Weak<NSView>, Retained<NSColor>)>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `Coat` does not implement Drop.
    /// The ground of a part of a window, behind its content: the colour over the blur that lies below it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEGroundCoat"]
    #[ivars = Ivars]
    pub struct Coat;

    unsafe impl NSObjectProtocol for Coat {}

    impl Coat {
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            guarded((), || self.colour());
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn appearance_changed(&self) {
            // SAFETY: The overridden method, which takes no arguments.
            let _: () = unsafe { msg_send![super(self), viewDidChangeEffectiveAppearance] };
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn moved_to_window(&self) {
            // SAFETY: The overridden method, which takes no arguments.
            let _: () = unsafe { msg_send![super(self), viewDidMoveToWindow] };
            guarded((), || self.follow_full_screen());
        }
    }
);

impl Coat {
    /// The colour of the coat now; in full screen, where no desktop lies behind, always opaque.
    fn colour(&self) {
        let part = self.ivars().part;
        let full_screen = self
            .window()
            .is_some_and(|w| w.styleMask().contains(NSWindowStyleMask::FullScreen));
        let share = if full_screen { 0.0 } else { share(part.area()) };
        let colour = if part.left_to_system(!full_screen && is_through()) {
            NSColor::clearColor()
        } else {
            self.tint()
                .unwrap_or_else(|| ground_color(part))
                .colorWithAlphaComponent(1.0 - share)
        };
        if let Some(layer) = self.layer() {
            layer.setBackgroundColor(Some(&colour.CGColor()));
        }
        if let Some(blur) = self.blur() {
            blur.setHidden(share <= 0.0);
        }
    }

    /// The ground of the document in front, if it has one of its own.
    fn tint(&self) -> Option<Retained<NSColor>> {
        // SAFETY: Both superviews, the coat's holder and the container it fills, outlive this call.
        let container = unsafe { self.superview().and_then(|holder| holder.superview()) }?;
        self.ivars().tints.borrow().iter().find_map(|(view, colour)| {
            let view = view.load()?;
            (view.isDescendantOf(&container) && !view.isHiddenOrHasHiddenAncestor()).then(|| colour.clone())
        })
    }

    /// The blur directly behind this coat.
    fn blur(&self) -> Option<Retained<NSVisualEffectView>> {
        // SAFETY: The superview outlives this call.
        let parts = unsafe { self.superview() }?.subviews();
        parts.iter().find_map(|view| view.downcast::<NSVisualEffectView>().ok())
    }

    fn follow_full_screen(&self) {
        let watches = self.window().map(|window| {
            [
                constant!(NSWindowDidEnterFullScreenNotification),
                constant!(NSWindowDidExitFullScreenNotification),
            ]
            .map(|name| {
                let coat = Weak::from(self);
                observe(self.mtm(), name, Some(&window), move |_| {
                    if let Some(coat) = coat.load() {
                        coat.setNeedsDisplay(true);
                    }
                })
            })
        });
        *self.ivars().watches.borrow_mut() = watches.into_iter().flatten().collect();
        self.setNeedsDisplay(true);
    }
}

fn ground_color(part: Part) -> Retained<NSColor> {
    match (part, theme::current().is_some()) {
        // Without a theme the sidebar has no colour of its own; translucent, it takes the window's.
        (Part::Sidebar, false) => paint::window(),
        _ => paint::color(part.role()),
    }
}

/// The coat laid behind everything in `container`.
fn coat_in(container: &NSView) -> Option<Retained<Coat>> {
    let holder = container.subviews().firstObject()?;
    holder.subviews().iter().find_map(|view| view.downcast::<Coat>().ok())
}

/// Gives the coat behind `view` the document's own `colour` while `view` shows; false where no coat lies behind it, so
/// the view has to paint its ground itself.
pub fn tint(view: &NSView, colour: &NSColor) -> bool {
    // SAFETY: Each superview outlives its step of the loop.
    let mut parent = unsafe { view.superview() };
    while let Some(container) = parent {
        if let Some(coat) = coat_in(&container).filter(|coat| coat.ivars().part == Part::Documents) {
            let mut tints = coat.ivars().tints.borrow_mut();
            tints.retain(|(kept, _)| kept.load().is_some_and(|kept| *kept != *view));
            tints.push((Weak::from(view), objc2::Message::retain(colour)));
            coat.setNeedsDisplay(true);
            return true;
        }
        // SAFETY: As above.
        parent = unsafe { container.superview() };
    }
    false
}

/// Has the coat in `container` take up the colour of the document now in front.
pub fn refresh(container: &NSView) {
    if let Some(coat) = coat_in(container) {
        coat.setNeedsDisplay(true);
    }
}

/// Lays the ground of `part` over `container` from its top edge down to that of `below`, a view in it.
pub fn lay_above(container: &NSView, below: &NSView, part: Part) {
    let strip = NSView::new(MainThreadMarker::from(container));
    container.addSubview_positioned_relativeTo(&strip, NSWindowOrderingMode::Below, None);
    pin_sides(&strip, container, 0.0);
    activate([
        strip.topAnchor().constraintEqualToAnchor(&container.topAnchor()),
        strip.bottomAnchor().constraintEqualToAnchor(&below.topAnchor()),
    ]);
    lay(&strip, part);
}

/// Lays the ground of `part` behind everything in `container`, which it fills and follows from then on.
pub fn lay(container: &NSView, part: Part) {
    let mtm = MainThreadMarker::from(container);
    let holder = NSView::new(mtm);
    let blur = NSVisualEffectView::new(mtm);
    blur.setMaterial(NSVisualEffectMaterial::UnderWindowBackground);
    blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    blur.setState(NSVisualEffectState::Active);
    blur.setHidden(true);
    let coat = Coat::alloc(mtm).set_ivars(Ivars {
        part,
        watches: RefCell::default(),
        tints: RefCell::default(),
    });
    // SAFETY: NSView's initializer, called once on the newly allocated object.
    let coat: Retained<Coat> = unsafe { msg_send![super(coat), init] };
    coat.setWantsLayer(true);
    for view in [&**blur, &**coat] {
        holder.addSubview(view);
        pin_edges(view, &holder);
    }
    container.addSubview_positioned_relativeTo(&holder, NSWindowOrderingMode::Below, None);
    pin_edges(&holder, container);
}

/// Prepares every window that has a coat anew, after the settings changed.
pub(crate) fn prepare_all(mtm: MainThreadMarker) {
    for window in &NSApplication::sharedApplication(mtm).windows() {
        if window.contentView().is_some_and(|content| has_coat(&content)) {
            prepare(&window);
        }
    }
}

fn has_coat(view: &NSView) -> bool {
    view.isKindOfClass(Coat::class()) || view.subviews().iter().any(|part| has_coat(&part))
}

/// Sets up `window` for the ground its parts lay: see-through while they are, and its title bar in their colour.
pub fn prepare(window: &NSWindow) {
    let through = is_through();
    window.setOpaque(!through);
    let ground = if through {
        NSColor::clearColor()
    } else {
        paint::window()
    };
    window.setBackgroundColor(Some(&ground));
    // Without a title and a toolbar, as in the settings, there is no bar to draw in any look.
    let bare = window.titleVisibility() == NSWindowTitleVisibility::Hidden && window.toolbar().is_none();
    window.setTitlebarAppearsTransparent(bare || through || theme::current().is_some());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_draws_the_sidebar_only_without_theme_and_transparency() {
        theme::set(None);
        assert!(Part::Sidebar.left_to_system(false));
        assert!(!Part::Sidebar.left_to_system(true));
        assert!(!Part::Window.left_to_system(false));
        theme::set(Some(theme::Look::new(ide_theme::Theme::new("t", true), false)));
        assert!(!Part::Sidebar.left_to_system(false));
        theme::set(None);
    }
}
