//! Building the views of the Git panel: from the first time it shows until it stayed out of view for as long as the
//! app's style says; and what happens as its page comes into view.

use std::rc::Rc;

use objc2::rc::{Retained, Weak};
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBezelStyle, NSBorderType, NSBox, NSBoxType, NSButton, NSColor, NSControlSize, NSFont,
    NSImageView, NSLayoutAttribute, NSLayoutConstraintOrientation, NSLineBreakMode, NSPopUpButton, NSProgressIndicator,
    NSProgressIndicatorStyle, NSScrollView, NSStackView, NSStackViewDistribution, NSStackViewGravity, NSTextField,
    NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::t;

#[cfg(feature = "messages")]
use super::ai_box::AiBox;
use super::commit_field::CommitTextView;
use super::host::{style, with_panel};
use super::model::Phase;
use super::panel::GitPanel;
use super::rows::GitOutlineView;
use super::ui::{BANNER_INSET, Banner, MARGIN, PROBLEM_INSET, Ui, text_width};
use ide_ui_common::panel::{header_button, header_row};
use ide_ui_common::ui_size::{self, Aspect};
use ide_ui_common::util::{
    GIT_SYMBOL, activate, borderless_button, context_menu, guarded, label, ns, pin_edges, pin_sides, set_action,
    set_double_action, set_outline_source,
};

const MESSAGE_HEIGHT: f64 = 62.0;
/// How far a borderless button sets its title in from its own edge.
const LINK_BEARING: f64 = 2.0;

define_class!(
    // SAFETY: NSView has no subclassing requirements and `GitPage` does not implement Drop.
    /// The panel's page, which tells the panel of the id it holds when it comes into view.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEGitPage"]
    #[ivars = u64]
    struct GitPage;

    unsafe impl NSObjectProtocol for GitPage {}

    impl GitPage {
        #[unsafe(method(viewDidUnhide))]
        fn did_unhide(&self) {
            guarded((), || with_panel(*self.ivars(), GitPanel::came_into_view));
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn did_move_to_window(&self) {
            guarded((), || with_panel(*self.ivars(), GitPanel::came_into_view));
        }
    }
);

impl GitPage {
    fn new(mtm: MainThreadMarker, panel: u64) -> Retained<GitPage> {
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(GitPage::alloc(mtm).set_ivars(panel)), init] }
    }
}

impl GitPanel {
    /// The views, built now if they are not, showing what the panel read; they go once they stayed out of view for
    /// as long as the app's style says.
    pub(crate) fn built_ui(&self) -> Rc<Ui> {
        if let Some(ui) = self.ui() {
            return ui;
        }
        let ui = Rc::new(build(self.mtm(), self));
        self.composer().restore(&ui);
        *self.ivars().ui.borrow_mut() = Some(ui.clone());
        if let Some(unused) = style().keeps_views {
            let id = self.id();
            let away = move || with_panel(id, GitPanel::drop_ui);
            ide_ui_common::panel::watch_view(&ui.page, || {}, Some((unused, Box::new(away))));
        }
        ui.show_placeholder();
        self.show_phase();
        ui
    }

    /// Lets go of the views, which stayed out of view; what the panel read stays, and the commit message with it.
    pub(crate) fn drop_ui(&self) {
        let Some(ui) = self.ivars().ui.borrow_mut().take() else {
            return;
        };
        self.composer().keep(&ui);
        ui.page.removeFromSuperview();
        ui.header.removeFromSuperview();
        self.list().release();
        self.watch().release();
        ide_core::memory::give_back_soon();
    }

    /// Whether the page is out of view or not built, where the list waits with reloading until it comes back.
    pub(crate) fn out_of_view(&self) -> bool {
        self.ui()
            .is_none_or(|ui| ui.page.window().is_none() || ui.page.isHiddenOrHasHiddenAncestor())
    }

    /// Whether the panel shows something on screen: its page in a visible window, or the branch in the toolbar of one.
    pub(crate) fn on_view(&self) -> bool {
        let page_shows = self.ui().is_some_and(|ui| {
            !ui.page.isHiddenOrHasHiddenAncestor() && ui.page.window().is_some_and(|window| window.isVisible())
        });
        page_shows
            || self
                .shared()
                .is_some_and(|shared| shared.shows_branch(self.ivars().controller))
    }

    /// The page came into view: the list catches up with what changed while it was away, git is read where it changed
    /// meanwhile, and the commits' ages are said again from now on.
    fn came_into_view(&self) {
        if self.out_of_view() {
            return;
        }
        self.list().catch_up(self);
        self.watch().came_into_view(self);
    }
}

/// The views of `panel`, which their controls send their actions to.
fn build(mtm: MainThreadMarker, panel: &GitPanel) -> Ui {
    let page: Retained<NSView> = GitPage::new(mtm, panel.id()).into_super();
    let empty = NSView::new(mtm);
    let content = NSStackView::new(mtm);
    content.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    content.setAlignment(NSLayoutAttribute::Leading);
    content.setDistribution(NSStackViewDistribution::Fill);
    ui_size::follow_spacing(&content, ide_ui_common::style::space::M);
    for view in [&*empty, &content as &NSView] {
        page.addSubview(view);
        pin_edges(view, &page);
    }
    let (header, distance, [fetch, pull, push]) = header(mtm, panel);
    let (branch_row, branch) = branch_row(mtm);
    let untrusted = untrusted_row(mtm, panel);
    let (progress_row, progress, progress_label, cancel) = progress_row(mtm, panel);
    let banner = banner(mtm, panel);
    let (problem_row, problem_label, problem_output) = problem_row(mtm, panel);
    let (message_box, message, placeholder) = message_box(mtm, panel);
    #[cfg(feature = "messages")]
    let ai = super::ai_box::button(mtm, panel, &message_box);
    #[cfg(feature = "messages")]
    let ai_box = AiBox::new(mtm, panel);
    let (commit_row, amend, commit) = commit_row(mtm, panel);
    let (list, outline) = outline(mtm, panel);
    for (view, inset) in [
        (&*branch_row as &NSView, MARGIN),
        (&untrusted, MARGIN),
        (&progress_row, MARGIN),
        (&banner.view, MARGIN),
        (&problem_row, MARGIN),
        (&message_box, MARGIN),
        #[cfg(feature = "messages")]
        (&ai_box.view, MARGIN),
        (&commit_row, MARGIN),
        (&list, 0.0),
    ] {
        content.addArrangedSubview(view);
        pin_sides(view, &content, inset);
        view.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Vertical);
    }
    list.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
    follow_wrap_width(&problem_label, &page, PROBLEM_INSET);
    follow_wrap_width(&banner.detail, &page, BANNER_INSET);
    progress_row.setHidden(true);
    banner.view.setHidden(true);
    problem_row.setHidden(true);
    untrusted.setHidden(true);
    content.setHidden(true);
    header.setHidden(!style().header_always);
    #[cfg(feature = "messages")]
    ai_box.view.setHidden(true);
    Ui {
        page,
        header,
        empty,
        content,
        branch,
        distance,
        fetch,
        pull,
        push,
        progress_row,
        progress,
        progress_label,
        cancel,
        banner,
        untrusted,
        problem_row,
        problem_label,
        problem_output,
        message: message.into_super(),
        placeholder,
        #[cfg(feature = "messages")]
        ai,
        #[cfg(feature = "messages")]
        ai_box,
        amend,
        commit,
        outline: outline.into_super(),
    }
}

impl Ui {
    /// Shows the repository's controls when it is ready, else an explanation of why not and what helps.
    pub(crate) fn show_phase(&self, panel: &GitPanel, phase: &Phase) {
        let mtm = panel.mtm();
        self.content.setHidden(*phase != Phase::Ready);
        self.header.setHidden(*phase != Phase::Ready && !style().header_always);
        self.empty.setHidden(*phase == Phase::Ready);
        for subview in self.empty.subviews().iter() {
            subview.removeFromSuperview();
        }
        let missing = super::text::problem(&ide_git::Error::GitMissing).message;
        let (symbol_name, title, detail, button): (&str, &str, &str, Option<(&str, Sel)>) = match phase {
            Phase::Ready => return,
            Phase::Loading => (GIT_SYMBOL, t("Git"), t("Das Repository wird gelesen …"), None),
            Phase::Untrusted => (
                "lock.shield",
                t("Ordner nicht vertraut"),
                t("Git startet erst, wenn du diesem Ordner vertraust."),
                Some((t("Ordner vertrauen …"), sel!(ideGitTrust:))),
            ),
            Phase::NoGit => ("exclamationmark.triangle", t("Git fehlt"), &missing, None),
            Phase::WaitsForServer => (
                "server.rack",
                t("Auf dem Server ausführen?"),
                t(
                    "Git läuft dann auf dem Server, mit der Konfiguration und den Hooks des Projekts dort. Erlaube das nur für einen Server und Ordner, denen du vertraust; ein anderer fragt erneut.",
                ),
                Some((t("Auf dem Server ausführen …"), sel!(ideGitRunThere:))),
            ),
            Phase::NotRepository => (
                GIT_SYMBOL,
                t("Kein Git-Repository"),
                t("Dieser Ordner wird noch nicht mit Git versioniert."),
                Some((t("Repository anlegen"), sel!(ideGitInit:))),
            ),
            Phase::Failed(message) => (
                "exclamationmark.triangle",
                t("Git meldet einen Fehler"),
                message.as_str(),
                Some((t("Erneut versuchen"), sel!(ideGitRetry:))),
            ),
        };
        let state = ide_ui_common::panel::empty_state(
            mtm,
            ide_ui_common::panel::EmptyState {
                symbol: symbol_name,
                title,
                detail,
                width: style().explanation_width,
                semibold: false,
                button: button.map(|(title, action)| ide_ui_common::panel::EmptyButton::Push {
                    title,
                    target: panel,
                    action,
                }),
            },
        );
        self.empty.addSubview(&state);
        state.setTranslatesAutoresizingMaskIntoConstraints(false);
        let raised = state
            .centerYAnchor()
            .constraintEqualToAnchor_constant(&self.empty.centerYAnchor(), -40.0);
        ui_size::follow_length(&raised, -40.0);
        activate([
            state
                .centerXAnchor()
                .constraintEqualToAnchor(&self.empty.centerXAnchor()),
            raised,
            state
                .leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor_constant(&self.empty.leadingAnchor(), 16.0),
            state
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&self.empty.trailingAnchor(), -16.0),
        ]);
    }
}

/// Keeps the width `label` wraps at, once it was given one, fitting `page` at the interface size.
fn follow_wrap_width(label: &NSTextField, page: &NSView, inset: f64) {
    let page = Weak::from(page);
    ui_size::keep(label, Aspect::Layout, move |label| {
        if let Some(page) = page.load()
            && label.preferredMaxLayoutWidth() > 0.0
        {
            label.setPreferredMaxLayoutWidth(text_width(&page, inset));
        }
    });
}

/// The banner of `panel` while a merge or rebase waits.
fn banner(mtm: MainThreadMarker, panel: &GitPanel) -> Banner {
    let view = NSBox::new(mtm);
    view.setBoxType(NSBoxType::Custom);
    view.setTitlePosition(NSTitlePosition::NoTitle);
    view.setBorderWidth(0.0);
    view.setFillColor(&NSColor::systemOrangeColor().colorWithAlphaComponent(0.16));
    ui_size::keep(&*view, Aspect::Layout, |view| {
        view.setCornerRadius(ui_size::scaled(6.0));
        view.setContentViewMargins(NSSize::new(ui_size::scaled(BANNER_INSET / 2.0), ui_size::scaled(6.0)));
    });
    let title = label(mtm, "");
    ui_size::set_font(&title, &NSFont::boldSystemFontOfSize(NSFont::smallSystemFontSize()));
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let detail = NSTextField::wrappingLabelWithString(&ns(""), mtm);
    ui_size::set_font(&detail, &ide_ui_common::style::small_system());
    detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
    // Text in the sidebar never makes it wider; it wraps or is cut instead.
    for text in [&title, &detail] {
        text.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    }
    let button = |title: &str, action: Sel| {
        // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
        let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(title), None, None, mtm) };
        set_action(&button, panel, action);
        button.setBezelStyle(NSBezelStyle::Push);
        ui_size::follow_control_size(&button, NSControlSize::Small);
        ui_size::set_font(&button, &ide_ui_common::style::small_system());
        button.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
        button
    };
    let resume = button(t("Fortsetzen"), sel!(ideGitContinue:));
    let abort = button(t("Vorgang abbrechen …"), sel!(ideGitAbort:));
    let buttons = NSStackView::new(mtm);
    buttons.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    ui_size::follow_spacing(&buttons, ide_ui_common::style::space::S);
    buttons.addArrangedSubview(&resume);
    buttons.addArrangedSubview(&abort);
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    ui_size::follow_spacing(&stack, ide_ui_common::style::space::XS);
    for row in [&*title as &NSView, &detail, &buttons] {
        stack.addArrangedSubview(row);
    }
    if let Some(content) = view.contentView() {
        content.addSubview(&stack);
        pin_edges(&stack, &content);
    }
    Banner {
        view,
        title,
        detail,
        resume,
        abort,
    }
}

type Header = (Retained<NSStackView>, Retained<NSTextField>, [Retained<NSButton>; 3]);

/// The branch's popup across the panel's width.
fn branch_row(mtm: MainThreadMarker) -> (Retained<NSStackView>, Retained<NSPopUpButton>) {
    let popup = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(120.0, 24.0)),
        false,
    );
    ui_size::follow_control_size(&popup, NSControlSize::Small);
    ui_size::set_font(&popup, &ide_ui_common::style::small_system());
    ide_ui_common::util::set_label(&popup, Some(t("Branch")));
    popup.setToolTip(Some(&ns(t("Branch wechseln oder anlegen"))));
    popup.setContentCompressionResistancePriority_forOrientation(200.0, NSLayoutConstraintOrientation::Horizontal);
    popup.setContentHuggingPriority_forOrientation(200.0, NSLayoutConstraintOrientation::Horizontal);
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.addView_inGravity(&popup, NSStackViewGravity::Leading);
    (row, popup)
}

fn header(mtm: MainThreadMarker, panel: &GitPanel) -> Header {
    let distance = label(mtm, "");
    ui_size::set_font(
        &distance,
        &NSFont::monospacedDigitSystemFontOfSize_weight(
            NSFont::smallSystemFontSize(),
            ide_ui_common::constant!(objc2_app_kit::NSFontWeightRegular),
        ),
    );
    distance.setTextColor(Some(&NSColor::secondaryLabelColor()));
    let button = |name: &str, title: &str, action: Sel| header_button(mtm, name, title, Some(panel), action);
    let fetch = button("arrow.triangle.2.circlepath", t("Fetch"), sel!(ideGitFetch:));
    let pull = button("arrow.down.circle", t("Pull"), sel!(ideGitPull:));
    let push = button("arrow.up.circle", t("Push"), sel!(ideGitPush:));
    let row = header_row(mtm);
    for view in [&*distance as &NSView, &fetch, &pull, &push] {
        row.addArrangedSubview(view);
    }
    let before = distance.clone();
    ui_size::keep(&*row, Aspect::Layout, move |row| {
        row.setCustomSpacing_afterView(ui_size::scaled(ide_ui_common::style::space::S), &before);
    });
    (row, distance, [fetch, pull, push])
}

fn progress_row(
    mtm: MainThreadMarker,
    panel: &GitPanel,
) -> (
    Retained<NSStackView>,
    Retained<NSProgressIndicator>,
    Retained<NSTextField>,
    Retained<NSButton>,
) {
    let progress = NSProgressIndicator::new(mtm);
    progress.setStyle(NSProgressIndicatorStyle::Bar);
    progress.setControlSize(NSControlSize::Small);
    progress.setIndeterminate(true);
    progress.setMinValue(0.0);
    progress.setMaxValue(100.0);
    progress.setTranslatesAutoresizingMaskIntoConstraints(false);
    let width = progress.widthAnchor().constraintEqualToConstant(56.0);
    ui_size::follow_length(&width, 56.0);
    width.setActive(true);
    let text = label(mtm, "");
    ui_size::set_font(&text, &ide_ui_common::style::small_system());
    text.setTextColor(Some(&NSColor::secondaryLabelColor()));
    text.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    text.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    let cancel = ui_size::symbol_button(
        mtm,
        "xmark.circle.fill",
        t("Abbrechen"),
        ide_ui_common::style::symbol::SMALL,
        Some(panel),
        sel!(ideGitCancel:),
    );
    cancel.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    ui_size::follow_spacing(&row, ide_ui_common::style::space::S);
    row.addView_inGravity(&progress, NSStackViewGravity::Leading);
    row.addView_inGravity(&text, NSStackViewGravity::Leading);
    row.addView_inGravity(&cancel, NSStackViewGravity::Trailing);
    (row, progress, text, cancel)
}

/// The note that git runs without the repository's hooks, filters and helpers, with the way to trust the workspace.
fn untrusted_row(mtm: MainThreadMarker, panel: &GitPanel) -> Retained<NSView> {
    let icon = NSImageView::new(mtm);
    ui_size::follow_symbol_image(&icon, "lock.shield", "");
    icon.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    ide_ui_common::util::hide_from_voiceover(&icon);
    icon.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    let text = label(mtm, t("Arbeitsbereich nicht vertraut"));
    ui_size::set_font(&text, &ide_ui_common::style::small_system());
    text.setTextColor(Some(&NSColor::secondaryLabelColor()));
    text.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    text.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    let trust = borderless_button(mtm, t("Arbeitsbereich vertrauen"), Some(panel), sel!(ideGitTrust:));
    ui_size::set_font(&trust, &ide_ui_common::style::small_system());
    trust.setContentTintColor(Some(&NSColor::controlAccentColor()));
    trust.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    let row = NSView::new(mtm);
    for part in [&*icon as &NSView, &text, &trust] {
        part.setTranslatesAutoresizingMaskIntoConstraints(false);
        row.addSubview(part);
    }
    let gap = text
        .leadingAnchor()
        .constraintEqualToAnchor_constant(&icon.trailingAnchor(), ide_ui_common::style::space::S);
    ui_size::follow_length(&gap, ide_ui_common::style::space::S);
    activate([
        icon.leadingAnchor().constraintEqualToAnchor(&row.leadingAnchor()),
        icon.centerYAnchor().constraintEqualToAnchor(&text.centerYAnchor()),
        gap,
        text.topAnchor().constraintEqualToAnchor(&row.topAnchor()),
        text.trailingAnchor()
            .constraintLessThanOrEqualToAnchor(&row.trailingAnchor()),
        trust
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&text.leadingAnchor(), -LINK_BEARING),
        trust.topAnchor().constraintEqualToAnchor(&text.bottomAnchor()),
        trust
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor(&row.trailingAnchor()),
        trust.bottomAnchor().constraintEqualToAnchor(&row.bottomAnchor()),
    ]);
    row
}

fn problem_row(
    mtm: MainThreadMarker,
    panel: &GitPanel,
) -> (Retained<NSStackView>, Retained<NSTextField>, Retained<NSButton>) {
    let icon = NSImageView::new(mtm);
    ui_size::follow_symbol_image(&icon, "exclamationmark.triangle.fill", t("Fehler"));
    icon.setContentTintColor(Some(&NSColor::systemOrangeColor()));
    icon.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    let text = NSTextField::wrappingLabelWithString(&ns(""), mtm);
    ui_size::set_font(&text, &ide_ui_common::style::small_system());
    text.setSelectable(true);
    let output = borderless_button(mtm, t("Details …"), Some(panel), sel!(ideGitShowOutput:));
    ui_size::set_font(&output, &ide_ui_common::style::small_system());
    output.setContentTintColor(Some(&NSColor::controlAccentColor()));
    let dismiss = ui_size::symbol_button(
        mtm,
        "xmark",
        t("Meldung schließen"),
        10.0,
        Some(panel),
        sel!(ideGitDismissProblem:),
    );
    dismiss.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    let texts = NSStackView::new(mtm);
    texts.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    texts.setAlignment(NSLayoutAttribute::Leading);
    ui_size::follow_spacing(&texts, ide_ui_common::style::space::XXS);
    texts.addArrangedSubview(&text);
    texts.addArrangedSubview(&output);
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setAlignment(NSLayoutAttribute::Top);
    ui_size::follow_spacing(&row, ide_ui_common::style::space::S);
    row.addView_inGravity(&icon, NSStackViewGravity::Leading);
    row.addView_inGravity(&texts, NSStackViewGravity::Leading);
    row.addView_inGravity(&dismiss, NSStackViewGravity::Trailing);
    row.setAccessibilityLabel(Some(&ns(t("Git-Meldung"))));
    (row, text, output)
}

/// The message field with its placeholder on top, in a view of their own: a scroll view draws its clip view over
/// subviews added to it.
fn message_box(
    mtm: MainThreadMarker,
    panel: &GitPanel,
) -> (Retained<NSView>, Retained<CommitTextView>, Retained<NSTextField>) {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(220.0, MESSAGE_HEIGHT));
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    let text = CommitTextView::new(mtm, frame);
    ui_size::keep(&*text, Aspect::Font, |text| {
        text.setFont(Some(&ui_size::system(NSFont::systemFontSize())));
        text.keep_corner_free();
    });
    text.setTextContainerInset(NSSize::new(2.0, 4.0));
    text.setDelegate(Some(ProtocolObject::from_ref(panel)));
    text.setAccessibilityLabel(Some(&ns(t("Commit-Nachricht"))));
    scroll.setDocumentView(Some(&text));
    let container = NSView::new(mtm);
    container.addSubview(&scroll);
    pin_edges(&scroll, &container);
    let height = container.heightAnchor().constraintEqualToConstant(MESSAGE_HEIGHT);
    ui_size::follow_length(&height, MESSAGE_HEIGHT);
    height.setActive(true);
    let placeholder = label(mtm, "");
    placeholder.setTextColor(Some(&NSColor::tertiaryLabelColor()));
    ui_size::set_system_font(&placeholder, NSFont::systemFontSize());
    placeholder.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    placeholder
        .setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    ide_ui_common::util::hide_from_voiceover(&placeholder);
    container.addSubview(&placeholder);
    placeholder.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        placeholder
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&container.leadingAnchor(), 9.0),
        placeholder
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&container.trailingAnchor(), -6.0),
        placeholder
            .topAnchor()
            .constraintEqualToAnchor_constant(&container.topAnchor(), 5.0),
    ]);
    (container, text, placeholder)
}

fn commit_row(
    mtm: MainThreadMarker,
    panel: &GitPanel,
) -> (Retained<NSStackView>, Retained<NSButton>, Retained<NSButton>) {
    // SAFETY: The panel answers the action with a method that takes the sender; `set_action` checks it again.
    let amend = unsafe { NSButton::checkboxWithTitle_target_action(&ns(t("Letzten Commit ändern")), None, None, mtm) };
    set_action(&amend, panel, sel!(ideGitAmend:));
    ui_size::follow_control_size(&amend, NSControlSize::Small);
    ui_size::set_font(&amend, &ide_ui_common::style::small_system());
    amend.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
    let commit = unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Commit")), None, None, mtm) };
    set_action(&commit, panel, sel!(ideGitCommit:));
    commit.setBezelStyle(NSBezelStyle::Push);
    ui_size::follow_control_size(&commit, NSControlSize::Small);
    // AppKit leaves the regular font on a button whose control size shrinks.
    ui_size::set_system_font(&commit, NSFont::systemFontSize());
    commit.setBezelColor(Some(&NSColor::controlAccentColor()));
    commit.setToolTip(Some(&ns(t("Committen (⌘↩)"))));
    let more = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(28.0, 22.0)),
        true,
    );
    ui_size::follow_control_size(&more, NSControlSize::Small);
    more.setTranslatesAutoresizingMaskIntoConstraints(false);
    let width = more.widthAnchor().constraintEqualToConstant(34.0);
    ui_size::follow_length(&width, 34.0);
    width.setActive(true);
    ide_ui_common::util::set_label(&more, Some(t("Weitere Commit-Aktionen")));
    more.setToolTip(Some(&ns(t("Weitere Commit-Aktionen"))));
    if let Some(menu) = more.menu() {
        menu.addItem(&ide_ui_common::util::item(mtm, "", None, ""));
        let entries: &[(&str, Option<Sel>)] = &[
            (t("Committen und pushen"), Some(sel!(ideGitCommitPush:))),
            (t("Committen und synchronisieren"), Some(sel!(ideGitCommitSync:))),
            ("", None),
            (t("Stash …"), Some(sel!(ideGitStash:))),
            (t("Nur Vorgemerktes stashen"), Some(sel!(ideGitStashStaged:))),
            #[cfg(feature = "messages")]
            ("", None),
            #[cfg(feature = "messages")]
            (t("Commit-Nachricht erzeugen"), Some(sel!(ideGitMessage:))),
            #[cfg(feature = "messages")]
            (t("Gesendeten Inhalt zeigen"), Some(sel!(ideGitShowSent:))),
        ];
        for (title, action) in entries {
            let Some(action) = *action else {
                menu.addItem(&ide_ui_common::util::separator(mtm));
                continue;
            };
            let entry = ide_ui_common::util::item(mtm, title, Some(action), "");
            ide_ui_common::util::set_target(&entry, panel);
            menu.addItem(&entry);
        }
    }
    let row = if style().stacked_commit_row {
        stacked(mtm, &amend, &commit, &more)
    } else {
        let row = NSStackView::new(mtm);
        row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        ui_size::follow_spacing(&row, ide_ui_common::style::space::XXS);
        row.addView_inGravity(&amend, NSStackViewGravity::Leading);
        row.addView_inGravity(&commit, NSStackViewGravity::Trailing);
        row.addView_inGravity(&more, NSStackViewGravity::Trailing);
        row
    };
    (row, amend, commit)
}

/// The amend checkbox above the commit button and its menu, as a narrow sidebar has no room for the checkbox's whole
/// title beside them.
fn stacked(mtm: MainThreadMarker, amend: &NSButton, commit: &NSButton, more: &NSPopUpButton) -> Retained<NSStackView> {
    commit.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    let buttons = NSStackView::new(mtm);
    buttons.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    ui_size::follow_spacing(&buttons, ide_ui_common::style::space::XS);
    buttons.addArrangedSubview(commit);
    buttons.addArrangedSubview(more);
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    row.setAlignment(NSLayoutAttribute::Leading);
    ui_size::follow_spacing(&row, ide_ui_common::style::space::M);
    row.addArrangedSubview(amend);
    row.addArrangedSubview(&buttons);
    buttons
        .widthAnchor()
        .constraintEqualToAnchor(&row.widthAnchor())
        .setActive(true);
    row
}

fn outline(mtm: MainThreadMarker, panel: &GitPanel) -> (Retained<NSScrollView>, Retained<GitOutlineView>) {
    let view = GitOutlineView::new(mtm, ide_ui_common::panel::LIST_FRAME);
    let scroll = ide_ui_common::panel::source_list_outline(mtm, &view, "git", t("Git-Änderungen"));
    ui_size::follow_row_heights(&view);
    // Without a gap between rows the graph's lines run on from one commit to the next.
    view.setIntercellSpacing(NSSize::new(3.0, 0.0));
    view.setAllowsMultipleSelection(true);
    set_outline_source(&view, panel);
    set_action(&view, panel, sel!(ideGitRowClicked:));
    set_double_action(&view, panel, sel!(ideGitRowDoubleClicked:));
    context_menu(mtm, &view, panel);
    (scroll, view)
}
