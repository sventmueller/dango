//! The small window at the top of the screen that says which agent uses which app, with the button that stops it
//! (E661). It takes no focus and lies over every app.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use dispatch2::MainThreadBound;
use ide_core::main_thread::{main_after, marker};
use ide_ui_common::style::{space, symbol};
use ide_ui_common::util::{guarded, hide_from_voiceover, label, ns, symbol_at};
use ide_ui_common::{build, paint};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSImageView, NSLineBreakMode, NSPanel, NSScreen, NSStatusWindowLevel, NSTextField,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::desk::Working;

/// How long it stays after a step, as an agent thinks between two of them.
const STAYS: Duration = Duration::from_secs(30);
const FROM_TOP: f64 = 8.0;
const WIDEST: f64 = 460.0;
const ROUND: f64 = 12.0;

struct Ivars {
    stop: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Stopper` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEMacControlStopper"]
    #[ivars = Ivars]
    struct Stopper;

    unsafe impl NSObjectProtocol for Stopper {}

    impl Stopper {
        #[unsafe(method(ideControlStop:))]
        fn stop_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || (self.ivars().stop)());
        }
    }
);

pub struct Panel {
    window: Retained<NSPanel>,
    words: Retained<NSTextField>,
    /// Counts what was shown, so that only the last hides it.
    shown: Rc<Cell<u64>>,
    _stopper: Retained<Stopper>,
}

impl Panel {
    pub fn new(mtm: MainThreadMarker, stop: impl Fn() + 'static) -> Panel {
        let words = label(mtm, "");
        words.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        let image = NSImageView::new(mtm);
        image.setImage(symbol_at("cursorarrow.rays", "", symbol::SMALL).as_deref());
        image.setContentTintColor(Some(&paint::icon_muted()));
        hide_from_voiceover(&image);
        let window = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDEST, 40.0)),
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        let hides = window.clone();
        let shown = Rc::new(Cell::new(0));
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let stopper: Retained<Stopper> = unsafe {
            let this = Stopper::alloc(mtm).set_ivars(Ivars {
                stop: Box::new(move || {
                    stop();
                    hides.orderOut(None);
                }),
            });
            msg_send![super(this), init]
        };
        let button = build::button(mtm, t("Anhalten"), &stopper, sel!(ideControlStop:));
        let row = build::row(mtm, space::M, &[&image, &words, &button]);
        row.setEdgeInsets(build::insets(space::S, space::L, space::S, space::M));
        let ground = NSVisualEffectView::new(mtm);
        ground.setMaterial(NSVisualEffectMaterial::HUDWindow);
        ground.setState(NSVisualEffectState::Active);
        ground.setWantsLayer(true);
        if let Some(layer) = ground.layer() {
            layer.setCornerRadius(ROUND);
            layer.setMasksToBounds(true);
        }
        ground.addSubview(&row);
        ide_ui_common::util::pin_edges(&row, &ground);
        row.widthAnchor()
            .constraintLessThanOrEqualToConstant(WIDEST)
            .setActive(true);
        window.setContentView(Some(&ground));
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setLevel(NSStatusWindowLevel);
        window.setHasShadow(true);
        window.setHidesOnDeactivate(false);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
        // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back; this value owns it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&ns(ide_product::CONTROL_NAME));
        Panel {
            window,
            words,
            shown,
            _stopper: stopper,
        }
    }

    /// Says what goes on now, for a while.
    pub fn show(&self, working: &Working) {
        let words = tf("„{}“ bedient „{}“", &[&working.agent, &working.app]);
        let is_new = self.words.stringValue().to_string() != words || !self.window.isVisible();
        self.words.setStringValue(&ns(&words));
        self.place();
        self.window.orderFrontRegardless();
        if is_new {
            ide_ui_common::panel::announce(self.window.mtm(), &words);
        }
        let turn = self.shown.get() + 1;
        self.shown.set(turn);
        let kept = MainThreadBound::new((self.window.clone(), Rc::clone(&self.shown)), self.window.mtm());
        main_after(STAYS, move || {
            let Some(mtm) = marker() else { return };
            let (window, shown) = kept.get(mtm);
            if shown.get() == turn {
                window.orderOut(None);
            }
        });
    }

    fn place(&self) {
        let Some(content) = self.window.contentView() else {
            return;
        };
        content.layoutSubtreeIfNeeded();
        self.window.setContentSize(content.fittingSize());
        let Some(screen) = NSScreen::mainScreen(self.window.mtm()) else {
            return;
        };
        let (room, size) = (screen.visibleFrame(), self.window.frame().size);
        self.window.setFrameOrigin(NSPoint::new(
            room.origin.x + (room.size.width - size.width) / 2.0,
            room.origin.y + room.size.height - size.height - FROM_TOP,
        ));
    }

    /// The window itself, for the self-test.
    pub fn window(&self) -> &NSPanel {
        &self.window
    }
}
