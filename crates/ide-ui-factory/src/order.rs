//! The tab of one order (E175): its condition, the next step with the commands beside it and every command in a
//! pull-down; the specification with inline comments while it waits for approval (G1, E178); the request that waits for the user as
//! a card it answers without the AI tab (F72); its goal and criteria;
//! the timeline from the log; the evidence with the deviations first; and the diff's sections, each of which the user can
//! turn down at acceptance (G2, C55).

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeSet;

use ide_factory::{HunkId, InputKind, OrderId};
use ide_ui_common::util::{guarded, ns};
use ide_ui_common::workspace_host::{AgentStatus, TabDecor, TabId, TabKind, Tabs};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSLayoutConstraintOrientation, NSMenuItem, NSPopUpButton, NSStackView,
    NSStackViewVisibilityPriorityDetachOnlyIfNecessary, NSStackViewVisibilityPriorityMustHold, NSTextField, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::actions::Target;
use crate::host::{SpecAction, host};
use crate::model::detail::{AcceptBlock, Command, Detail};
use crate::model::words::Tone;
use crate::ui;
use ide_ui_common::style::space;
use request::{RequestUi, request_card, show_request};

/// How wide the tab's text wraps before the tab knows its width.
const WIDTH: f64 = 640.0;

/// How tall the specification's view is while it waits for approval (G1): its text and comments scroll inside it.
const SPEC_HEIGHT: f64 = 460.0;

/// The key of the tab of the order `id`, which the window finds it by and the layout keeps (E64).
pub(crate) fn tab_key(id: &OrderId) -> String {
    format!("order:{id}")
}

pub(crate) fn order_of_key(key: &str) -> Option<OrderId> {
    key.strip_prefix("order:").map(|id| OrderId(id.to_string()))
}

pub(crate) struct OrderIvars {
    target: Target,
    order: OrderId,
    tab: Cell<Option<TabId>>,
    detail: RefCell<Option<Detail>>,
    /// Whether the views show `detail`, which a step that leaves the order as it was does not build again.
    shown: Cell<bool>,
    /// The title and whether the red dot shows, as the tab last got them.
    marked: RefCell<Option<(String, bool)>>,
    /// Whether a reload came while the tab was out of view, which it catches up on in view.
    stale: Cell<bool>,
    /// The timeline's labels, whose ages move on without the rest of the tab.
    ages: RefCell<Vec<Retained<NSTextField>>>,
    /// Whether the tab reads the order again once the timeline's age reads differently.
    ageing: Cell<bool>,
    /// The sections the user turned down for acceptance (G2).
    rejected: RefCell<BTreeSet<HunkId>>,
    /// The files the user looked through in the review (E224).
    viewed: RefCell<BTreeSet<std::path::PathBuf>>,
    /// The order's diff for acceptance, made when it first shows.
    review: OnceCell<Retained<ide_ui_git::review::ReviewDiff>>,
    /// The specification the G1 view shows, which a new one replaces.
    spec: RefCell<Option<String>>,
    /// The width the labels wrap at, from the tab's width.
    wrap: Cell<f64>,
    /// Whether the test report shows its details (E225).
    details: Cell<bool>,
    /// The fields of a split's cards (E221, E222).
    plan: RefCell<split::PlanFields>,
    ui: OnceCell<OrderUi>,
}

struct OrderUi {
    title: Retained<NSTextField>,
    condition: Retained<NSStackView>,
    /// What happens now in everyday words, while a role works (E223).
    headline: Retained<NSTextField>,
    /// The next step and the commands beside it, from `buttons`, then `more`.
    bar: Retained<NSStackView>,
    /// A button per command, in the order of `Command::ALL`.
    buttons: Vec<Retained<NSButton>>,
    more: Retained<NSPopUpButton>,
    /// The pull-down's item per command, in the order of `Command::ALL`.
    items: Vec<Retained<NSMenuItem>>,
    accept_note: Retained<NSTextField>,
    /// Holds the specification's view while it waits for approval (G1).
    spec: Retained<NSView>,
    request: RequestUi,
    body: Retained<NSStackView>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `OrderTab` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEFactoryOrderTab"]
    #[ivars = OrderIvars]
    pub(crate) struct OrderTab;

    unsafe impl NSObjectProtocol for OrderTab {}

    impl OrderTab {
        #[unsafe(method(ideFactoryOrderCommand:))]
        fn command_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(command) = sender.and_then(command_of) {
                    self.run(command);
                }
            });
        }

        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            guarded((), || self.width_changed(size.width));
        }

        #[unsafe(method(ideFactoryOrderAged))]
        fn aged(&self) {
            guarded((), || {
                self.ivars().ageing.set(false);
                if ui::on_screen(self) {
                    self.reload();
                }
            });
        }

        #[unsafe(method(ideFactoryAnswer:))]
        fn answer_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.answer());
        }

        #[unsafe(method(ideFactoryAllow:))]
        fn allow_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.decide(true));
        }

        #[unsafe(method(ideFactoryRefuse:))]
        fn refuse_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.decide(false));
        }

        #[unsafe(method(ideFactoryDetails:))]
        fn details_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.ivars().details.set(!self.ivars().details.get());
                self.show(self.detail().as_ref());
            });
        }

        #[unsafe(method(ideFactoryTakeIssue:))]
        fn take_issue_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.take_issue());
        }

        #[unsafe(method(ideFactoryAnswerQuestions:))]
        fn answer_questions_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.answer_questions());
        }

        #[unsafe(method(ideFactoryApproveSplit:))]
        fn approve_split_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.approve_split();
            });
        }

        #[unsafe(method(ideFactoryOpenPart:))]
        fn open_part_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let tag = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .map(|b| b.tag());
                self.open_part(tag);
            });
        }

        #[unsafe(method(ideFactoryNextAcceptance:))]
        fn next_acceptance_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_part(None));
        }

    }
);

/// Opens the tab of the order `id` in `target`'s window, or brings it to the front; whether it shows.
pub(crate) fn open(target: &Target, id: &OrderId) -> bool {
    host().factory(target.root()).check_issue(id);
    let window = target.window();
    let key = tab_key(id);
    if window.select_tab(&key) {
        if let Some(state) = target.state() {
            crate::came_to_front(window, &state);
        }
        return true;
    }
    let Some(state) = target.state() else { return false };
    let tab = OrderTab::new(window.mtm(), target.clone(), id.clone());
    let title = host()
        .factory(target.root())
        .order(id)
        .map_or_else(|| id.to_string(), |d| d.title().to_string());
    let Some(tab_id) = window.add_tab(TabKind::Order, Some(key), &title, Retained::into_super(tab.clone())) else {
        return false;
    };
    tab.ivars().tab.set(Some(tab_id));
    let number = state.orders.next_id();
    state.orders.insert(number, objc2::rc::Weak::from_retained(&tab));
    tab.reload();
    true
}

impl OrderTab {
    fn new(mtm: MainThreadMarker, target: Target, order: OrderId) -> Retained<OrderTab> {
        let ivars = OrderIvars {
            target,
            order,
            tab: Cell::new(None),
            detail: RefCell::new(None),
            shown: Cell::new(false),
            marked: RefCell::new(None),
            stale: Cell::new(false),
            ages: RefCell::new(Vec::new()),
            ageing: Cell::new(false),
            rejected: RefCell::new(BTreeSet::new()),
            viewed: RefCell::new(BTreeSet::new()),
            review: OnceCell::new(),
            spec: RefCell::new(None),
            wrap: Cell::new(WIDTH),
            details: Cell::new(false),
            plan: RefCell::default(),
            ui: OnceCell::new(),
        };
        // SAFETY: NSView's initializer, called once on the newly allocated object.
        let tab: Retained<OrderTab> = unsafe { msg_send![super(OrderTab::alloc(mtm).set_ivars(ivars)), init] };
        let _ = tab.ivars().ui.set(tab.build(mtm));
        let weak = objc2::rc::Weak::from_retained(&tab);
        let came = move || {
            if let Some(tab) = weak.load() {
                tab.catch_up();
            }
        };
        ide_ui_common::panel::watch_view(&tab, came, None);
        tab
    }

    fn build(&self, mtm: MainThreadMarker) -> OrderUi {
        let me: &AnyObject = self.as_ref();
        let title = ui::title(mtm, "");
        title.setContentCompressionResistancePriority_forOrientation(
            ui::GIVES_WAY,
            NSLayoutConstraintOrientation::Horizontal,
        );
        let condition = ui::row(mtm, space::S);
        let headline = ui::note(mtm, "", WIDTH);
        headline.setHidden(true);
        let buttons: Vec<Retained<NSButton>> = Command::ALL
            .iter()
            .map(|command| {
                let button = ui::button(mtm, command.title(), me, sel!(ideFactoryOrderCommand:), command.tag());
                if let Some(tip) = tooltip(*command) {
                    button.setToolTip(Some(&ns(tip)));
                }
                button
            })
            .collect();
        let (more, items) = more_menu(mtm, me);
        let bar = ui::row(mtm, space::M);
        let accept_note = ui::note(mtm, "", WIDTH);
        let spec = NSView::new(mtm);
        spec.setHidden(true);
        let request = request_card(mtm, me);
        let body = ui::column(mtm, space::M);
        let column = ui::column(mtm, space::M);
        column.setEdgeInsets(objc2_foundation::NSEdgeInsets {
            top: space::M,
            left: space::GROUP,
            bottom: space::GROUP,
            right: space::GROUP,
        });
        for view in [
            &*title as &NSView,
            &condition,
            &headline,
            &bar,
            &accept_note,
            &spec,
            &request.card,
            &body,
        ] {
            column.addArrangedSubview(view);
        }
        column.setCustomSpacing_afterView(space::XS, &title);
        column.setCustomSpacing_afterView(space::XS, &condition);
        column.setCustomSpacing_afterView(space::XL, &headline);
        let inner = -2.0 * space::GROUP;
        ide_ui_common::util::activate([
            spec.heightAnchor().constraintEqualToConstant(SPEC_HEIGHT),
            spec.widthAnchor()
                .constraintEqualToAnchor_constant(&column.widthAnchor(), inner),
            request
                .card
                .widthAnchor()
                .constraintEqualToAnchor_constant(&column.widthAnchor(), inner),
            body.widthAnchor()
                .constraintEqualToAnchor_constant(&column.widthAnchor(), inner),
        ]);
        let scroll = ui::scrolling(mtm, &column);
        self.addSubview(&scroll);
        ide_ui_common::util::auto_layout(&[&scroll]);
        ide_ui_common::util::pin_edges(&scroll, self);
        OrderUi {
            title,
            condition,
            headline,
            bar,
            buttons,
            more,
            items,
            accept_note,
            spec,
            request,
            body,
        }
    }

    #[expect(
        clippy::expect_used,
        reason = "the view builds its parts when it is made, before anything calls this"
    )]
    fn ui(&self) -> &OrderUi {
        self.ivars().ui.get().expect("the tab builds its views in `new`")
    }

    pub(crate) fn order(&self) -> &OrderId {
        &self.ivars().order
    }

    pub(crate) fn window(&self) -> ide_ui_common::workspace_host::Workspace {
        self.ivars().target.window()
    }

    pub(crate) fn tab(&self) -> Option<TabId> {
        self.ivars().tab.get()
    }

    /// The folder of its window.
    pub(crate) fn root(&self) -> &std::path::Path {
        self.ivars().target.root()
    }

    /// The order's model as the tab shows it.
    pub(crate) fn detail(&self) -> Option<Detail> {
        self.ivars().detail.borrow().clone()
    }

    /// Reads the order again and shows it; out of view only its tab's title and red dot follow, from the folder's
    /// board, which every hidden tab shares, until it comes back.
    pub(crate) fn reload(&self) {
        let away = !ui::on_screen(self);
        self.ivars().stale.set(away);
        if !away {
            self.read_order();
            self.show_detail();
        } else if let Some(board) = host().factory(self.root()).board()
            && let Some(row) = board.rows().into_iter().find(|row| row.id() == self.order())
        {
            self.mark_tab(row.title(), Tone::of(row.station(), row.condition()));
        }
    }

    /// Reads the order again; while the folder's orders cannot be read, as before a server answered, the last stays.
    fn read_order(&self) {
        let detail = host().factory(self.root()).order(self.order());
        if detail.is_none() && self.ivars().detail.borrow().is_some() && !host().factory(self.root()).loaded() {
            return;
        }
        if let Some(detail) = &detail {
            let live: BTreeSet<HunkId> = detail.sections().iter().map(|s| s.id().clone()).collect();
            self.ivars().rejected.borrow_mut().retain(|id| live.contains(id));
            self.mark_tab(detail.title(), detail.tone());
        }
        if *self.ivars().detail.borrow() != detail {
            self.ivars().shown.set(false);
        }
        *self.ivars().detail.borrow_mut() = detail;
    }

    /// Reads the order again if it is in view now and a reload came while it was out of view, or its ages stopped.
    pub(crate) fn catch_up(&self) {
        if (self.ivars().stale.get() || !self.ivars().ageing.get()) && ui::on_screen(self) {
            self.reload();
        }
    }

    /// Shows the detail read last: built anew if it changed, else only the timeline's ages move on.
    fn show_detail(&self) {
        self.show_read();
        self.keep_ageing();
    }

    /// Reads the order again when the timeline's age next reads differently, while the tab is in view; the factory's
    /// own steps, which read it too, stop once no order runs.
    fn keep_ageing(&self) {
        if self.ivars().ageing.get() || !ui::on_screen(self) {
            return;
        }
        let next = self.detail().and_then(|detail| {
            detail
                .timeline()
                .iter()
                .filter(|stage| stage.passage() == crate::model::detail::Passage::Current)
                .filter_map(|stage| stage.age_moves_in())
                .min()
        });
        let Some(next) = next else { return };
        self.ivars().ageing.set(true);
        let object: &objc2::runtime::NSObject = self;
        // SAFETY: `ideFactoryOrderAged` takes no argument; the run loop retains the tab until the call.
        unsafe {
            objc2_foundation::NSObjectNSDelayedPerforming::performSelector_withObject_afterDelay(
                object,
                sel!(ideFactoryOrderAged),
                None,
                next.as_secs_f64(),
            );
        }
    }

    fn show_read(&self) {
        let detail = self.detail();
        if !self.ivars().shown.replace(true) {
            self.show(detail.as_ref());
            return;
        }
        let Some(detail) = detail else { return };
        self.show_notes(&detail);
        self.show_headline(&detail);
        let texts = crate::order_view::timeline_texts(&detail);
        let ages = self.ivars().ages.borrow();
        if ages.len() != texts.len() {
            drop(ages);
            self.show(Some(&detail));
            return;
        }
        for (label, text) in ages.iter().zip(&texts) {
            if label.stringValue().to_string() != *text {
                label.setStringValue(&ns(text));
            }
        }
    }

    fn show_headline(&self, detail: &Detail) {
        let (label, words) = (&self.ui().headline, detail.headline());
        label.setStringValue(&ns(words.as_deref().unwrap_or("")));
        label.setHidden(words.is_none());
    }

    /// What keeps acceptance back, and that a command of the user's has no outcome yet, under the headline.
    fn show_notes(&self, detail: &Detail) {
        let ui = self.ui();
        let accept = match detail.accept_block() {
            Some(AcceptBlock::OpenDiffFirst) => Some(t(
                "Bei hoher Risikoklasse geht „Abnehmen“ erst, wenn jede Datei durchgesehen oder der Diff geöffnet wurde.",
            )),
            Some(AcceptBlock::NoValidEvidence) => Some(t("Abnehmen geht erst mit einem gültigen Prüfbericht.")),
            None => None,
        };
        let busy = (self.ivars().target.state())
            .is_some_and(|state| crate::actions::is_under_way(&state, self.root()))
            .then(crate::actions::under_way_words);
        let notes: Vec<String> = busy
            .into_iter()
            .chain(detail.reacceptance())
            .chain(accept)
            .map(str::to_string)
            .chain(detail.publish_block())
            .collect();
        ui.accept_note.setStringValue(&ns(&notes.join("\n")));
        ui.accept_note.setHidden(notes.is_empty());
    }

    /// Gives the order's tab its `title` and, while the order waits for the user, the red dot.
    fn mark_tab(&self, title: &str, tone: Tone) {
        let waits = tone == Tone::Waiting;
        let Some(tab) = self.tab() else { return };
        let mark = Some((title.to_string(), waits));
        if self.ivars().marked.replace(mark.clone()) == mark {
            return;
        }
        let window = self.ivars().target.window();
        window.set_tab_title(tab, title);
        window.set_tab_status(tab, if waits { AgentStatus::Waiting } else { AgentStatus::Idle });
    }

    fn show(&self, detail: Option<&Detail>) {
        let mtm = self.mtm();
        let ui = self.ui();
        ui::clear(&ui.condition);
        ui::clear(&ui.body);
        self.ivars().ages.borrow_mut().clear();
        let Some(detail) = detail else {
            ui.title.setStringValue(&ns(&self.order().to_string()));
            ui.body
                .addArrangedSubview(&ui::note(mtm, t("Diesen Auftrag gibt es nicht mehr."), WIDTH));
            self.show_commands(None);
            ui.request.card.setHidden(true);
            ui.accept_note.setHidden(true);
            ui.headline.setHidden(true);
            self.show_spec(None);
            return;
        };
        ui.title.setStringValue(&ns(detail.title()));
        ui.condition.addArrangedSubview(&ui::tone_image(mtm, detail.tone()));
        ui.condition.addArrangedSubview(&ui::text(
            mtm,
            &tf(
                "{} – {}",
                &[crate::model::words::station(detail.station()), detail.condition()],
            ),
            WIDTH,
        ));
        ui.condition.addArrangedSubview(&ui::note(mtm, detail.risk(), WIDTH));
        self.show_headline(detail);
        self.show_commands(Some(detail));
        self.show_notes(detail);
        show_request(&ui.request, detail);
        self.show_spec(Some(detail));
        let ages = crate::order_view::fill(self, &ui.body, detail);
        *self.ivars().ages.borrow_mut() = ages;
        self.rewrap();
    }

    /// Puts the next step and the commands beside it into the bar and greys out the pull-down's commands that do not
    /// fit (E101).
    fn show_commands(&self, detail: Option<&Detail>) {
        let ui = self.ui();
        ui::clear(&ui.bar);
        let primary = detail.and_then(Detail::primary);
        let shown: Vec<Command> = primary
            .into_iter()
            .chain(detail.map(Detail::companions).unwrap_or_default())
            .collect();
        for (index, command) in shown.iter().enumerate() {
            let Some(button) = ui.buttons.get(usize::try_from(command.tag()).unwrap_or(usize::MAX)) else {
                continue;
            };
            button.setEnabled(true);
            ui::prominent(button, Some(*command) == primary);
            ui.bar.addArrangedSubview(button);
            let keep = if index == 0 {
                NSStackViewVisibilityPriorityMustHold
            } else {
                NSStackViewVisibilityPriorityDetachOnlyIfNecessary - f32::from(u8::try_from(index).unwrap_or(0))
            };
            ui.bar.setVisibilityPriority_forView(keep, button);
        }
        ui.bar.addArrangedSubview(&ui.more);
        for item in &ui.items {
            let enabled = Command::of_tag(item.tag()).is_some_and(|c| detail.is_some_and(|d| d.can(c)));
            item.setEnabled(enabled);
        }
        ui.more.setEnabled(detail.is_some());
    }

    /// Wraps the tab's labels at the width its column has now.
    fn width_changed(&self, width: f64) {
        if width < 1.0 {
            return;
        }
        let wrap = width - 2.0 * space::GROUP;
        if (wrap - self.ivars().wrap.replace(wrap)).abs() < 0.5 {
            return;
        }
        if self.ivars().ui.get().is_some() {
            self.rewrap();
        }
    }

    fn rewrap(&self) {
        let ui = self.ui();
        let width = self.ivars().wrap.get();
        for view in [&*ui.condition as &NSView, &ui.accept_note, &ui.request.card, &ui.body] {
            ui::wrap(view, width);
        }
    }

    /// Shows the specification while it waits for approval (G1), built again only when a new one replaces it.
    fn show_spec(&self, detail: Option<&Detail>) {
        let wanted = detail.and_then(Detail::spec).map(str::to_string);
        if *self.ivars().spec.borrow() == wanted {
            return;
        }
        let holder = &self.ui().spec;
        for view in holder.subviews().iter() {
            view.removeFromSuperview();
        }
        holder.setHidden(true);
        *self.ivars().spec.borrow_mut() = None;
        let (Some(detail), Some(_)) = (detail, &wanted) else {
            return;
        };
        let target = self.ivars().target.clone();
        let id = detail.id().clone();
        let then = std::rc::Rc::new(move |action: SpecAction| match action {
            SpecAction::Approve => crate::actions::run_on(&target, &id, Command::Approve),
            SpecAction::Comment(text) => crate::actions::send(&target, InputKind::CommentSpec(id.clone(), text)),
            SpecAction::Discard => crate::actions::run_on(&target, &id, Command::Abort),
        });
        let window = self.ivars().target.window().id();
        let Some(view) = host().spec_view(window, self.root(), detail.id(), then) else {
            return;
        };
        holder.addSubview(&view);
        ide_ui_common::util::auto_layout(&[&view]);
        ide_ui_common::util::pin_edges(&view, holder);
        holder.setHidden(false);
        *self.ivars().spec.borrow_mut() = wanted;
    }

    fn run(&self, command: Command) {
        if command == Command::Approve && self.approve_split() {
            return;
        }
        let Some(detail) = self.detail() else { return };
        let rejected = self.ivars().rejected.borrow().clone();
        crate::actions::run(&self.ivars().target, &detail, command, &rejected);
    }

    fn answer(&self) {
        let Some(detail) = self.detail() else { return };
        let Some(request) = detail.request().cloned() else {
            return;
        };
        let text = self.ui().request.answer.stringValue().to_string().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.ui().request.answer.setStringValue(&ns(""));
        crate::actions::send(
            &self.ivars().target,
            InputKind::Answer {
                order: detail.id().clone(),
                request,
                text,
            },
        );
    }

    /// Takes the change of the order's issue over, on the user's word (E176).
    fn take_issue(&self) {
        let Some(input) = self.detail().and_then(|d| d.take_issue_change()) else {
            return;
        };
        crate::actions::send(&self.ivars().target, input);
    }

    fn decide(&self, allow: bool) {
        let Some(detail) = self.detail() else { return };
        let Some(request) = detail.request().cloned() else {
            return;
        };
        let target = &self.ivars().target;
        let then = crate::actions::told(target);
        crate::host::host()
            .factory(target.root())
            .decide(detail.id(), &request, allow, then);
    }

    /// Whether the test report shows its details.
    pub(crate) fn details_open(&self) -> bool {
        self.ivars().details.get()
    }

    pub(crate) fn me(&self) -> &AnyObject {
        self.as_ref()
    }
}

/// What a command's button says on hover where its title cannot say what leaves the Mac.
fn tooltip(command: Command) -> Option<&'static str> {
    match command {
        Command::MergeRequest => Some(t(
            "Öffnet die Seite für einen neuen Merge Request im Browser-Tab. Den Branch vorher selbst pushen; die App schreibt nichts zu GitHub, GitLab, Forgejo oder Gitea.",
        )),
        Command::AcceptAsChange | Command::Publish => Some(t(
            "Pusht den Branch mit deinen Zugangsdaten, legt einen Merge Request mit einer Zusammenfassung des Prüfberichts an und kommentiert das Issue des Auftrags. Vorher prüft gitleaks alles, was hinausgeht.",
        )),
        _ => None,
    }
}

/// "Weitere Befehle": a pull-down with every command in the order of [`Command::ALL`], the item per command beside.
fn more_menu(mtm: MainThreadMarker, me: &AnyObject) -> (Retained<NSPopUpButton>, Vec<Retained<NSMenuItem>>) {
    let more = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(44.0, 24.0)),
        true,
    );
    more.setAutoenablesItems(false);
    let heading = ide_ui_common::util::item(mtm, "", None, "");
    heading.setTag(-1);
    heading.setImage(ide_ui_common::util::symbol("ellipsis.circle", t("Weitere Befehle")).as_deref());
    #[expect(clippy::expect_used, reason = "AppKit gives every pop-up button a menu")]
    let menu = more.menu().expect("a pop-up button has a menu");
    menu.addItem(&heading);
    let mut items = Vec::new();
    for command in Command::ALL {
        if matches!(
            command,
            Command::OpenDiff | Command::Publish | Command::BackToBuilder | Command::Abort
        ) {
            menu.addItem(&ide_ui_common::util::separator(mtm));
        }
        let item = ide_ui_common::util::tagged(mtm, command.title(), sel!(ideFactoryOrderCommand:), "", command.tag());
        // SAFETY: The tab answers the action and holds the menu, so it outlives every item.
        unsafe { item.setTarget(Some(me)) };
        if let Some(tip) = tooltip(command) {
            item.setToolTip(Some(&ns(tip)));
        }
        menu.addItem(&item);
        items.push(item);
    }
    more.setToolTip(Some(&ns(t("Weitere Befehle"))));
    ide_ui_common::util::set_label(&more, Some(t("Weitere Befehle")));
    (more, items)
}

/// The command a button, a menu item or the pull-down that sent an action stands for.
fn command_of(sender: &AnyObject) -> Option<Command> {
    let tag = if let Some(popup) = sender.downcast_ref::<NSPopUpButton>() {
        popup.selectedItem()?.tag()
    } else if let Some(item) = sender.downcast_ref::<NSMenuItem>() {
        item.tag()
    } else {
        sender.downcast_ref::<NSButton>()?.tag()
    };
    Command::of_tag(tag)
}

/// The order tabs of the folder `root` in `state`.
pub(crate) fn for_root(state: &crate::host::State, root: &std::path::Path) -> Vec<Retained<OrderTab>> {
    state
        .orders
        .live()
        .into_iter()
        .filter(|tab| tab.root() == root)
        .collect()
}

mod request;
mod review;

pub(crate) use review::open_review;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod split;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_key_reads_back_as_its_order_even_with_a_colon_in_the_id() {
        for id in ["o-7", "o:7", ""] {
            let order = OrderId(id.into());
            assert_eq!(order_of_key(&tab_key(&order)), Some(order));
        }
    }

    #[test]
    fn other_tabs_keys_name_no_order() {
        assert_eq!(order_of_key(&crate::draft::tab_key("o1")), None);
        assert_eq!(order_of_key(crate::board::TAB_KEY), None);
        assert_eq!(order_of_key("Order:o1"), None);
    }

    #[test]
    fn the_commands_that_go_out_say_so_on_hover() {
        let merge = tooltip(Command::MergeRequest);
        let publish = tooltip(Command::Publish);
        assert!(merge.is_some() && publish.is_some());
        assert_eq!(tooltip(Command::AcceptAsChange), publish);
        assert_ne!(merge, publish);
    }

    #[test]
    fn commands_that_stay_on_the_mac_have_no_tooltip() {
        let outward = [Command::MergeRequest, Command::Publish, Command::AcceptAsChange];
        for command in Command::ALL.into_iter().filter(|c| !outward.contains(c)) {
            assert_eq!(tooltip(command), None, "{command:?}");
        }
    }
}
