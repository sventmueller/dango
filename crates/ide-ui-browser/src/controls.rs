//! The navigation row above the page: back, forward, reload or stop, the address field, the loading indicator,
//! filling in a login and "open in the default browser". A horizontal stack lays them out from leading to trailing,
//! so the row mirrors in right-to-left languages; the address itself stays left to right like code (E3).

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControlSize, NSLayoutAttribute, NSLayoutConstraintOrientation, NSLineBreakMode,
    NSProgressIndicator, NSProgressIndicatorStyle, NSStackView, NSTextField, NSTextFieldDelegate,
    NSUserInterfaceLayoutOrientation, NSWritingDirection,
};
use objc2_foundation::NSEdgeInsets;
use splat_i18n::t;

use ide_ui_common::scale;
use ide_ui_common::ui_size::{follow_symbol, symbol_button};
use ide_ui_common::util::ns;

pub(crate) struct Controls {
    pub(crate) row: Retained<NSStackView>,
    pub(crate) back: Retained<NSButton>,
    pub(crate) forward: Retained<NSButton>,
    pub(crate) reload: Retained<NSButton>,
    pub(crate) field: Retained<NSTextField>,
    pub(crate) spinner: Retained<NSProgressIndicator>,
    pub(crate) login: Retained<NSButton>,
    pub(crate) external: Retained<NSButton>,
}

impl Controls {
    /// The row whose buttons send their actions to `target` and whose address field has the delegate `delegate`, with
    /// `leading_inset` before the back button.
    pub(crate) fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        delegate: &ProtocolObject<dyn NSTextFieldDelegate>,
        leading_inset: f64,
    ) -> Controls {
        let button = |name: &str, description: &str, action: Sel| {
            let button = symbol_button(
                mtm,
                name,
                description,
                ide_ui_common::style::symbol::MEDIUM,
                Some(target),
                action,
            );
            ide_ui_common::util::set_label(&button, Some(description));
            button.widthAnchor().constraintEqualToConstant(26.0).setActive(true);
            button
        };
        let back = button("chevron.backward", t("Zurück"), sel!(ideBrowserBack:));
        let forward = button("chevron.forward", t("Vorwärts"), sel!(ideBrowserForward:));
        let reload = button("arrow.clockwise", t("Neu laden"), sel!(ideBrowserReloadOrStop:));
        let login = button("key", t("Anmeldung ausfüllen"), sel!(ideBrowserFillLogin:));
        let external = button(
            "arrow.up.forward.app",
            t("In Standardbrowser öffnen"),
            sel!(ideBrowserOpenExternally:),
        );
        let field = address_field(mtm, delegate);
        let frame = ide_ui_common::util::framed_field(&field, 6.0);
        let spinner = NSProgressIndicator::new(mtm);
        spinner.setStyle(NSProgressIndicatorStyle::Spinning);
        spinner.setControlSize(NSControlSize::Small);
        spinner.setDisplayedWhenStopped(false);
        spinner.setAccessibilityLabel(Some(&ns(t("Seite lädt"))));
        let row = NSStackView::new(mtm);
        row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        row.setAlignment(NSLayoutAttribute::CenterY);
        row.setSpacing(ide_ui_common::style::space::XXS);
        row.setEdgeInsets(NSEdgeInsets {
            top: 5.0,
            left: leading_inset,
            bottom: 5.0,
            right: 8.0,
        });
        row.setAccessibilityLabel(Some(&ns(t("Navigation"))));
        for view in [
            &*back as &objc2_app_kit::NSView,
            &forward,
            &reload,
            &frame,
            &spinner,
            &login,
            &external,
        ] {
            row.addArrangedSubview(view);
        }
        scale::set_room_after(&row, ide_ui_common::style::space::M, &reload);
        scale::set_room_after(&row, ide_ui_common::style::space::S, &frame);
        scale::set_room_after(&row, ide_ui_common::style::space::S, &spinner);
        scale::follow(&row);
        Controls {
            row,
            back,
            forward,
            reload,
            field,
            spinner,
            login,
            external,
        }
    }

    /// Shows reload or stop on the button that does either, and the indicator while the page loads.
    pub(crate) fn set_loading(&self, loading: bool) {
        let (name, description) = if loading {
            ("xmark", t("Laden stoppen"))
        } else {
            ("arrow.clockwise", t("Neu laden"))
        };
        follow_symbol(&self.reload, name, description, ide_ui_common::style::symbol::MEDIUM);
        self.reload.setToolTip(Some(&ns(description)));
        ide_ui_common::util::set_label(&self.reload, Some(description));
        // SAFETY: The indicator is in the view hierarchy on the main thread; a nil sender is allowed.
        unsafe {
            if loading {
                self.spinner.startAnimation(None);
            } else {
                self.spinner.stopAnimation(None);
            }
        }
    }
}

fn address_field(mtm: MainThreadMarker, delegate: &ProtocolObject<dyn NSTextFieldDelegate>) -> Retained<NSTextField> {
    let field = NSTextField::textFieldWithString(&ns(""), mtm);
    field.setPlaceholderString(Some(&ns(t("Suchen oder Adresse eingeben"))));
    field.setUsesSingleLineMode(true);
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field.setBaseWritingDirection(NSWritingDirection::LeftToRight);
    ide_ui_common::util::set_label(&field, Some(t("Adresse")));
    // SAFETY: The field keeps its delegate weakly, and the view, which owns the field, clears it when it goes.
    unsafe { field.setDelegate(Some(delegate)) };
    field.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    field.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
    field
}
