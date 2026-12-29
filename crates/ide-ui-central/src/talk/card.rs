//! A card the user decides on: what it is about as labelled rows, the whole text to change, and the two buttons. It is
//! sent only by a click on its own button, and only what it shows then.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use ide_central::model::card::{Draft, Face, Head, answer, project_title};
use ide_central::model::talk::marked;
use ide_central::wire::{Call, Card, CardAsk, CardState};
use ide_core::explain::Explained;
use ide_ui_agent_composer::ComposeField;
use ide_ui_agent_composer::ComposerSetup;
use ide_ui_agent_composer::field::{Hooks, Shape};
use ide_ui_agent_kit::{State, style, ui};
use ide_ui_common::panel::announce;
use ide_ui_common::util::{guarded, ns, pin_edges, set_action, set_title_element};
use ide_ui_common::{build, paint};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBox, NSButton, NSControlSize, NSFont, NSGridCellPlacement, NSGridRowAlignment, NSGridView, NSPopUpButton,
    NSStackView, NSTextField, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol};
use splat_i18n::{t, tf};

use super::parts;
use crate::host::{ask_talk, host};

/// How tall the text is at the least, and at the most before it scrolls.
const GROWS: Shape = Shape::Grows { min: 20.0, max: 260.0 };

pub(crate) struct Ivars {
    id: u64,
    card: RefCell<Card>,
    draft: RefCell<Draft>,
    /// A decision or a change is on its way.
    is_busy: Cell<bool>,
    problem: RefCell<Option<String>>,
    /// What the rows were drawn for.
    drawn: RefCell<Option<Head>>,
    /// The menu of the projects among them.
    menu: RefCell<Option<Retained<NSPopUpButton>>>,
    ui: OnceCell<Ui>,
}

struct Ui {
    /// The labelled rows.
    head: Retained<NSStackView>,
    field: Rc<ComposeField>,
    _hooks: Rc<Listens>,
    /// The text while the user can change it, and in its place what they only read.
    writes: Retained<NSBox>,
    reads: Retained<NSTextField>,
    /// What the user should know before they decide, and what became of it.
    notes: Retained<NSStackView>,
    buttons: Retained<NSStackView>,
    drop: Retained<NSButton>,
    agree: Retained<NSButton>,
}

/// Hears of changes in the text.
struct Listens(Weak<CardView>);

impl Hooks for Listens {
    fn text_changed(&self) {
        if let Some(card) = self.0.load() {
            card.text_changed();
        }
    }

    fn attachments_changed(&self) {}

    /// ⌘Return does not decide either: that takes the button.
    fn submit(&self) {}

    fn takes_attachments(&self) -> bool {
        false
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `CardView` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEHubCard"]
    #[ivars = Ivars]
    pub(crate) struct CardView;

    unsafe impl NSObjectProtocol for CardView {}

    impl CardView {
        #[unsafe(method(ideCardAgree:))]
        fn agree_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.agree());
        }

        #[unsafe(method(ideCardDrop:))]
        fn drop_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.discard());
        }

        #[unsafe(method(ideCardProject:))]
        fn project_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let place = sender.and_then(|sender| sender.downcast_ref::<NSPopUpButton>()).map(|menu| menu.selectedTag());
                self.choose(place.and_then(|place| usize::try_from(place).ok()));
            });
        }

        #[unsafe(method(ideCardTheirs:))]
        fn theirs_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.take_theirs());
        }
    }
);

impl CardView {
    pub(super) fn new(mtm: MainThreadMarker, id: u64, card: &Card, kit: &Rc<State>) -> Retained<CardView> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            id,
            card: RefCell::new(card.clone()),
            draft: RefCell::new(Draft::of(card)),
            is_busy: Cell::default(),
            problem: RefCell::default(),
            drawn: RefCell::default(),
            menu: RefCell::default(),
            ui: OnceCell::new(),
        });
        // SAFETY: NSView's plain initializer, called once on the newly allocated view.
        let this: Retained<CardView> = unsafe { msg_send![super(this), init] };
        let _ = this.ivars().ui.set(this.build(mtm, kit));
        this.show();
        this
    }

    fn build(&self, mtm: MainThreadMarker, kit: &Rc<State>) -> Ui {
        let setup = ComposerSetup {
            cwd: ide_core::paths::home(),
            kit: Rc::clone(kit),
            workspace: None,
            return_sends: false,
            placeholder: t("Anweisung an den Agenten").into(),
            outside_as_files: true,
            markdown: false,
        };
        let field = ComposeField::build(mtm, setup, GROWS, ui::Pictures::default(), None);
        let hooks = Rc::new(Listens(Weak::from(self)));
        let listens: Rc<dyn Hooks> = hooks.clone();
        field.set_hooks(Rc::downgrade(&listens));
        field.set_label(t("Voller Text"));
        field.set_text(&self.ivars().draft.borrow().text);
        let writes = ui::framed(
            mtm,
            &field.editor,
            &paint::border(),
            Some(&paint::editor()),
            6.0,
            ui::insets(6.0, 8.0, 6.0, 8.0),
        );
        let reads = parts::wrapping(mtm, "", &style::chat_body(), &paint::text());
        let head = ui::column(mtm, 6.0, &[]);
        let notes = ui::column(mtm, 6.0, &[]);
        let drop = parts::push(mtm, t("Verwerfen"), "", (self, sel!(ideCardDrop:)), 0);
        let agree = parts::push(mtm, "", "", (self, sel!(ideCardAgree:)), 0);
        crate::buttons::prominent(&agree);
        let buttons = ui::row(mtm, 8.0, &[&ui::spacer(mtm), &drop, &agree]);
        let column = ui::column(mtm, 10.0, &[&head, &writes, &reads, &notes, &buttons]);
        let card = parts::card(mtm, &column);
        self.addSubview(&card);
        self.setTranslatesAutoresizingMaskIntoConstraints(false);
        pin_edges(&card, self);
        Ui {
            head,
            field,
            _hooks: hooks,
            writes,
            reads,
            notes,
            buttons,
            drop,
            agree,
        }
    }

    /// Shows `card`, what the server says of it now; what the user is writing stays.
    pub(super) fn follow(&self, card: &Card) {
        self.ivars().draft.borrow_mut().follow(card);
        self.ivars().card.replace(card.clone());
        self.show();
    }

    /// Takes the text size the user chose.
    pub(super) fn text_size_changed(&self) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.field.text_size_changed();
            ui.reads.setFont(Some(&style::chat_body()));
            for button in [&ui.drop, &ui.agree] {
                ui::size_control(button, NSControlSize::Regular);
            }
            self.ivars().drawn.replace(None);
            self.show();
        }
    }

    fn show(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let mtm = self.mtm();
        let card = self.ivars().card.borrow();
        let draft = self.ivars().draft.borrow();
        let face = Face::of(&card);
        let is_open = card.state == CardState::Open;
        if ui.field.text() != draft.text {
            ui.field.set_text(&draft.text);
        }
        let may_write = is_open && matches!(card.ask, CardAsk::Work { .. });
        ui.field.text_view.setEditable(may_write && !self.ivars().is_busy.get());
        ui.writes.setHidden(!may_write);
        ui.reads.setHidden(may_write || draft.text.is_empty());
        ui.reads.setStringValue(&ns(&draft.text));
        let stamp = Some(Head::of(&card, &draft));
        if *self.ivars().drawn.borrow() != stamp {
            self.draw_head(mtm, ui, &card, &draft, &face);
            self.ivars().drawn.replace(stamp);
        }
        self.draw_notes(mtm, ui, &card, &draft, &face);
        ui.buttons.setHidden(!is_open);
        ui.agree.setTitle(&ns(face.agree));
        ui.agree.setHidden(face.agree.is_empty());
        let about = tf("{}: {}", &[face.agree, &face.title]);
        ide_ui_common::util::set_label(&ui.agree, Some(&about));
        ide_ui_common::util::set_label(&ui.drop, Some(&tf("{}: {}", &[t("Verwerfen"), &face.title])));
        let state = face.outcome.map(|outcome| outcome.text).unwrap_or_default();
        ui::group(self, &[face.title, state].join(", "));
        drop((card, draft));
        self.show_buttons();
    }

    fn show_buttons(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let is_free = !self.ivars().is_busy.get() && !host().is_away();
        let may_go = self.ivars().draft.borrow().may_go(&self.ivars().card.borrow());
        ui.drop.setEnabled(is_free);
        ui.agree.setEnabled(is_free && may_go);
        if let Some(menu) = &*self.ivars().menu.borrow() {
            menu.setEnabled(is_free);
        }
    }

    /// The labelled rows, the project first: a menu while there are several to choose from.
    fn draw_head(&self, mtm: MainThreadMarker, ui: &Ui, card: &Card, draft: &Draft, face: &Face) {
        build::clear(&ui.head);
        self.ivars().menu.replace(None);
        // A card of work says by its rows and its button what it is about.
        if !matches!(card.ask, CardAsk::Work { .. }) {
            let bold = NSFont::boldSystemFontOfSize(style::chat(style::BODY));
            ui::add_full_width(&ui.head, &parts::wrapping(mtm, &face.title, &bold, &paint::text()));
        }
        let grid = NSGridView::new(mtm);
        grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
        grid.setColumnSpacing(style::chat(10.0));
        grid.setRowSpacing(style::chat(5.0));
        if matches!(card.ask, CardAsk::Work { .. }) {
            let is_choice = card.state == CardState::Open && !draft.fits.is_empty();
            if is_choice {
                let menu = self.projects(mtm, card, draft);
                let label = add_row(mtm, &grid, t("Projekt"), &menu);
                set_title_element(&menu, &label);
                self.ivars().menu.replace(Some(menu));
            } else if let Some(name) = project_of(card) {
                add_row(mtm, &grid, t("Projekt"), &value(mtm, name));
            }
        }
        for (name, said) in &face.rows {
            add_row(mtm, &grid, name, &value(mtm, said));
        }
        if grid.numberOfColumns() > 0 {
            let names = grid.columnAtIndex(0);
            names.setXPlacement(NSGridCellPlacement::Trailing);
            // The grid would give the labels a share of the free width.
            let labels = (0..grid.numberOfRows()).filter_map(|row| names.cellAtIndex(row).contentView());
            let widest = labels.map(|label| label.fittingSize().width).fold(0.0, f64::max);
            names.setWidth(widest.ceil());
            ui::add_full_width(&ui.head, &grid);
        }
        if project_of(card).is_none() && matches!(card.ask, CardAsk::Work { .. }) {
            let asks = t("Mehrere Projekte passen. Wähle, welches gemeint ist.");
            let words = parts::wrapping(mtm, asks, &style::chat_small(), &paint::text_muted());
            ui::add_full_width(&ui.head, &words);
        }
    }

    fn projects(&self, mtm: MainThreadMarker, card: &Card, draft: &Draft) -> Retained<NSPopUpButton> {
        let menu = NSPopUpButton::new(mtm);
        ui::size_control(&menu, NSControlSize::Regular);
        let chosen = match &card.ask {
            CardAsk::Work {
                project: Some(project), ..
            } => draft.fits.iter().position(|one| one.workspace == project.workspace),
            _ => None,
        };
        if chosen.is_none() {
            menu.addItemWithTitle(&ns(t("Projekt wählen")));
            if let Some(item) = menu.lastItem() {
                item.setTag(-1);
            }
        }
        for (place, project) in draft.fits.iter().enumerate() {
            menu.addItemWithTitle(&ns(&project_title(project, &draft.fits)));
            if let Some(item) = menu.lastItem() {
                item.setTag(place.cast_signed());
                item.setToolTip(Some(&ns(&project.path)));
            }
        }
        menu.selectItemWithTag(chosen.map_or(-1, usize::cast_signed));
        set_action(&menu, self, sel!(ideCardProject:));
        menu
    }

    fn draw_notes(&self, mtm: MainThreadMarker, ui: &Ui, card: &Card, draft: &Draft, face: &Face) {
        build::clear(&ui.notes);
        let line = |symbol: &str, words: &str, fails: bool| {
            let tint = if fails { paint::red() } else { paint::icon_muted() };
            let words = parts::wrapping(mtm, words, &style::chat_small(), &paint::text_muted());
            ui::add_full_width(&ui.notes, &parts::with_symbol(mtm, (symbol, &tint), &words));
        };
        if let Some(outcome) = &face.outcome {
            line(outcome.symbol, &outcome.text, outcome.fails);
        }
        if !card.note.is_empty() {
            line("info.circle", &card.note, false);
        }
        if card.state == CardState::Open {
            if let Some(marks) = marked(card.marks) {
                line("eye", marks, false);
            }
            if draft.is_outrun(card) {
                line(
                    "arrow.triangle.branch",
                    t(
                        "Der Text dieser Karte wurde inzwischen an anderer Stelle geändert. Hier steht noch deine Fassung.",
                    ),
                    false,
                );
                let link = ui::link(mtm, t("Andere Fassung zeigen"), self, sel!(ideCardTheirs:), 0);
                ui::add_full_width(&ui.notes, &ui::row(mtm, 0.0, &[&link, &ui::spacer(mtm)]));
            }
        }
        if let Some(why) = &*self.ivars().problem.borrow() {
            line("exclamationmark.triangle", why, true);
        }
        ui.notes.setHidden(ui.notes.arrangedSubviews().is_empty());
    }

    fn text_changed(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        self.ivars().draft.borrow_mut().text = ui.field.text();
        self.show_buttons();
    }

    fn take_theirs(&self) {
        let card = self.ivars().card.borrow().clone();
        self.ivars().draft.borrow_mut().give_up(&card);
        self.show();
    }

    /// Has the card do what it shows at this moment.
    pub(crate) fn agree(&self) {
        self.text_changed();
        let seen = self.ivars().card.borrow().clone();
        let draft = self.ivars().draft.borrow().clone();
        if self.ivars().is_busy.get() {
            return;
        }
        let Some(call) = draft.agree(self.ivars().id, &seen) else {
            return;
        };
        let changes = matches!(call, Call::ChangeCard { .. });
        self.send(call, move |me| {
            if !changes {
                return;
            }
            let id = me.ivars().id;
            let now = me.ivars().card.borrow().clone();
            match draft.agree_after(id, &seen, &now) {
                Some(call) => me.send(call, |_| {}),
                None => me.fail(t("Die Karte zeigt inzwischen etwas anderes. Lies sie noch einmal.").to_owned()),
            }
        });
    }

    pub(crate) fn discard(&self) {
        if !self.ivars().is_busy.get() {
            let call = answer(self.ivars().id, &self.ivars().card.borrow(), false);
            self.send(call, |_| {});
        }
    }

    /// Puts the project at `place` of its menu on the card, which then shows the mode an agent works in there.
    pub(crate) fn choose(&self, place: Option<usize>) {
        self.text_changed();
        let call = {
            let draft = self.ivars().draft.borrow();
            let project = place.and_then(|place| draft.fits.get(place));
            project.and_then(|project| draft.change(self.ivars().id, &self.ivars().card.borrow(), &project.workspace))
        };
        match call.filter(|_| !self.ivars().is_busy.get()) {
            Some(call) => self.send(call, |_| {}),
            None => self.draw_anew(),
        }
    }

    /// Shows the rows as the server's card has them, whatever the user turned the menu to.
    fn draw_anew(&self) {
        self.ivars().drawn.replace(None);
        self.show();
    }

    /// Asks `call` and, once the card shows what came of it, `then`.
    fn send(&self, call: Call, then: impl FnOnce(&CardView) + 'static) {
        self.ivars().is_busy.set(true);
        self.ivars().problem.replace(None);
        self.show();
        let me = Weak::from(self);
        ask_talk(call, move |done: Result<(), Explained>| {
            let Some(me) = me.load() else { return };
            me.ivars().is_busy.set(false);
            match done {
                Ok(()) => {
                    me.draw_anew();
                    then(&me);
                }
                Err(why) => me.fail(why.0),
            }
        });
    }

    /// Says why nothing went, and shows the card as it was.
    fn fail(&self, why: String) {
        announce(self.mtm(), &why);
        self.ivars().problem.replace(Some(why));
        self.draw_anew();
    }
}

fn project_of(card: &Card) -> Option<&str> {
    match &card.ask {
        CardAsk::Work { project, .. } => project.as_ref().map(|project| project.name.as_str()),
        _ => None,
    }
}

fn value(mtm: MainThreadMarker, words: &str) -> Retained<NSView> {
    let field = parts::wrapping(mtm, words, &style::chat_body(), &paint::text());
    Retained::into_super(Retained::into_super(field))
}

/// Adds `view` to `grid`, labelled `name`.
fn add_row(mtm: MainThreadMarker, grid: &NSGridView, name: &str, view: &NSView) -> Retained<NSTextField> {
    let label = ui::label(mtm, name, &style::chat_body(), &paint::text_muted());
    ui::hug(&label);
    let cells: [&NSView; 2] = [&label, view];
    grid.addRowWithViews(&NSArray::from_slice(&cells));
    label
}

#[cfg(feature = "selftest")]
impl CardView {
    /// Puts `text` into the card as the user's.
    pub(crate) fn write(&self, text: &str) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.field.set_text(text);
            self.text_changed();
        }
    }

    /// What VoiceOver reads for the card, and whether its agreeing button works.
    pub(crate) fn told(&self) -> (String, bool) {
        let label = objc2_app_kit::NSAccessibility::accessibilityLabel(&**self).map(|label| label.to_string());
        let can = (self.ivars().ui.get()).is_some_and(|ui| !ui.buttons.isHidden() && ui.agree.isEnabled());
        (label.unwrap_or_default(), can)
    }
}
