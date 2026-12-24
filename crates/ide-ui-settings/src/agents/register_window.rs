//! The ACP registry's window: every entry with what it offers this Mac and the button that installs it.

use ide_acp::register::{self, Register};
use objc2::rc::Retained;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSLayoutAttribute, NSPanel, NSScrollView, NSStackView, NSTextField,
    NSUserInterfaceLayoutOrientation, NSWindowStyleMask,
};
use objc2_foundation::{NSEdgeInsets, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use ide_ui_common::util::{ns, pin_inset};

use super::{AgentsSettings, installs, link};
use crate::model::agents::offer;
use crate::state::{AgentRegistryWindow, State};

/// The registry window's width when it opens, at the default interface size.
const REGISTER_WIDTH: f64 = 520.0;

/// The width at which a registry entry's description wraps.
const DESCRIPTION_WIDTH: f64 = 460.0;

/// What a registry entry offers this Mac, as the registry window says it.
fn offer_text(entry: &register::Entry) -> (String, bool) {
    let installed = installs()
        .current(&entry.id)
        .map(|(installed, _)| installed.version.clone());
    offer(entry, installed.as_deref())
}

/// The registry's entries as the registry window lists them, each with its offer and its button.
fn register_rows(
    registry: &AgentRegistryWindow,
    target: &AgentsSettings,
    register: &Register,
) -> Retained<NSStackView> {
    let mtm = target.mtm();
    let column = NSStackView::new(mtm);
    column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    column.setAlignment(NSLayoutAttribute::Leading);
    column.setSpacing(ide_ui_common::style::space::L);
    let mut shown = Vec::new();
    for (n, entry) in register.entries.iter().enumerate() {
        let name = NSTextField::labelWithString(&ns(&entry.name), mtm);
        name.setFont(Some(&ide_ui_agent::style::bold(13.0)));
        let description = NSTextField::wrappingLabelWithString(&ns(&entry.description), mtm);
        description.setFont(Some(&ide_ui_agent::style::small()));
        description.setPreferredMaxLayoutWidth(DESCRIPTION_WIDTH);
        let (offer, installable) = offer_text(entry);
        let state = ide_ui_agent::agent_panel::small_label(mtm, &offer);
        let install = link(
            mtm,
            t("Installieren …"),
            target,
            sel!(ideAgentsInstallEntry:),
            isize::try_from(n).unwrap_or(-1),
        );
        ide_ui_common::util::set_label(&install, Some(&format!("{}: {}", t("Installieren …"), entry.name)));
        install.setHidden(!installable);
        let idle = !registry.progress.borrow().contains_key(&entry.id);
        install.setEnabled(idle);
        let head = NSStackView::stackViewWithViews(
            &objc2_foundation::NSArray::from_retained_slice(&[
                Retained::into_super(Retained::into_super(name)),
                ide_ui_agent::agent_panel::spacer(mtm),
                Retained::into_super(Retained::into_super(install)),
            ]),
            mtm,
        );
        let block = NSStackView::stackViewWithViews(
            &objc2_foundation::NSArray::from_retained_slice(&[
                Retained::into_super(head),
                Retained::into_super(Retained::into_super(description)),
                Retained::into_super(Retained::into_super(state)),
            ]),
            mtm,
        );
        block.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        block.setAlignment(NSLayoutAttribute::Leading);
        block.setSpacing(ide_ui_common::style::space::XXS);
        column.addArrangedSubview(&block);
        block
            .widthAnchor()
            .constraintEqualToAnchor(&column.widthAnchor())
            .setActive(true);
        if let Some(head) = block.arrangedSubviews().firstObject() {
            head.widthAnchor()
                .constraintEqualToAnchor(&block.widthAnchor())
                .setActive(true);
        }
        shown.push(entry.id.clone());
    }
    *registry.shown.borrow_mut() = shown;
    column
}

/// Shows the kept registry in its window, in place of what the window showed.
pub(super) fn show_register(state: &State, target: &AgentsSettings) {
    let mtm = target.mtm();
    let Some((register, _)) = ide_session::install::cached_register() else {
        return;
    };
    let registry = &state.agent_registry;
    let panel = registry
        .window
        .borrow_mut()
        .get_or_insert_with(|| {
            let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
                NSPanel::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(REGISTER_WIDTH, 560.0)),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable,
                NSBackingStoreType::Buffered,
                false,
            );
            // SAFETY: Switching it off keeps AppKit from releasing the panel behind Rust's back; the thread-local
            // owns it.
            unsafe { panel.setReleasedWhenClosed(false) };
            panel.setTitle(&ns(t("ACP-Register")));
            panel.center();
            panel
        })
        .clone();
    let rows = register_rows(registry, target, &register);
    let document = ide_ui_common::util::flipped(mtm);
    document.addSubview(&rows);
    pin_inset(
        &rows,
        &document,
        NSEdgeInsets {
            top: 14.0,
            left: 16.0,
            bottom: 14.0,
            right: 16.0,
        },
    );
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setDocumentView(Some(&document));
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    document
        .widthAnchor()
        .constraintEqualToAnchor(&scroll.contentView().widthAnchor())
        .setActive(true);
    ide_ui_common::scale::follow(&document);
    let width = ide_ui_common::ui_size::scaled(REGISTER_WIDTH);
    let size = panel.contentRectForFrameRect(panel.frame()).size;
    if size.width < width {
        panel.setContentSize(NSSize::new(width, size.height));
    }
    panel.setContentView(Some(&scroll));
    panel.makeKeyAndOrderFront(None);
}

/// Redraws the registry window, if it is open, after an installation or a new fetch.
pub(super) fn refresh_register(state: &State, target: &AgentsSettings) {
    let open = state
        .agent_registry
        .window
        .borrow()
        .as_ref()
        .is_some_and(|p| p.isVisible());
    if open {
        show_register(state, target);
    }
}
