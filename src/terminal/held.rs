//! What covers a terminal whose shell waits for the server's tab (docs/phase-30.md, E439, E441): that it starts, or
//! that its folder is not trusted or, in a remote workspace, that programs may not run on its server, with the button
//! that allows it.

use std::cell::RefCell;

use ide_ui_common::panel::{EmptyButton, EmptyState, empty_state};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBox, NSBoxType, NSColor, NSControlSize, NSLayoutAttribute, NSProgressIndicator, NSProgressIndicatorStyle,
    NSStackView, NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSRect, NSSize};
use splat_i18n::t;

use crate::util::{activate, center_in, guarded, label, pin_edges};
use crate::window::WindowController;

/// The width at which the explanation of a locked terminal wraps.
const EXPLANATION: f64 = 360.0;

pub(crate) struct Ivars {
    /// The window whose folder the button trusts.
    controller: Weak<WindowController>,
    /// What the cover shows now.
    shown: RefCell<Option<Retained<NSView>>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `HeldCover` does not implement Drop.
    /// The cover of a terminal whose shell waits for the server, hidden while it runs.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDETerminalHeldCover"]
    #[ivars = Ivars]
    pub(crate) struct HeldCover;

    impl HeldCover {
        #[unsafe(method(ideTrustTerminalFolder:))]
        fn trust_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.trust());
        }
    }
);

impl HeldCover {
    /// A hidden cover over `root`, whose button trusts the folder of `controller`'s window.
    pub(crate) fn over(mtm: MainThreadMarker, controller: &WindowController, root: &NSView) -> Retained<HeldCover> {
        let ivars = Ivars {
            controller: Weak::from(controller),
            shown: RefCell::new(None),
        };
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let background = NSBox::new(mtm);
        background.setBoxType(NSBoxType::Custom);
        background.setTitlePosition(NSTitlePosition::NoTitle);
        background.setBorderWidth(0.0);
        background.setContentViewMargins(NSSize::new(0.0, 0.0));
        background.setFillColor(&NSColor::windowBackgroundColor());
        this.addSubview(&background);
        pin_edges(&background, &this);
        this.setHidden(true);
        root.addSubview(&this);
        pin_edges(&this, root);
        this
    }

    /// Shows that the shell starts.
    pub(crate) fn starting(&self) {
        let mtm = self.mtm();
        let spinner = NSProgressIndicator::new(mtm);
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setControlSize(NSControlSize::Small);
        // SAFETY: The spinner is a fresh NSProgressIndicator on the main thread, without a sender.
        unsafe { spinner.startAnimation(None) };
        let text = label(mtm, t("Startet …"));
        text.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let row = NSStackView::new(mtm);
        row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        row.setAlignment(NSLayoutAttribute::CenterY);
        row.setSpacing(ide_ui_common::style::space::M);
        row.addArrangedSubview(&spinner);
        row.addArrangedSubview(&text);
        self.show(row.into_super());
    }

    /// Shows that the shell starts only once the user trusts the folder, or in a remote workspace allows programs to
    /// run on its server, with the button that does.
    pub(crate) fn locked(&self) {
        let target: &AnyObject = self;
        let there =
            (self.ivars().controller.load()).is_some_and(|controller| crate::window::remote_of(&controller).is_some());
        let (title, detail, button) = if there {
            (
                t("Auf dem Server ausführen?"),
                t(
                    "Das Terminal startet in einem entfernten Arbeitsbereich erst, wenn du erlaubst, auf dem Server Programme auszuführen.",
                ),
                t("Auf dem Server ausführen …"),
            )
        } else {
            (
                t("Ordner nicht vertraut"),
                t("Das Terminal startet erst, wenn du diesem Ordner vertraust."),
                t("Ordner vertrauen"),
            )
        };
        let state = empty_state(
            self.mtm(),
            EmptyState {
                symbol: "lock.shield",
                title,
                detail,
                width: EXPLANATION,
                semibold: false,
                button: Some(EmptyButton::Push {
                    title: button,
                    target,
                    action: sel!(ideTrustTerminalFolder:),
                }),
            },
        );
        self.show(state.into_super());
    }

    /// Takes the cover away, as the shell runs.
    pub(crate) fn hide(&self) {
        if let Some(shown) = self.ivars().shown.borrow_mut().take() {
            shown.removeFromSuperview();
        }
        self.setHidden(true);
    }

    fn show(&self, content: Retained<NSView>) {
        if let Some(before) = self.ivars().shown.borrow_mut().replace(content.clone()) {
            before.removeFromSuperview();
        }
        self.addSubview(&content);
        content.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate(center_in(&content, self));
        self.setHidden(false);
    }

    fn trust(&self) {
        let Some(controller) = self.ivars().controller.load() else {
            return;
        };
        if let Some(remote) = crate::window::remote_of(&controller) {
            ide_ui_remote::ask_run_there(&remote.base);
        } else if let Some(root) = controller.folder().project_root() {
            crate::window::trust_folder(&controller, &root);
        }
    }
}
