//! What the tab of a draft is made of, from the top: who wrote it and the buttons, how it stands, the labelled fields,
//! the text and the attachments.

use std::cell::{Cell, RefCell};

use ide_central::model::draft::{Notice, action};
use ide_central::model::talk::marked;
use ide_central::wire::{Draft, DraftKind, DraftState, DraftText};
use ide_ui_common::panel::{EmptyState, empty_state};
use ide_ui_common::style::{self, space};
use ide_ui_common::util::{
    activate, auto_layout, hide_from_voiceover, label, ns, set_label, set_title_element, symbol,
};
use ide_ui_common::{build, paint, scale, ui_size};
use ide_ui_settings::form;
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions, NSButton, NSControlSize, NSFont, NSGridCellPlacement,
    NSGridRowAlignment, NSGridView, NSImageView, NSLayoutConstraintOrientation, NSLineBreakMode, NSScrollView,
    NSStackView, NSTextField, NSTextView, NSTokenField, NSView,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize};
use serde_json::Value;
use splat_i18n::{t, tf};

use super::{DraftView, attachments};
use crate::buttons::prominent;
use crate::host::host;

/// The room around everything.
const EDGE: f64 = 20.0;
/// The least height the text keeps.
const LEAST: f64 = 80.0;
/// How far a text view's own padding moves its words.
const LINE_PADDING: f64 = 5.0;

pub(super) struct Ui {
    /// All of the tab but what stands in its place.
    page: Retained<NSView>,
    by_ai: Retained<NSStackView>,
    marks: Retained<NSTextField>,
    attach: Retained<NSButton>,
    copy: Retained<NSButton>,
    discard: Retained<NSButton>,
    send: Retained<NSButton>,
    notices: Retained<NSStackView>,
    grid: Retained<NSGridView>,
    to: Retained<NSTokenField>,
    subject: Retained<NSTextField>,
    /// The arguments the user can change, by name.
    arguments: RefCell<Vec<(String, Retained<NSTextField>)>>,
    text: Retained<NSTextView>,
    files: Retained<NSStackView>,
    files_line: Retained<NSView>,
    /// Which rows the grid was drawn for.
    drawn: RefCell<Option<Rows>>,
    /// The attachments that are drawn, and whether they could be removed.
    drawn_files: RefCell<Option<(Vec<ide_central::wire::DraftAttachment>, bool)>>,
    instead: RefCell<Option<Retained<NSView>>>,
    /// The fields are being filled, which is no change of the user's.
    fills: Cell<bool>,
}

/// What decides which rows there are.
#[derive(Debug, Clone, PartialEq)]
struct Rows {
    has_to: bool,
    has_subject: bool,
    way: String,
    action: String,
    names: Vec<String>,
    fixed: Vec<(String, String)>,
}

impl Rows {
    fn of(draft: &Draft) -> Rows {
        let (names, fixed): (Vec<_>, Vec<_>) = draft.arguments.iter().partition(|(_, value)| value.is_string());
        let way = [draft.connection_name.as_str(), &draft.target].into_iter();
        let mut way: Vec<&str> = way.filter(|part| !part.is_empty()).collect();
        way.dedup();
        Rows {
            has_to: draft.kind == DraftKind::Mail || !draft.to.is_empty(),
            has_subject: draft.subject.is_some(),
            way: way.join(" · "),
            action: action(draft),
            names: names.into_iter().map(|(name, _)| name.clone()).collect(),
            fixed: fixed
                .into_iter()
                .map(|(name, value)| (name.clone(), value.to_string()))
                .collect(),
        }
    }
}

fn field(mtm: MainThreadMarker, view: &DraftView, name: &str) -> Retained<NSTextField> {
    let field = NSTextField::textFieldWithString(&ns(""), mtm);
    dress(&field, view, name);
    field
}

/// Gives `field` the size of the others and has it tell `view` of every change.
fn dress(field: &NSTextField, view: &DraftView, name: &str) {
    ui_size::set_system_font(field, style::BODY);
    set_label(field, Some(name));
    field.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    field.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    // SAFETY: The view keeps the field in its page, and the field its delegate as a zeroing weak reference.
    unsafe { field.setDelegate(Some(ProtocolObject::from_ref(view))) };
}

fn value(mtm: MainThreadMarker, words: &str) -> Retained<NSTextField> {
    let field = label(mtm, words);
    ui_size::set_system_font(&field, style::BODY);
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field.setSelectable(true);
    field.setToolTip(Some(&ns(words)));
    field.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    field
}

fn text_view(mtm: MainThreadMarker, view: &DraftView) -> (Retained<NSScrollView>, Retained<NSTextView>) {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 200.0));
    let text = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    text.setMinSize(NSSize::new(0.0, 0.0));
    text.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    text.setVerticallyResizable(true);
    text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    text.setRichText(false);
    text.setAllowsUndo(true);
    text.setContinuousSpellCheckingEnabled(true);
    text.setDrawsBackground(false);
    text.setTextColor(Some(&paint::text()));
    text.setInsertionPointColor(Some(&paint::text()));
    text.setTextContainerInset(NSSize::new(EDGE - LINE_PADDING, space::XL));
    ui_size::set_text_font(&text, &NSFont::systemFontOfSize(style::BODY));
    text.setAccessibilityLabel(Some(&ns(t("Text des Entwurfs"))));
    text.setDelegate(Some(ProtocolObject::from_ref(view)));
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&text));
    (scroll, text)
}

/// The mark that a model wrote the text, as symbol and words.
fn written_by(mtm: MainThreadMarker) -> Retained<NSStackView> {
    let words = t("Von KI geschrieben");
    let image = NSImageView::new(mtm);
    image.setImage(symbol("sparkles", words).as_deref());
    ui_size::follow_image_symbol(&image, style::symbol::SMALL);
    image.setContentTintColor(Some(&paint::icon_muted()));
    hide_from_voiceover(&image);
    let words = label(mtm, words);
    ui_size::set_system_font(&words, style::BODY);
    words.setTextColor(Some(&paint::text_muted()));
    build::hug(&words);
    build::row(mtm, space::S, &[&image, &words])
}

fn button(mtm: MainThreadMarker, view: &DraftView, title: &str, action: Sel) -> Retained<NSButton> {
    let button = build::push_button(mtm, title, view, action);
    ui_size::follow_control_size(&button, NSControlSize::Regular);
    build::hug(&button);
    button
}

impl Ui {
    pub(super) fn new(mtm: MainThreadMarker, view: &DraftView) -> Ui {
        let by_ai = written_by(mtm);
        let attach = button(mtm, view, t("Anhängen …"), sel!(ideDraftAttach:));
        let copy = button(mtm, view, t("Text kopieren"), sel!(ideDraftCopy:));
        let discard = button(mtm, view, t("Verwerfen …"), sel!(ideDraftDiscard:));
        let send = button(mtm, view, t("Senden"), sel!(ideDraftSend:));
        prominent(&send);
        let bar = build::row(
            mtm,
            space::M,
            &[&by_ai, &build::spacer(mtm), &attach, &copy, &discard, &send],
        );
        let marks = build::wrapping(mtm, "");
        ui_size::set_system_font(&marks, style::SMALL);
        marks.setTextColor(Some(&paint::text_muted()));
        let notices = build::column(mtm, space::M, &[]);
        let grid = NSGridView::new(mtm);
        grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
        grid.setColumnSpacing(space::M);
        grid.setRowSpacing(space::M);
        let head = build::column(mtm, space::XL, &[]);
        for part in [&*bar as &NSView, &marks, &notices, &grid] {
            build::add_full_width(&head, part);
        }
        let to = NSTokenField::new(mtm);
        if let Some(cell) = to.cell() {
            cell.setWraps(true);
        }
        dress(&to, view, form::plain(t("An:")));
        let (scroll, text) = text_view(mtm, view);
        let files = build::column(mtm, space::S, &[]);
        let files_line: Retained<NSView> = build::line(mtm).into_super();
        let page = laid_out(mtm, &head, &scroll, (&files_line, &files));
        scale::follow(&page);
        view.addSubview(&page);
        auto_layout(&[&page]);
        ide_ui_common::util::pin_edges(&page, view);
        Ui {
            page,
            by_ai,
            marks,
            attach,
            copy,
            discard,
            send,
            notices,
            grid,
            to,
            subject: field(mtm, view, t("Betreff")),
            arguments: RefCell::default(),
            text,
            files,
            files_line,
            drawn: RefCell::default(),
            drawn_files: RefCell::default(),
            instead: RefCell::default(),
            fills: Cell::default(),
        }
    }

    /// Lets the recipients wrap at the width they have in a tab `width` wide.
    pub(super) fn follow_width(&self, width: f64) {
        if self.grid.numberOfColumns() == 0 {
            return;
        }
        let labels = self.grid.columnAtIndex(0).width();
        let taken = if labels > 0.0 && labels < width { labels } else { 80.0 };
        let room = (width - 2.0 * EDGE - taken - space::M).max(60.0);
        if (self.to.preferredMaxLayoutWidth() - room).abs() > 0.5 {
            self.to.setPreferredMaxLayoutWidth(room);
            self.to.invalidateIntrinsicContentSize();
        }
    }

    /// What the fields say, `before` where there is no field for it.
    pub(super) fn written(&self, before: &DraftText) -> DraftText {
        let mut now = before.clone();
        if self.fills.get() {
            return now;
        }
        let Some(rows) = self.drawn.borrow().clone() else {
            return now;
        };
        if rows.has_to {
            let to = form::entries(&self.to).into_iter().map(|one| one.trim().to_owned());
            now.to = to.filter(|one| !one.is_empty()).collect();
        }
        if rows.has_subject {
            now.subject = Some(self.subject.stringValue().to_string());
        }
        for (name, field) in self.arguments.borrow().iter() {
            now.arguments
                .insert(name.clone(), Value::String(field.stringValue().to_string()));
        }
        now.text = self.text.string().to_string();
        now
    }

    #[cfg(feature = "selftest")]
    pub(super) fn write(&self, text: &str) {
        self.text.setString(&ns(text));
    }

    /// Shows how the draft of `view` stands; a field that says it already keeps its cursor.
    pub(super) fn show(&self, view: &DraftView) {
        let ivars = view.ivars();
        let draft = ivars.draft.borrow();
        let editing = ivars.editing.borrow();
        let shown = draft.as_ref().zip(editing.as_ref());
        self.page.setHidden(shown.is_none());
        self.show_instead(view, shown.is_none());
        let Some((draft, editing)) = shown else { return };
        self.fills.set(true);
        self.draw_rows(view, draft);
        self.fill(&editing.now);
        self.fills.set(false);
        let may_write = view.may_write();
        self.to.setEditable(may_write);
        self.subject.setEditable(may_write);
        self.text.setEditable(may_write);
        for (_, field) in self.arguments.borrow().iter() {
            field.setEditable(may_write);
        }
        self.by_ai.setHidden(!draft.by_ai || editing.is_edited());
        let marks = marked(draft.marks);
        self.marks.setStringValue(&ns(marks.unwrap_or_default()));
        self.marks.setHidden(marks.is_none());
        self.draw_notices(view, editing.is_outrun(draft));
        let may_attach = view.may_attach();
        let files = (draft.attachments.clone(), may_attach);
        if self.drawn_files.borrow().as_ref() != Some(&files) {
            attachments::draw(view, &self.files, &files.0, may_attach);
            self.files.setHidden(files.0.is_empty());
            self.files_line.setHidden(files.0.is_empty());
            self.drawn_files.replace(Some(files));
        }
        let is_open = draft.state == DraftState::Open && !ivars.is_gone.get();
        self.attach.setHidden(!is_open || !draft.takes_files);
        self.copy
            .setHidden(draft.state != DraftState::Unclear && !ivars.is_gone.get());
        self.send.setHidden(!is_open);
        self.discard
            .setHidden(!is_open && draft.state != DraftState::Unclear || ivars.is_gone.get());
        self.show_buttons(view);
    }

    pub(super) fn show_buttons(&self, view: &DraftView) {
        self.send.setEnabled(view.may_send());
        self.attach.setEnabled(view.may_attach() && !host().is_away());
        self.discard.setEnabled(view.may_discard());
        let ivars = view.ivars();
        if let Some((draft, editing)) = ivars.draft.borrow().as_ref().zip(ivars.editing.borrow().as_ref()) {
            self.by_ai.setHidden(!draft.by_ai || editing.is_edited());
        }
    }

    fn fill(&self, now: &DraftText) {
        let to = form::entries(&self.to);
        if to != now.to {
            form::set_entries(&self.to, &now.to);
        }
        put(&self.subject, now.subject.as_deref().unwrap_or_default());
        for (name, field) in self.arguments.borrow().iter() {
            put(
                field,
                now.arguments.get(name).and_then(Value::as_str).unwrap_or_default(),
            );
        }
        if self.text.string().to_string() != now.text {
            self.text.setString(&ns(&now.text));
        }
    }

    /// The labelled rows, made anew only where others are needed.
    fn draw_rows(&self, view: &DraftView, draft: &Draft) {
        let rows = Rows::of(draft);
        if self.drawn.borrow().as_ref() == Some(&rows) {
            return;
        }
        let mtm = view.mtm();
        let grid = &self.grid;
        while grid.numberOfRows() > 0 {
            for column in 0..grid.numberOfColumns() {
                if let Some(content) = grid.cellAtColumnIndex_rowIndex(column, 0).contentView() {
                    content.removeFromSuperview();
                }
            }
            grid.removeRowAtIndex(0);
        }
        let mut widest: f64 = 0.0;
        let mut add = |name: &str, content: &NSView| {
            let title = label(mtm, name);
            ui_size::set_system_font(&title, style::BODY);
            title.setTextColor(Some(&paint::text_muted()));
            build::hug(&title);
            widest = widest.max(title.fittingSize().width);
            if let Some(field) = content.downcast_ref::<NSTextField>() {
                set_title_element(field, &title);
            }
            let cells: [&NSView; 2] = [&title, content];
            grid.addRowWithViews(&NSArray::from_slice(&cells));
        };
        if rows.has_to {
            add(form::plain(t("An:")), &self.to);
        }
        if rows.has_subject {
            let is_mail = draft.kind == DraftKind::Mail;
            add(if is_mail { t("Betreff") } else { t("Titel") }, &self.subject);
        }
        let fields = rows.names.iter().map(|name| (name.clone(), field(mtm, view, name)));
        let fields: Vec<_> = fields.collect();
        for (name, field) in &fields {
            add(name, field);
        }
        for (name, said) in &rows.fixed {
            add(name, &value(mtm, said));
        }
        add(t("Über"), &value(mtm, &rows.way));
        if !rows.action.is_empty() && draft.kind != DraftKind::Mail {
            add(t("Aktion"), &value(mtm, &rows.action));
        }
        if grid.numberOfColumns() > 0 {
            let names = grid.columnAtIndex(0);
            names.setXPlacement(NSGridCellPlacement::Trailing);
            names.setWidth(widest.ceil());
            grid.columnAtIndex(1).setXPlacement(NSGridCellPlacement::Fill);
        }
        self.arguments.replace(fields);
        self.drawn.replace(Some(rows));
        self.follow_width(view.bounds().size.width);
    }

    fn draw_notices(&self, view: &DraftView, is_outrun: bool) {
        build::clear(&self.notices);
        let mtm = view.mtm();
        let ivars = view.ivars();
        let add = |notice: &Notice| build::add_full_width(&self.notices, &line(mtm, notice));
        let plain = |symbol, text: &str, fails| Notice {
            symbol,
            text: text.to_owned(),
            fails,
            works: false,
        };
        if ivars.is_gone.get() {
            let words = t("Dieser Entwurf wurde an anderer Stelle verworfen. Der Text steht nur noch hier.");
            add(&plain("trash", words, false));
        } else if let Some(notice) = view.notice() {
            add(&notice);
        }
        if let Some(why) = &*ivars.problem.borrow() {
            add(&plain("exclamationmark.triangle", why, true));
        }
        if let Some(away) = host().away() {
            let own = t(
                "Der Server ist nicht erreichbar. Was du änderst, bleibt hier und geht an ihn, sobald er wieder da ist.",
            );
            add(&plain(away.symbol, crate::away::text(&away, own), false));
            if away.leads {
                let lead = button(mtm, view, crate::away::title(), sel!(ideDraftServers:));
                self.notices.addArrangedSubview(&lead);
            }
        }
        if is_outrun && !ivars.is_gone.get() {
            let words = t(
                "Dieser Entwurf wurde inzwischen an anderer Stelle geändert. Hier steht noch deine Fassung, die so nicht gesendet wird.",
            );
            add(&plain("arrow.triangle.branch", words, false));
            let theirs = button(mtm, view, t("Andere Fassung zeigen"), sel!(ideDraftTheirs:));
            let mine = button(mtm, view, t("Meine Fassung behalten"), sel!(ideDraftMine:));
            self.notices
                .addArrangedSubview(&build::row(mtm, space::M, &[&theirs, &mine]));
        }
        self.notices.setHidden(self.notices.arrangedSubviews().is_empty());
    }

    /// Says why there is nothing to read, in place of the page.
    fn show_instead(&self, view: &DraftView, is_empty: bool) {
        if let Some(old) = self.instead.take() {
            old.removeFromSuperview();
        }
        if !is_empty {
            return;
        }
        let ivars = view.ivars();
        let problem = ivars.problem.borrow();
        let away = host().away();
        let mut lead = None;
        let (symbol, title, detail) = if ivars.is_gone.get() {
            (
                "envelope",
                t("Dieser Entwurf ist nicht mehr da"),
                t("Er wurde verworfen oder ist nach dem Senden abgelaufen."),
            )
        } else if let Some(away) = &away {
            lead = crate::away::button(away, view, sel!(ideDraftServers:));
            let own = t("Sobald der Server wieder da ist, steht hier der Entwurf.");
            (away.symbol, away.title.as_str(), crate::away::text(away, own))
        } else if let Some(why) = problem.as_deref() {
            ("exclamationmark.triangle", t("Der Entwurf lässt sich nicht lesen"), why)
        } else {
            return;
        };
        let state = EmptyState {
            symbol,
            title,
            detail,
            width: style::EXPLANATION_WIDTH * 1.4,
            semibold: false,
            button: lead,
        };
        let shown = Retained::into_super(empty_state(view.mtm(), state));
        view.addSubview(&shown);
        auto_layout(&[&shown]);
        activate([
            shown.centerXAnchor().constraintEqualToAnchor(&view.centerXAnchor()),
            shown.centerYAnchor().constraintEqualToAnchor(&view.centerYAnchor()),
        ]);
        self.instead.replace(Some(shown));
    }
}

fn put(field: &NSTextField, words: &str) {
    if field.stringValue().to_string() != words {
        field.setStringValue(&ns(words));
    }
}

/// `notice` as a line that wraps, with its symbol before it.
fn line(mtm: MainThreadMarker, notice: &Notice) -> Retained<NSStackView> {
    let words = build::wrapping(mtm, &notice.text);
    ui_size::set_system_font(&words, style::BODY);
    words.setTextColor(Some(&paint::text()));
    words.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    words.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    let row = if notice.works {
        let spinner = build::spinner(mtm, NSControlSize::Small);
        build::spin(&spinner, true);
        build::row(mtm, space::M, &[&spinner, &words])
    } else {
        let image = NSImageView::new(mtm);
        image.setImage(symbol(notice.symbol, "").as_deref());
        ui_size::follow_image_symbol(&image, style::symbol::SMALL);
        let tint = if notice.fails {
            paint::red()
        } else {
            paint::icon_muted()
        };
        image.setContentTintColor(Some(&tint));
        hide_from_voiceover(&image);
        build::hug(&image);
        build::row(mtm, space::M, &[&image, &words])
    };
    row.setDistribution(objc2_app_kit::NSStackViewDistribution::Fill);
    row.setAlignment(objc2_app_kit::NSLayoutAttribute::Top);
    row
}

/// The parts of the page one below the other; the text takes the height that is left.
fn laid_out(
    mtm: MainThreadMarker,
    head: &NSView,
    text: &NSView,
    (files_line, files): (&NSView, &NSStackView),
) -> Retained<NSView> {
    let page = NSView::new(mtm);
    let line = build::line(mtm);
    let foot = build::column(mtm, space::L, &[]);
    build::add_full_width(&foot, files_line);
    let inset = NSView::new(mtm);
    inset.addSubview(files);
    build::add_full_width(&foot, &inset);
    for part in [head, &*line as &NSView, text, &foot] {
        page.addSubview(part);
    }
    auto_layout(&[head, &line, text, &foot, files]);
    let least = text.heightAnchor().constraintGreaterThanOrEqualToConstant(LEAST);
    least.setPriority(600.0);
    activate([
        head.topAnchor()
            .constraintEqualToAnchor_constant(&page.topAnchor(), space::SECTION),
        head.leadingAnchor()
            .constraintEqualToAnchor_constant(&page.leadingAnchor(), EDGE),
        head.trailingAnchor()
            .constraintEqualToAnchor_constant(&page.trailingAnchor(), -EDGE),
        line.topAnchor()
            .constraintEqualToAnchor_constant(&head.bottomAnchor(), space::XL),
        line.leadingAnchor().constraintEqualToAnchor(&page.leadingAnchor()),
        line.trailingAnchor().constraintEqualToAnchor(&page.trailingAnchor()),
        text.topAnchor().constraintEqualToAnchor(&line.bottomAnchor()),
        text.leadingAnchor().constraintEqualToAnchor(&page.leadingAnchor()),
        text.trailingAnchor().constraintEqualToAnchor(&page.trailingAnchor()),
        text.bottomAnchor().constraintEqualToAnchor(&foot.topAnchor()),
        least,
        files.topAnchor().constraintEqualToAnchor(&inset.topAnchor()),
        files
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&inset.leadingAnchor(), EDGE),
        files
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&inset.trailingAnchor(), -EDGE),
        files.bottomAnchor().constraintEqualToAnchor(&inset.bottomAnchor()),
        foot.leadingAnchor().constraintEqualToAnchor(&page.leadingAnchor()),
        foot.trailingAnchor().constraintEqualToAnchor(&page.trailingAnchor()),
        foot.bottomAnchor()
            .constraintEqualToAnchor_constant(&page.bottomAnchor(), -space::L),
    ]);
    page
}

/// What VoiceOver calls a button about the file `name`.
pub(super) fn about(button: &NSButton, title: &str, name: &str) {
    set_label(button, Some(&tf("{}: {}", &[title, name])));
}
