//! The panel beside the activity bar: one page per panel, of which one shows.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSLayoutConstraint, NSLineBreakMode, NSStackView, NSTextField, NSView};
use objc2_foundation::NSEdgeInsets;
use splat_i18n::{t, tf};

use super::{Panel, WindowController};
use crate::util::{activate, auto_layout, ns, pin_inset, pin_sides};
use ide_ui_common::build;
use ide_ui_common::ui_size;

/// How far the panel's title keeps from the sidebar's leading edge.
const HEADER_INSET: f64 = 8.0;
/// How far the title's vertical centre sits below the panel's top.
const HEADER_MIDDLE: f64 = 17.0;
/// The height of the row above the workspaces' title.
const LEAD_HEIGHT: f64 = 30.0;
/// How far that row keeps below the panel's top, clear of the toolbar's buttons and level with the activity bar's first
/// symbol.
const LEAD_DROP: f64 = 7.0;
/// How far that row moves the title and the page down.
const LEAD_ROOM: f64 = 45.0;
/// How far that row keeps from the panel's leading and trailing edge, as the selection of a list's row does.
const LEAD_INSETS: (f64, f64) = (4.5, 8.0);
/// How far the folder tree reaches past the panel's leading edge, which its source list style indents more than the
/// other panels' content.
const TREE_OUTDENT: f64 = 4.0;
/// How far a title's buttons sit below its centre: symbols are taller than the title's capitals, and this lets
/// both start at the same height.
const ACCESSORY_DROP: f64 = 2.0;
/// How far a page keeps below the panel's title.
const PAGE_GAP: f64 = 8.0;
pub(crate) use ide_ui_common::panel::ACCESSORY_INSET;

pub(crate) struct Panels {
    mtm: MainThreadMarker,
    shown: std::cell::Cell<Panel>,
    view: Retained<NSView>,
    header: Retained<NSTextField>,
    /// Holds the title's centre.
    middle: Retained<NSLayoutConstraint>,
    /// The row above the title of the workspaces panel.
    lead: RefCell<Option<Retained<NSView>>>,
    /// Whether that row shows now.
    led: Rc<Cell<bool>>,
    accessory: Retained<NSStackView>,
    folder: RefCell<Option<String>>,
    pages: RefCell<Vec<(Panel, Retained<NSView>)>>,
    accessories: RefCell<Vec<(Panel, Retained<NSView>)>>,
}

impl Panels {
    pub(crate) fn new(mtm: MainThreadMarker, _target: &WindowController, project: Option<&Path>) -> Panels {
        let view = NSView::new(mtm);
        let header = ide_ui_common::panel::heading(mtm, "");
        header.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        let accessory = build::row(mtm, ide_ui_common::style::space::M, &[]);
        view.addSubview(&header);
        view.addSubview(&accessory);
        auto_layout(&[&header, &accessory]);
        let middle = header
            .centerYAnchor()
            .constraintEqualToAnchor_constant(&view.topAnchor(), HEADER_MIDDLE);
        let drop = accessory
            .centerYAnchor()
            .constraintEqualToAnchor_constant(&header.centerYAnchor(), ACCESSORY_DROP);
        let led = Rc::new(Cell::new(false));
        let is_led = Rc::clone(&led);
        ui_size::keep(&*middle, ui_size::Aspect::Length, move |middle| {
            middle.setConstant(middle_of(is_led.get()));
        });
        ui_size::follow_length(&drop, ACCESSORY_DROP);
        activate([
            header
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&view.leadingAnchor(), HEADER_INSET),
            middle.clone(),
            accessory
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&view.trailingAnchor(), -ACCESSORY_INSET),
            drop,
            header
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&accessory.leadingAnchor(), -4.0),
        ]);
        let panels = Panels {
            mtm,
            view,
            header,
            middle,
            lead: RefCell::new(None),
            led,
            accessory,
            folder: RefCell::new(None),
            pages: RefCell::new(vec![]),
            accessories: RefCell::new(vec![]),
            shown: std::cell::Cell::new(Panel::Files),
        };
        panels.set_project(project);
        panels
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.view
    }

    pub(crate) fn set_project(&self, project: Option<&Path>) {
        *self.folder.borrow_mut() = project
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned());
        self.accessories.borrow_mut().clear();
        for (_, page) in self.pages.borrow().iter() {
            page.removeFromSuperview();
        }
        let mut pages = vec![];
        for panel in Panel::ALL {
            let page = self.page(panel, project);
            page.setTranslatesAutoresizingMaskIntoConstraints(false);
            page.setHidden(true);
            pages.push((panel, page));
        }
        *self.pages.borrow_mut() = pages;
        self.show(self.shown.get());
    }

    /// Puts `page` into the panel, below the title, unless it is there.
    fn attach(&self, page: &NSView) {
        if placed(page) {
            return;
        }
        self.view.addSubview(page);
        pin_sides(page, &self.view, 0.0);
        let below_title = page
            .topAnchor()
            .constraintEqualToAnchor_constant(&self.header.bottomAnchor(), PAGE_GAP);
        ui_size::follow_length(&below_title, PAGE_GAP);
        activate([
            below_title,
            page.bottomAnchor().constraintEqualToAnchor(&self.view.bottomAnchor()),
        ]);
    }

    /// Takes the pages of the panels that do not show out of the panel, so a move of the sidebar into another window
    /// tab moves only the page that shows; each comes in when its panel shows.
    pub(crate) fn leave_out_hidden(&self) {
        let shown = self.shown.get();
        for (panel, page) in self.pages.borrow().iter() {
            if *panel != shown && placed(page) {
                page.removeFromSuperview();
            }
        }
    }

    /// Shows `view`, the folder tree, on the files page, and `buttons` at the end of its title row.
    pub(crate) fn set_files(&self, view: &NSView, buttons: &NSView) {
        self.place(Panel::Files, view, -TREE_OUTDENT);
        self.set_accessory(Panel::Files, buttons);
    }

    /// Shows `view` at the end of the title row of `panel`.
    pub(crate) fn set_accessory(&self, panel: Panel, view: &NSView) {
        let mut accessories = self.accessories.borrow_mut();
        accessories.retain(|(owner, _)| *owner != panel);
        accessories.push((panel, objc2::Message::retain(view)));
        drop(accessories);
        self.show(self.shown.get());
    }

    /// Takes what `panel` shows off its page and its title row.
    pub(super) fn clear(&self, panel: Panel) {
        self.accessories.borrow_mut().retain(|(owner, view)| {
            if *owner == panel {
                view.removeFromSuperview();
            }
            *owner != panel
        });
        let pages = self.pages.borrow();
        if let Some((_, page)) = pages.iter().find(|(candidate, _)| *candidate == panel) {
            for view in page.subviews().iter() {
                view.removeFromSuperview();
            }
        }
    }

    /// Shows `view` on the page of `panel`, in place of what it showed.
    pub(crate) fn set_page(&self, panel: Panel, view: &NSView) {
        self.place(panel, view, 0.0);
    }

    /// Fills the page of `panel` with `view`, its leading edge `leading` from the page's.
    fn place(&self, panel: Panel, view: &NSView, leading: f64) {
        let pages = self.pages.borrow();
        let Some((_, page)) = pages.iter().find(|(candidate, _)| *candidate == panel) else {
            return;
        };
        for subview in page.subviews().iter() {
            subview.removeFromSuperview();
        }
        page.addSubview(view);
        let insets = NSEdgeInsets {
            top: 0.0,
            left: leading,
            bottom: 0.0,
            right: 0.0,
        };
        pin_inset(view, page, insets);
    }

    /// Puts `view` above the title of the workspaces panel, or takes away what stands there.
    pub(crate) fn set_lead(&self, view: Option<&NSView>) {
        let same = match (self.lead.borrow().as_deref(), view) {
            (Some(old), Some(new)) => std::ptr::eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        if let Some(old) = self.lead.take() {
            old.removeFromSuperview();
        }
        if let Some(view) = view {
            self.view.addSubview(view);
            auto_layout(&[view]);
            let height = view.heightAnchor().constraintEqualToConstant(LEAD_HEIGHT);
            ui_size::follow_length(&height, LEAD_HEIGHT);
            let drop = view
                .topAnchor()
                .constraintEqualToAnchor_constant(&self.view.topAnchor(), LEAD_DROP);
            ui_size::follow_length(&drop, LEAD_DROP);
            activate([
                drop,
                view.leadingAnchor()
                    .constraintEqualToAnchor_constant(&self.view.leadingAnchor(), LEAD_INSETS.0),
                view.trailingAnchor()
                    .constraintEqualToAnchor_constant(&self.view.trailingAnchor(), -LEAD_INSETS.1),
                height,
            ]);
            self.lead.replace(Some(objc2::Message::retain(view)));
        }
        self.show_lead();
    }

    /// Shows the row above the title while the workspaces panel does, and makes room for it.
    fn show_lead(&self) {
        let lead = self.lead.borrow();
        let shows = lead.is_some() && self.shown.get() == Panel::Workspaces;
        if let Some(lead) = lead.as_deref() {
            lead.setHidden(!shows);
        }
        self.led.set(shows);
        self.middle.setConstant(middle_of(shows));
    }

    pub(crate) fn show(&self, panel: Panel) {
        self.shown.set(panel);
        self.show_lead();
        // The workspaces panel lists the window's workspaces also without a folder.
        let folder = self.folder.borrow().is_some() || panel == Panel::Workspaces;
        self.header.setHidden(!folder);
        self.accessory.setHidden(!folder);
        self.header.setStringValue(&ns(&self.heading(panel)));
        for view in self.accessory.arrangedSubviews().iter() {
            self.accessory.removeView(&view);
        }
        if let Some((_, view)) = self.accessories.borrow().iter().find(|(owner, _)| *owner == panel) {
            self.accessory.addArrangedSubview(view);
        }
        for (candidate, page) in self.pages.borrow().iter() {
            if *candidate == panel {
                self.attach(page);
            }
            page.setHidden(*candidate != panel);
        }
    }

    pub(crate) fn shown_page(&self) -> Option<Retained<NSView>> {
        let shown = self.shown.get();
        self.pages
            .borrow()
            .iter()
            .find(|(panel, _)| *panel == shown)
            .map(|(_, page)| page.clone())
    }

    /// The title of `panel`; the files panel names the folder it shows.
    pub(crate) fn heading(&self, panel: Panel) -> String {
        match (panel, self.folder.borrow().as_deref()) {
            (Panel::Files, Some(folder)) => tf("Dateien: {}", &[folder]),
            _ => panel.title().to_owned(),
        }
    }

    fn page(&self, panel: Panel, project: Option<&Path>) -> Retained<NSView> {
        let mtm = self.mtm;
        let name;
        let (symbol, title, detail, button) = match (panel, project) {
            // Every panel needs a folder; without one they all show the same.
            (_, None) => (
                "folder",
                t("Kein Ordner geöffnet"),
                t("Öffne einen Ordner, um mit ihm zu arbeiten."),
                Some(EmptyButton::Link {
                    title: t("Ordner öffnen …"),
                    target: None,
                    action: sel!(ideOpenFolder:),
                }),
            ),
            (Panel::Files, Some(folder)) => {
                name = folder
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                ("folder", name.as_str(), t("In Vorbereitung"), None)
            }
            (panel, _) => (panel.symbol(), panel.title(), t("In Vorbereitung"), None),
        };
        let state = empty_state(
            mtm,
            EmptyState {
                symbol,
                title,
                detail,
                width: ide_ui_common::style::EXPLANATION_WIDTH,
                semibold: false,
                button,
            },
        );
        let page = NSView::new(mtm);
        page.addSubview(&state);
        state.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            state.centerXAnchor().constraintEqualToAnchor(&page.centerXAnchor()),
            state
                .centerYAnchor()
                .constraintEqualToAnchor_constant(&page.centerYAnchor(), -40.0),
            state
                .leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&page.leadingAnchor(), 16.0),
            state
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&page.trailingAnchor(), -16.0),
        ]);
        page
    }
}

use ide_ui_common::panel::{EmptyButton, EmptyState, empty_state};
pub(crate) use ide_ui_common::panel::{header_button, header_row};
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

/// How far the title's centre sits below the panel's top, below a row that leads the panel or without one.
fn middle_of(led: bool) -> f64 {
    ui_size::scaled(if led { HEADER_MIDDLE + LEAD_ROOM } else { HEADER_MIDDLE })
}

fn placed(page: &NSView) -> bool {
    // SAFETY: Asking a view for its superview on the main thread, where views live.
    unsafe { page.superview() }.is_some()
}
