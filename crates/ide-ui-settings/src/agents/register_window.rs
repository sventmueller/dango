//! The ACP registry's window: every entry with what it offers this Mac and the button that installs or removes it.

use ide_acp::register::{self, Register};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSBackingStoreType, NSPanel, NSScrollView, NSStackView, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::t;

use ide_ui_common::build;
use ide_ui_common::style::space;
use ide_ui_common::util::{label, ns, pin_inset};

use super::{AgentsSettings, installs, link};
use crate::model::agents::offer;
use crate::state::{AgentRegistryWindow, State};

/// The registry window's width when it opens, at the default interface size.
const REGISTER_WIDTH: f64 = 520.0;

/// The width at which a registry entry's description wraps.
const DESCRIPTION_WIDTH: f64 = 460.0;

/// What a registry entry offers this Mac, as the registry window says it, and the title and action of its button.
fn offer_text(entry: &register::Entry) -> (String, Option<(&'static str, Sel)>) {
    let installed = installs()
        .current(&entry.id)
        .map(|(installed, _)| installed.version.clone());
    let (text, installable) = offer(entry, installed.as_deref());
    let button = match (installed, installable) {
        (Some(_), _) => Some((t("Deinstallieren …"), sel!(ideAgentsRemoveEntry:))),
        (None, true) => Some((t("Installieren …"), sel!(ideAgentsInstallEntry:))),
        (None, false) => None,
    };
    (text, button)
}

/// The registry's entries as the registry window lists them, each with its offer and its button.
fn register_rows(
    registry: &AgentRegistryWindow,
    target: &AgentsSettings,
    register: &Register,
) -> Retained<NSStackView> {
    let mtm = target.mtm();
    let column = build::column(mtm, space::L, &[]);
    let mut shown = Vec::new();
    for (n, entry) in register.entries.iter().enumerate() {
        let name = label(mtm, &entry.name);
        name.setFont(Some(&ide_ui_agent::style::bold(13.0)));
        let description = build::wrapping(mtm, &entry.description);
        description.setFont(Some(&ide_ui_agent::style::small()));
        description.setPreferredMaxLayoutWidth(DESCRIPTION_WIDTH);
        let (offer, button) = offer_text(entry);
        let state = ide_ui_agent::agent_panel::small_label(mtm, &offer);
        let head = build::row(mtm, space::M, &[&name, &build::spacer(mtm)]);
        if let Some((title, action)) = button {
            let button = link(mtm, title, target, action, isize::try_from(n).unwrap_or(-1));
            ide_ui_common::util::set_label(&button, Some(&format!("{title}: {}", entry.name)));
            button.setEnabled(!registry.progress.borrow().contains_key(&entry.id));
            head.addArrangedSubview(&button);
        }
        let block = build::column(mtm, space::XXS, &[]);
        build::add_full_width(&block, &head);
        block.addArrangedSubview(&description);
        block.addArrangedSubview(&state);
        build::add_full_width(&column, &block);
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
            // SAFETY: Switching it off keeps AppKit from releasing the panel behind Rust's back; the state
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
    pin_inset(&rows, &document, build::insets(14.0, 16.0, 14.0, 16.0));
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
