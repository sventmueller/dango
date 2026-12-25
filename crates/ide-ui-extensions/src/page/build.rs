//! The page's views and what they show.

use std::cell::RefCell;

use ide_ui_common::source::TableSource;
use ide_ui_common::style::{self, space};
use ide_ui_common::ui_size::{self, Aspect};
use ide_ui_common::util::{activate, guarded, label, ns, pin_edges, set_action, set_label};
use ide_ui_common::{list_bar, paint, scale};
use objc2::rc::{Retained, Weak};
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSColor, NSControlSize, NSLayoutAttribute, NSMenu, NSMenuItem, NSPopUpButton,
    NSScrollView, NSSearchField, NSSegmentSwitchTracking, NSSegmentedControl, NSStackView, NSTableColumn, NSTableView,
    NSTableViewStyle, NSTextField, NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSSize};
use splat_i18n::{t, tf};

use super::{ExtensionsPage, cells, kinds};
use crate::host::Decided;
use crate::listing::{Detail, Query, Tab};
use crate::state::State;
use crate::words;

define_class!(
    // SAFETY: NSView has no subclassing requirements and `Root` does not implement Drop.
    /// The page's outermost view, which tells the page when it comes into view.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEExtensionsRoot"]
    #[ivars = Weak<ExtensionsPage>]
    struct Root;

    unsafe impl NSObjectProtocol for Root {}

    impl Root {
        #[unsafe(method(viewDidMoveToWindow))]
        fn moved_to_window(&self) {
            // SAFETY: The overridden method, which takes no arguments.
            let _: () = unsafe { msg_send![super(self), viewDidMoveToWindow] };
            guarded((), || self.appeared());
        }

        #[unsafe(method(viewDidUnhide))]
        fn unhidden(&self) {
            // SAFETY: As above.
            let _: () = unsafe { msg_send![super(self), viewDidUnhide] };
            guarded((), || self.appeared());
        }
    }
);

impl Root {
    fn appeared(&self) {
        if self.window().is_some()
            && !self.isHiddenOrHasHiddenAncestor()
            && let Some(page) = self.ivars().load()
        {
            page.opened();
        }
    }
}

/// The list's height, a little over six lines so that the cut one shows that it scrolls.
const LIST: f64 = 300.0;
const SEARCH: f64 = 190.0;
const RADIUS: f64 = 8.0;

pub(super) struct Parts {
    tabs: Retained<NSSegmentedControl>,
    kind: Retained<NSPopUpButton>,
    search: Retained<NSSearchField>,
    pub(super) table: Retained<NSTableView>,
    note: Retained<NSTextField>,
    trouble: Retained<NSTextField>,
    detail: Retained<NSStackView>,
    title: Retained<NSTextField>,
    text: Retained<NSTextField>,
    /// What its code may do, a line with a button each.
    rights: Retained<NSStackView>,
    shown_rights: RefCell<Vec<Decided>>,
    project: Retained<NSButton>,
    remove: Retained<NSButton>,
    add: Retained<NSButton>,
    cancel_own: Retained<NSButton>,
}

pub(super) fn build(page: &ExtensionsPage, width: f64) -> (Parts, Retained<NSView>) {
    let mtm = page.mtm();
    let titles = [t("Entdecken"), t("Installiert")].map(ns);
    // SAFETY: Without a target and an action the control sends nothing until `set_action` gives it both.
    let tabs = unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&titles),
            NSSegmentSwitchTracking::SelectOne,
            None,
            None,
            mtm,
        )
    };
    set_action(&tabs, page, sel!(ideExtensionsTab:));
    let kind = NSPopUpButton::new(mtm);
    kind.addItemWithTitle(&ns(t("Alle Inhalte")));
    for one in kinds() {
        kind.addItemWithTitle(&ns(words::kind(one)));
    }
    set_action(&kind, page, sel!(ideExtensionsQuery:));
    set_label(&kind, Some(t("Inhalt")));
    let search = NSSearchField::new(mtm);
    search.setPlaceholderString(Some(&ns(t("Erweiterungen suchen"))));
    set_label(&search, Some(t("Erweiterungen suchen")));
    set_action(&search, page, sel!(ideExtensionsQuery:));
    search.widthAnchor().constraintEqualToConstant(SEARCH).setActive(true);
    let head = row(mtm, &[&tabs, &spacer(mtm), &kind, &search]);
    let (table, list) = list(page, width);
    let button = |title: &str, action: Sel| {
        // SAFETY: As above.
        let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
        button.setControlSize(NSControlSize::Small);
        set_action(&button, page, action);
        button
    };
    let (title, text) = (label(mtm, ""), wrapping(mtm, width - 2.0 * space::M));
    title.setFont(Some(&style::medium(style::BODY)));
    text.setSelectable(true);
    let project = button(t("Projektseite öffnen"), sel!(ideExtensionsProject:));
    let rights = column(mtm, &[]);
    rights.setSpacing(space::XS);
    let detail = column(mtm, &[&title, &text, &rights, &project]);
    rights
        .widthAnchor()
        .constraintEqualToAnchor(&detail.widthAnchor())
        .setActive(true);
    let (note, trouble) = (wrapping(mtm, width), wrapping(mtm, width));
    trouble.setTextColor(Some(&paint::red()));
    let add = list_bar::button(mtm, true, t("Hinzufügen …"), page, sel!(ideExtensionsAdd:));
    let remove = list_bar::button(mtm, false, t("Entfernen …"), page, sel!(ideExtensionsRemove:));
    let cancel_own = button(t("Installation abbrechen"), sel!(ideExtensionsCancelOwn:));
    let bar = list_bar::bar(mtm, &[&add, &remove], &[&cancel_own]);
    let content = column(mtm, &[&head, &list, &bar, &trouble, &note, &detail]);
    scale::set_room_after(&content, list_bar::UNDER, &list);
    for view in [&head, &detail] {
        view.widthAnchor().constraintEqualToConstant(width).setActive(true);
    }
    let parts = Parts {
        tabs,
        kind,
        search,
        table,
        note,
        trouble,
        detail,
        title,
        text,
        rights,
        shown_rights: RefCell::default(),
        project,
        remove,
        add,
        cancel_own,
    };
    let root = Root::alloc(mtm).set_ivars(Weak::from(page));
    // SAFETY: NSView's initializer, called once on the newly allocated object.
    let root: Retained<Root> = unsafe { msg_send![super(root), init] };
    root.addSubview(&content);
    pin_edges(&content, &root);
    (parts, root.into_super())
}

/// Opens the menu of the user's own sources under `button`.
pub(super) fn offer_sources(page: &ExtensionsPage, button: &NSButton) {
    let menu = NSMenu::new(page.mtm());
    for (title, action) in [
        (t("Aus Ordner installieren …"), sel!(ideExtensionsFolder:)),
        (t("Aus Git-Adresse installieren …"), sel!(ideExtensionsAddress:)),
    ] {
        let item = NSMenuItem::new(page.mtm());
        item.setTitle(&ns(title));
        // SAFETY: The page implements both actions and outlives the menu, which is gone when this returns.
        unsafe {
            item.setTarget(Some(page));
            item.setAction(Some(action));
        }
        menu.addItem(&item);
    }
    let under = NSPoint::new(0.0, button.bounds().size.height + space::XS);
    menu.popUpMenuPositioningItem_atLocation_inView(None, under, Some(button));
}

/// The list and the box it stands in.
fn list(page: &ExtensionsPage, width: f64) -> (Retained<NSTableView>, Retained<NSBox>) {
    let mtm = page.mtm();
    let table = NSTableView::new(mtm);
    table.setStyle(NSTableViewStyle::Inset);
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("extension"));
    table.addTableColumn(&column);
    table.setHeaderView(None);
    table.setBackgroundColor(&NSColor::clearColor());
    ui_size::keep(&*table, Aspect::Length, |table| {
        table.setRowHeight(ui_size::scaled(cells::HEIGHT));
    });
    set_label(&table, Some(t("Erweiterungen")));
    TableSource::attach(&table, page, ExtensionsPage::rows());
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&table));
    let frame = NSBox::new(mtm);
    frame.setBoxType(NSBoxType::Custom);
    frame.setTitlePosition(NSTitlePosition::NoTitle);
    frame.setBorderWidth(0.0);
    frame.setCornerRadius(RADIUS);
    frame.setFillColor(&paint::fill());
    frame.setContentViewMargins(NSSize::new(0.0, 0.0));
    frame.addSubview(&scroll);
    pin_edges(&scroll, &frame);
    activate([
        frame.widthAnchor().constraintEqualToConstant(width),
        frame.heightAnchor().constraintEqualToConstant(LIST),
    ]);
    (table, frame)
}

pub(super) fn row(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSStackView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setAlignment(NSLayoutAttribute::CenterY);
    row.setSpacing(space::S);
    for view in views {
        row.addArrangedSubview(view);
    }
    row
}

fn column(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSStackView> {
    let column = NSStackView::new(mtm);
    column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    column.setAlignment(NSLayoutAttribute::Leading);
    column.setSpacing(space::M);
    for view in views {
        column.addArrangedSubview(view);
    }
    column
}

/// A view that takes the room its row has left.
fn spacer(mtm: MainThreadMarker) -> Retained<NSView> {
    let spacer = NSView::new(mtm);
    spacer.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    spacer
}

fn wrapping(mtm: MainThreadMarker, width: f64) -> Retained<NSTextField> {
    let field = NSTextField::wrappingLabelWithString(&ns(""), mtm);
    field.setFont(Some(&style::small_system()));
    field.setTextColor(Some(&paint::text_muted()));
    field.setPreferredMaxLayoutWidth(width);
    field
}

impl Parts {
    pub(super) fn tab(&self) -> Tab {
        if self.tabs.selectedSegment() == 1 {
            Tab::Installed
        } else {
            Tab::Discover
        }
    }

    pub(super) fn query(&self) -> Query {
        let kind = usize::try_from(self.kind.indexOfSelectedItem() - 1).ok();
        Query {
            words: self.search.stringValue().to_string().trim().to_owned(),
            kind: kind.and_then(|at| kinds().get(at).copied()),
        }
    }

    pub(super) fn show_query(&self, tab: Tab, query: &Query) {
        self.tabs.setSelectedSegment(isize::from(tab == Tab::Installed));
        let kind = query.kind.and_then(|kind| kinds().iter().position(|one| *one == kind));
        let item = kind.map_or(0, |at| isize::try_from(at + 1).unwrap_or(0));
        self.kind.selectItemAtIndex(item);
        // What the user types on stays as it is.
        if self.query().words != query.words && self.search.currentEditor().is_none() {
            self.search.setStringValue(&ns(&query.words));
        }
    }

    /// Says where the list comes from, or why there is none, and what went wrong last.
    pub(super) fn show_note(&self, state: &State, is_empty: bool) {
        let note = match state.tab() {
            Tab::Discover => state.with_offer(|offer| match &offer.listing {
                Some(listing) if listing.outdated.is_some() => tf(
                    "{} ist nicht erreichbar. Das ist die zuletzt geladene Liste.",
                    &[ide_extensions::OPERATOR],
                ),
                Some(_) if is_empty && !offer.waiting => t("Dafür gibt es keine Erweiterung.").to_owned(),
                Some(listing) if listing.is_cut => tf(
                    "Die Liste kommt von {} und zeigt die {} beliebtesten. Die Suche findet weitere.",
                    &[
                        ide_extensions::OPERATOR,
                        &cells::number(ide_extensions::LONGEST_LIST as u64),
                    ],
                ),
                Some(_) => tf("Die Liste kommt von {}.", &[ide_extensions::OPERATOR]),
                None => offer
                    .failure
                    .clone()
                    .unwrap_or_else(|| t("Die Liste wird geladen …").to_owned()),
            }),
            Tab::Installed if is_empty && state.query() != Query::default() => {
                t("Dafür gibt es keine Erweiterung.").to_owned()
            }
            Tab::Installed if is_empty => t("Hier ist noch keine Erweiterung installiert.").to_owned(),
            Tab::Installed => t("Aktualisiert wird nur, wenn du es auslöst.").to_owned(),
        };
        self.note.setStringValue(&ns(&note));
        let trouble = state.trouble();
        self.trouble.setHidden(trouble.is_none());
        self.trouble.setStringValue(&ns(trouble.as_deref().unwrap_or("")));
        let busy = state.takes_own_source();
        self.add.setEnabled(!busy);
        self.cancel_own.setHidden(!busy);
    }

    pub(super) fn show_detail(&self, page: &ExtensionsPage, detail: Option<&Detail>, removable: bool) {
        self.remove.setEnabled(removable);
        self.detail.setHidden(detail.is_none());
        let Some(detail) = detail else { return };
        self.title.setStringValue(&ns(&detail.title));
        self.text.setStringValue(&ns(&detail.text.join("\n")));
        self.show_rights(page, &detail.rights);
        self.project.setHidden(detail.project.is_none());
        self.project.setToolTip(detail.project.as_deref().map(ns).as_deref());
        scale::follow(&self.detail);
    }

    /// The decision in line `at` of those shown.
    pub(super) fn right(&self, at: usize) -> Option<Decided> {
        self.shown_rights.borrow().get(at).cloned()
    }

    fn show_rights(&self, page: &ExtensionsPage, rights: &[Decided]) {
        self.rights.setHidden(rights.is_empty());
        if *self.shown_rights.borrow() == rights {
            return;
        }
        for view in self.rights.arrangedSubviews().iter() {
            view.removeFromSuperview();
        }
        let mtm = page.mtm();
        for (at, right) in rights.iter().enumerate() {
            let words = label(mtm, &right.text);
            words.setFont(Some(&style::small_system()));
            cells::give_way(&words);
            words.setToolTip(Some(&ns(&right.text)));
            let title = if right.allowed {
                t("Erlaubnis widerrufen")
            } else {
                t("Erneut fragen")
            };
            // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
            let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
            button.setControlSize(NSControlSize::Small);
            button.setTag(isize::try_from(at).unwrap_or(-1));
            set_action(&button, page, sel!(ideExtensionsRevoke:));
            set_label(&button, Some(&format!("{title}: {}", right.text)));
            let line = row(mtm, &[&words, &spacer(mtm), &button]);
            self.rights.addArrangedSubview(&line);
            line.widthAnchor()
                .constraintEqualToAnchor(&self.rights.widthAnchor())
                .setActive(true);
        }
        *self.shown_rights.borrow_mut() = rights.to_vec();
    }
}
