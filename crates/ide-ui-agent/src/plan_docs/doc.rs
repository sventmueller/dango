//! A plan as a document in a tab of its own: the plan on the left, where the user marks passages, and the comments
//! in a column on the right. A specification without a session (`spec.rs`) is laid out the same way.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use dispatch2::MainThreadBound;
use ide_thread::{Decision, PlanApproval, RequestState};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSControlSize, NSImageView, NSLayoutConstraint, NSScrollView, NSStackView, NSTextField, NSTextStorage,
    NSTextView, NSView,
};
use objc2_foundation::{NSAttributedString, NSObjectProtocol, NSRange, NSSize};
use splat_i18n::{t, tf};

use super::{PLAN_IN_DOC, PLAN_REJECT, PLAN_REVISE, PlanNote, locate};
use crate::cards::request::PLAN_APPROVE;
use crate::look::AgentLook as _;
use crate::markdown::{self, Tone};
use crate::{Agent, AgentKey};
use crate::{style, ui};
use ide_ui_common::paint;
use ide_ui_common::util::{activate, guarded, main_soon, ns};
use ide_ui_common::workspace_host::{TabDecor, TabKind, Tabs, Workspace};

/// The width of the comments' column at the default text size.
const COLUMN: f64 = 320.0;
/// The most of a document's width the comments' column takes, however large the text.
const COLUMN_SHARE: f64 = 0.55;

pub(crate) struct RootIvars {
    agent: AgentKey,
    entry: u64,
    docs: Weak<PlanDocs>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `DocRoot` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEPlanDocRoot"]
    #[ivars = RootIvars]
    pub(crate) struct DocRoot;

    unsafe impl NSObjectProtocol for DocRoot {}

    impl DocRoot {
        /// A closed tab takes its document with it.
        #[unsafe(method(viewDidMoveToWindow))]
        fn did_move_to_window(&self) {
            guarded((), || {
                if self.window().is_some() {
                    return;
                }
                let (agent, entry) = (self.ivars().agent, self.ivars().entry);
                let docs = MainThreadBound::new(self.ivars().docs.clone(), self.mtm());
                main_soon(move || {
                    let docs = MainThreadMarker::new().and_then(|mtm| docs.get(mtm).upgrade());
                    if let Some(docs) = docs {
                        (docs.docs.borrow_mut())
                            .retain(|d| !(d.agent == agent && d.entry == entry && d.root.window().is_none()));
                    }
                });
            });
        }
    }
);

/// The AI tab a plan is of, as its document reaches it.
pub(crate) struct Owner<'a> {
    pub(crate) mtm: MainThreadMarker,
    pub(crate) key: AgentKey,
    pub(crate) agent: &'a Agent,
    /// What the document's buttons and links send their actions to.
    pub(crate) target: &'a AnyObject,
}

/// An open plan document.
struct PlanDoc {
    agent: AgentKey,
    entry: u64,
    root: Retained<DocRoot>,
    frame: Frame,
    /// The plan's Markdown.
    plan: String,
    /// The plan as rendered, before its passages are marked.
    rendered: RefCell<Retained<NSAttributedString>>,
    buttons: [Retained<NSButton>; 4],
}

/// The open plan documents.
#[derive(Default)]
pub(crate) struct PlanDocs {
    docs: RefCell<Vec<Rc<PlanDoc>>>,
}

/// The document of plan `entry` of the AI tab `agent` among the open `docs`.
fn doc(docs: &PlanDocs, agent: AgentKey, entry: u64) -> Option<Rc<PlanDoc>> {
    (docs.docs.borrow().iter())
        .find(|d| d.agent == agent && d.entry == entry)
        .cloned()
}

fn storage(view: &NSTextView) -> Option<Retained<NSTextStorage>> {
    // SAFETY: The text view made by `scrollableTextView` owns its text system; asking for the storage keeps TextKit 2.
    unsafe { view.textStorage() }
}

/// Pins each of `views` into `root` with `constraints`, made once all of them are in it.
fn place(root: &NSView, views: &[&NSView], constraints: impl FnOnce() -> Vec<Retained<NSLayoutConstraint>>) {
    for view in views {
        root.addSubview(view);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
    }
    activate(constraints());
}

/// The comments' column: the list, scrolling, above `hint`, how comments reach the agent.
fn side(mtm: MainThreadMarker, notes: &NSStackView, hint: &NSTextField) -> Retained<NSView> {
    let side = NSView::new(mtm);
    let scroll = NSScrollView::new(mtm);
    let document = ide_ui_common::util::flipped(mtm);
    scroll.setDocumentView(Some(&document));
    scroll.setHasVerticalScroller(true);
    scroll.setDrawsBackground(false);
    document.addSubview(notes);
    ui::keep_padded(notes, &document, ui::insets(14.0, 14.0, 14.0, 14.0));
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    document
        .widthAnchor()
        .constraintEqualToAnchor(&scroll.contentView().widthAnchor())
        .setActive(true);
    place(&side, &[&scroll, hint], || {
        vec![
            scroll.topAnchor().constraintEqualToAnchor(&side.topAnchor()),
            scroll.leadingAnchor().constraintEqualToAnchor(&side.leadingAnchor()),
            scroll.trailingAnchor().constraintEqualToAnchor(&side.trailingAnchor()),
        ]
    });
    let room = [
        (scroll.bottomAnchor().constraintEqualToAnchor(&hint.topAnchor()), -10.0),
        (
            hint.leadingAnchor().constraintEqualToAnchor(&side.leadingAnchor()),
            14.0,
        ),
        (
            hint.trailingAnchor().constraintEqualToAnchor(&side.trailingAnchor()),
            -14.0,
        ),
        (hint.bottomAnchor().constraintEqualToAnchor(&side.bottomAnchor()), -14.0),
    ];
    for (constraint, points) in room {
        ui::keep_length(&constraint, points);
        constraint.setActive(true);
    }
    side
}

/// The parts of a document's tab that change with what it shows.
pub(crate) struct Frame {
    /// The document's text, where the user marks passages.
    pub(crate) text: Retained<NSTextView>,
    /// The comments' column.
    pub(crate) notes: Retained<NSStackView>,
    /// Where the document stands, in its head.
    pub(crate) state: Retained<NSTextField>,
    icon: Retained<NSImageView>,
    title: Retained<NSTextField>,
    hint: Retained<NSTextField>,
    buttons: Vec<Retained<NSButton>>,
    /// Holds the comments' column at its width.
    column: Retained<NSLayoutConstraint>,
}

impl Frame {
    /// Takes the text size the user chose for the agent tabs; the text and the comments are the caller's to show again.
    pub(crate) fn text_size_changed(&self) {
        ui::resize_icon(&self.icon, style::chat(15.0));
        self.title.setFont(Some(&style::bold(style::chat(15.0))));
        self.state.setFont(Some(&style::chat_small()));
        self.hint.setFont(Some(&style::chat_small()));
        for button in &self.buttons {
            ui::size_control(button, NSControlSize::Small);
        }
        self.column.setConstant(style::chat(COLUMN));
    }
}

/// `markdown` as a document shows it at the text size of now.
pub(crate) fn render(mtm: MainThreadMarker, markdown: &str) -> Retained<NSAttributedString> {
    markdown::render(mtm, markdown, style::chat(style::BODY + 1.0), Tone::Primary)
}

/// What a document's tab names in its head.
pub(crate) struct Heading<'a> {
    /// The symbol before the title, and what VoiceOver calls it.
    pub(crate) icon: (&'a str, &'a str),
    pub(crate) title: &'a str,
    /// How comments reach whoever reads them, below the comments.
    pub(crate) hint: &'a str,
}

/// Lays a document out in `root`: the head with `heading`, the state and `buttons`; the text on the left and the
/// comments' column on the right.
pub(crate) fn frame(mtm: MainThreadMarker, root: &NSView, heading: &Heading<'_>, buttons: &[&NSButton]) -> Frame {
    let scroll = NSTextView::scrollableTextView(mtm);
    let text = scroll
        .documentView()
        .and_then(|v| v.downcast::<NSTextView>().ok())
        .unwrap_or_else(|| NSTextView::new(mtm));
    text.setEditable(false);
    text.setSelectable(true);
    crate::text_size::keep(&*text, ide_ui_common::ui_size::Aspect::Insets, |text| {
        text.setTextContainerInset(NSSize::new(style::chat(28.0), style::chat(22.0)));
    });
    ide_ui_common::ground::see_through(&scroll);
    let icon = ui::icon(
        mtm,
        heading.icon.0,
        heading.icon.1,
        style::chat(15.0),
        &paint::text_muted(),
    );
    let title = ui::label(mtm, heading.title, &style::bold(style::chat(15.0)), &paint::text());
    let state = ui::label(mtm, "", &style::chat_small(), &paint::text_muted());
    let spacer = ui::spacer(mtm);
    let mut parts: Vec<&NSView> = vec![&icon, &title, &spacer, &state];
    parts.extend(buttons.iter().map(|button| -> &NSView { button }));
    let head = ui::row(mtm, 8.0, &parts);
    ui::keep_insets(&head, ui::insets(10.0, 16.0, 10.0, 14.0));
    let notes = ui::column(mtm, 8.0, &[]);
    for stack in [&head, &notes] {
        ui::keep_spacing(stack, 8.0);
    }
    let across = style::chat(COLUMN);
    let hint = ui::wrapping(
        mtm,
        heading.hint,
        &style::chat_small(),
        &paint::text_faint(),
        style::chat(COLUMN - 28.0),
    );
    ui::wrap_at_own_width(&hint);
    let side = side(mtm, &notes, &hint);
    let column = side.widthAnchor().constraintEqualToConstant(across);
    column.setPriority(900.0);
    let (line, divider) = (ui::separator(mtm), ui::separator(mtm));
    place(root, &[&head, &line, &scroll, &divider, &side], || {
        vec![
            head.topAnchor().constraintEqualToAnchor(&root.topAnchor()),
            head.leadingAnchor().constraintEqualToAnchor(&root.leadingAnchor()),
            head.trailingAnchor().constraintEqualToAnchor(&root.trailingAnchor()),
            line.topAnchor().constraintEqualToAnchor(&head.bottomAnchor()),
            line.leadingAnchor().constraintEqualToAnchor(&root.leadingAnchor()),
            line.trailingAnchor().constraintEqualToAnchor(&root.trailingAnchor()),
            line.heightAnchor().constraintEqualToConstant(1.0),
            scroll.topAnchor().constraintEqualToAnchor(&line.bottomAnchor()),
            scroll.leadingAnchor().constraintEqualToAnchor(&root.leadingAnchor()),
            scroll.bottomAnchor().constraintEqualToAnchor(&root.bottomAnchor()),
            scroll
                .trailingAnchor()
                .constraintEqualToAnchor(&divider.leadingAnchor()),
            divider.topAnchor().constraintEqualToAnchor(&line.bottomAnchor()),
            divider.bottomAnchor().constraintEqualToAnchor(&root.bottomAnchor()),
            divider.widthAnchor().constraintEqualToConstant(1.0),
            divider.trailingAnchor().constraintEqualToAnchor(&side.leadingAnchor()),
            side.topAnchor().constraintEqualToAnchor(&line.bottomAnchor()),
            side.bottomAnchor().constraintEqualToAnchor(&root.bottomAnchor()),
            side.trailingAnchor().constraintEqualToAnchor(&root.trailingAnchor()),
            column.clone(),
            side.widthAnchor()
                .constraintLessThanOrEqualToAnchor_multiplier(&root.widthAnchor(), COLUMN_SHARE),
        ]
    });
    Frame {
        text,
        notes,
        state,
        icon,
        title,
        hint,
        buttons: buttons.iter().map(|button| button.retain()).collect(),
        column,
    }
}

/// Shows `notes` in `frame`'s column, or `empty` while there are none, and marks their passages in `rendered`;
/// `editable` while the document takes comments, whose links go to `target`.
pub(crate) fn show_notes(
    mtm: MainThreadMarker,
    frame: &Frame,
    (rendered, notes): (&NSAttributedString, &[PlanNote]),
    target: &AnyObject,
    (empty, editable): (&str, bool),
) {
    if let Some(storage) = storage(&frame.text) {
        let selected = frame.text.selectedRange();
        storage.setAttributedString(&super::marked(rendered, notes));
        if selected.location + selected.length <= storage.length() {
            frame.text.setSelectedRange(selected);
        }
    }
    for view in frame.notes.arrangedSubviews().iter() {
        frame.notes.removeArrangedSubview(&view);
        view.removeFromSuperview();
    }
    let inner = style::chat(COLUMN - 28.0);
    if notes.is_empty() {
        let empty = ui::wrapping(mtm, empty, &style::chat_small(), &paint::text_muted(), inner);
        ui::wrap_at_own_width(&empty);
        ui::add_full_width(&frame.notes, &empty);
    } else {
        let list = super::note_list(mtm, target, notes, inner, (true, editable));
        ui::add_full_width(&frame.notes, &list);
    }
}

impl PlanDoc {
    fn build(docs: &Rc<PlanDocs>, tab: &Owner<'_>, entry: u64, plan: &str) -> Rc<PlanDoc> {
        let mtm = tab.mtm;
        let this = DocRoot::alloc(mtm).set_ivars(RootIvars {
            agent: tab.key,
            entry,
            docs: Rc::downgrade(docs),
        });
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let root: Retained<DocRoot> = unsafe { msg_send![super(this), init] };
        let tag = |what: u8| super::entry_tag(entry, what);
        let target = tab.target;
        let comment = ui::button(
            mtm,
            t("Kommentieren"),
            target,
            sel!(ideAgentPlanComment:),
            tag(PLAN_IN_DOC),
        );
        comment.setToolTip(Some(&ns(t(
            "Kommentiert die markierte Stelle, ohne Markierung den ganzen Plan",
        ))));
        let reject = ui::button(mtm, t("Plan ablehnen"), target, sel!(ideAgentPlan:), tag(PLAN_REJECT));
        reject.setToolTip(Some(&ns(t("Der Plan wird nicht umgesetzt, der Agent hält an"))));
        let revise = ui::button(
            mtm,
            t("Überarbeiten lassen"),
            target,
            sel!(ideAgentPlan:),
            tag(PLAN_REVISE),
        );
        let approve = ui::button(mtm, t("Plan annehmen"), target, sel!(ideAgentPlan:), tag(PLAN_APPROVE));
        approve.setBezelColor(Some(&paint::accent_ground()));
        let heading = Heading {
            icon: ("list.bullet.clipboard", t("Plan")),
            title: t("Plan zur Freigabe"),
            hint: t(
                "Kommentare gehen nur mit „Mit Kommentaren überarbeiten lassen“ an den Agenten, jeder unter der Stelle, die er meint.",
            ),
        };
        let buttons: [&NSButton; 4] = [&comment, &reject, &revise, &approve];
        let frame = frame(mtm, &root, &heading, &buttons);
        Rc::new(PlanDoc {
            agent: tab.key,
            entry,
            root,
            frame,
            plan: plan.to_string(),
            rendered: RefCell::new(render(mtm, plan)),
            buttons: [comment, reject, revise, approve],
        })
    }

    /// Shows `notes`, their marks in the text and where `plan` stands.
    fn show(&self, tab: &Owner<'_>, plan: &PlanApproval, notes: &[PlanNote]) {
        let pending = plan.state == RequestState::Pending;
        let empty = t("Markiere eine Stelle im Plan und wähle „Kommentieren“.");
        let rendered = self.rendered.borrow().clone();
        show_notes(tab.mtm, &self.frame, (&rendered, notes), tab.target, (empty, pending));
        let [comment, reject, revise, approve] = &self.buttons;
        comment.setEnabled(pending);
        for button in [reject, revise, approve] {
            button.setEnabled(pending && plan.request_id.is_some());
        }
        revise.setTitle(&ns(if notes.is_empty() {
            t("Überarbeiten lassen")
        } else {
            t("Mit Kommentaren überarbeiten lassen")
        }));
        self.frame.state.setStringValue(&ns(&state_text(plan)));
    }
}

/// Where `plan` stands, as the document's head says; nothing while it waits.
fn state_text(plan: &PlanApproval) -> String {
    match &plan.state {
        RequestState::Pending => String::new(),
        RequestState::Decided(Decision::Approved) => t("Plan angenommen").to_string(),
        RequestState::Decided(Decision::Rejected { stop: true, .. }) => t("Plan abgelehnt").to_string(),
        RequestState::Decided(Decision::Rejected { .. }) => t("Plan zurückgegeben").to_string(),
        _ => t("Plan ohne Entscheidung").to_string(),
    }
}

/// What names the document tab of plan `id` in the AI tab `agent`.
fn tab_key(agent: AgentKey, id: u64) -> String {
    format!("plan:{}:{id}", agent.get())
}

/// Closes the document tabs of the AI tab `agent` among the open `docs`, which closed, as their answers would go nowhere.
pub(crate) fn close_all(docs: &PlanDocs, controller: &Workspace, agent: AgentKey) {
    for id in open_entries(docs, agent) {
        if let Some(tab) = controller.tab_with_key(&tab_key(agent, id)) {
            controller.close_tab(tab);
        }
    }
}

/// Opens plan `id` of `tab`, as `plan` and `notes` now are, as a document titled `title` in a tab of its own among the
/// open `docs`, or selects the one already open.
pub(crate) fn open(
    docs: &Rc<PlanDocs>,
    controller: &Workspace,
    tab: &Owner<'_>,
    (id, plan, notes): (u64, &PlanApproval, &[PlanNote]),
    title: &str,
) {
    let key = tab_key(tab.key, id);
    if controller.select_tab(&key) {
        return focus(docs, controller, tab.key, id);
    }
    let doc = PlanDoc::build(docs, tab, id, &plan.plan);
    docs.docs.borrow_mut().push(doc.clone());
    doc.show(tab, plan, notes);
    let view: Retained<NSView> = Retained::into_super(doc.root.clone());
    let title = tf("Plan · {}", &[&crate::format::first_line(title, 32)]);
    let Some(tab_id) = controller.add_tab(TabKind::Plan, Some(key), &title, view) else {
        return;
    };
    controller.set_tab_tint(tab_id, &tab.agent.colour());
    if let Some(colors) = tab.agent.four_colours() {
        controller.set_tab_four_colours(tab_id, colors);
    }
    focus(docs, controller, tab.key, id);
}

/// Puts the keyboard focus on the plan among the open `docs`, where the keyboard marks passages to comment on.
fn focus(docs: &PlanDocs, controller: &Workspace, agent: AgentKey, id: u64) {
    if let (Some(window), Some(text)) = (controller.window(), text_in(docs, agent, id)) {
        window.makeFirstResponder(Some(&text));
    }
}

/// Shows plan `id`'s document, if it is among the open `docs`, as `plan` and `notes` now are.
pub(crate) fn show(docs: &PlanDocs, tab: &Owner<'_>, id: u64, plan: &PlanApproval, notes: &[PlanNote]) {
    if let Some(doc) = doc(docs, tab.key, id) {
        doc.show(tab, plan, notes);
    }
}

/// Takes the text size the user chose for the open `docs` of the AI tab `agent`, which are to be shown again after it.
pub(crate) fn text_size_changed(docs: &PlanDocs, mtm: MainThreadMarker, agent: AgentKey) {
    for doc in docs.docs.borrow().iter().filter(|d| d.agent == agent) {
        doc.frame.text_size_changed();
        *doc.rendered.borrow_mut() = render(mtm, &doc.plan);
    }
}

/// The plans of the AI tab `agent` that are open as documents among `docs`.
pub(crate) fn open_entries(docs: &PlanDocs, agent: AgentKey) -> Vec<u64> {
    (docs.docs.borrow().iter())
        .filter(|d| d.agent == agent)
        .map(|d| d.entry)
        .collect()
}

/// The text view of plan `id`'s document among the open `docs`.
pub(crate) fn text_in(docs: &PlanDocs, agent: AgentKey, id: u64) -> Option<Retained<NSTextView>> {
    doc(docs, agent, id).map(|d| d.frame.text.clone())
}

/// Selects the passage of `note` in plan `id`'s document among the open `docs` and points at it.
pub(crate) fn reveal(docs: &PlanDocs, agent: AgentKey, id: u64, note: &PlanNote) {
    let Some(doc) = doc(docs, agent, id) else { return };
    let text = &doc.frame.text;
    let units: Vec<u16> = text.string().to_string().encode_utf16().collect();
    if let Some((at, length)) = locate(&units, note) {
        let range = NSRange::new(at, length);
        text.setSelectedRange(range);
        text.scrollRangeToVisible(range);
        text.showFindIndicatorForRange(range);
    }
}

/// What an open plan document shows, for the self-test.
#[cfg(feature = "selftest")]
#[derive(Debug)]
pub struct DocSeen {
    /// The comments in its column.
    pub notes: usize,
    /// The passages marked in its text.
    pub marked: usize,
    /// Whether it still takes an answer.
    pub waiting: bool,
    /// What its head says about the plan.
    pub state: String,
    /// The title of the button that sends the comments.
    pub revise: String,
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
