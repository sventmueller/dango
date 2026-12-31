//! The sheet that sets up a source or a step of an automation: the connection, its action, what the user fixes of the
//! arguments and, for a step, where the text of the run goes.

mod control;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;

use ide_connectors::own;
use ide_connectors::recipe::Wording;
use ide_connectors::wire::{ActionView, Call, Listed};
use ide_core::explain::Explained;
use ide_ui_common::style::{self, space};
use ide_ui_common::util::{activate, auto_layout, flipped, guarded, item, ns, set_label};
use ide_ui_common::{build, paint, scale};
use ide_ui_settings::form::sheet::{self as frame, ENTRY, INSET, WIDTH};
use ide_ui_settings::form::{self as page};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSControlSize, NSFont, NSGridCellPlacement, NSGridRowAlignment, NSGridView, NSLayoutConstraint,
    NSPopUpButton, NSProgressIndicator, NSScrollView, NSStackView, NSTextField, NSView, NSWindow,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use super::AutomationTab;
use super::services::state_symbol;
use crate::arguments::{Argument, Shape, Typed, arguments, fixed, likely_text, texts};
use crate::host::{Place, ServicesAnswer, host, unexpected};
use crate::services::{Purpose, Reading, Use, action_title, beforehand_words, foreign_words, gaps_words, is_whole};
use control::{Control, control, start};

/// The room above and below the arguments, which their scroll view would else cut the edges and focus rings of.
const RING: f64 = 4.0;
/// The height from which on the arguments scroll.
const HIGHEST: f64 = 260.0;
/// What the automation around the use says about it.
#[derive(Clone, Copy)]
pub(super) struct Setting {
    pub(super) reading: Reading,
    /// Another source starts the run already.
    pub(super) watched: bool,
    /// The place of a template it fills.
    pub(super) place: Option<(usize, &'static ide_automations::templates::Place)>,
}

pub(super) struct Ivars {
    tab: Weak<AutomationTab>,
    place: Place,
    purpose: Purpose,
    setting: Setting,
    /// Which use of the automation it changes; none for a new one.
    at: Option<usize>,
    connections: Vec<Listed>,
    used: RefCell<Use>,
    /// The actions of the chosen connection that serve the purpose.
    actions: RefCell<Vec<ActionView>>,
    arguments: RefCell<Vec<(Argument, Control)>>,
    fields: OnceCell<Fields>,
    reads: Cell<bool>,
}

struct Fields {
    window: Retained<NSWindow>,
    content: Retained<NSStackView>,
    connection: Retained<NSPopUpButton>,
    action: Retained<NSPopUpButton>,
    about: Retained<NSTextField>,
    foreign: Retained<NSStackView>,
    scroll: Retained<NSScrollView>,
    arguments: Retained<NSView>,
    height: Retained<NSLayoutConstraint>,
    grid: RefCell<Option<Retained<NSGridView>>>,
    /// The rows of a step alone.
    step: Retained<NSStackView>,
    text: Retained<NSPopUpButton>,
    found: Retained<NSButton>,
    news: Retained<NSButton>,
    news_about: Retained<NSTextField>,
    news_column: Retained<NSStackView>,
    problem: Retained<NSTextField>,
    spinner: Retained<NSProgressIndicator>,
    done: Retained<NSButton>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `UseSheet` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAutomationUseSheet"]
    #[ivars = Ivars]
    pub(super) struct UseSheet;

    unsafe impl NSObjectProtocol for UseSheet {}

    impl UseSheet {
        #[unsafe(method(ideUseConnection:))]
        fn connection_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let chosen = page::chosen(sender).and_then(|place| self.ivars().connections.get(place));
                if let Some(listed) = chosen {
                    *self.ivars().used.borrow_mut() = Use {
                        connection: listed.id.clone(),
                        ..Use::default()
                    };
                    self.look();
                }
            });
        }

        #[unsafe(method(ideUseAction:))]
        fn action_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let chosen = page::chosen(sender);
                let name = chosen.and_then(|place| self.ivars().actions.borrow().get(place).map(|one| one.name.clone()));
                if let Some(name) = name {
                    self.turn_to(name);
                }
            });
        }

        #[unsafe(method(ideUseText:))]
        fn text_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                self.hide_text();
                self.say(None);
            });
        }

        #[unsafe(method(ideUseEntries:))]
        fn entries_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(fields) = self.ivars().fields.get() {
                    fields.size_arguments();
                    frame::fit(&fields.window, &fields.content);
                }
            });
        }

        #[unsafe(method(ideUseDone:))]
        fn done_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                // Ending the sheet lets go of it.
                let me = self.retain();
                me.done();
            });
        }

        #[unsafe(method(ideUseCancel:))]
        fn cancel_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let me = self.retain();
                me.end(None);
            });
        }
    }
);

impl UseSheet {
    pub(super) fn new(
        tab: &AutomationTab,
        place: Place,
        (purpose, at): (Purpose, Option<usize>),
        connections: Vec<Listed>,
        mut used: Use,
        setting: Setting,
    ) -> Retained<UseSheet> {
        if used.connection.is_empty()
            && let Some(first) = connections.first()
        {
            used.connection.clone_from(&first.id);
        }
        let this = Self::alloc(tab.mtm()).set_ivars(Ivars {
            tab: Weak::from(tab),
            place,
            purpose,
            setting,
            at,
            connections,
            used: RefCell::new(used),
            actions: RefCell::default(),
            arguments: RefCell::default(),
            fields: OnceCell::new(),
            reads: Cell::new(false),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let sheet: Retained<UseSheet> = unsafe { msg_send![super(this), init] };
        let _ = sheet.ivars().fields.set(Fields::new(&sheet));
        sheet.look();
        sheet
    }

    pub(super) fn begin(&self, parent: &NSWindow) {
        if let Some(fields) = self.ivars().fields.get() {
            parent.beginSheet_completionHandler(&fields.window, None);
        }
    }

    fn end(&self, used: Option<Use>) {
        if let Some(fields) = self.ivars().fields.get() {
            frame::end(&fields.window);
        }
        if let Some(tab) = self.ivars().tab.load() {
            let place = self.ivars().setting.place.map(|(place, _)| place);
            tab.use_ended((self.ivars().purpose, self.ivars().at), place, used);
        }
    }

    /// Reads the actions of the chosen connection.
    fn look(&self) {
        let ivars = self.ivars();
        ivars.actions.borrow_mut().clear();
        ivars.reads.set(true);
        self.draw();
        let id = ivars.used.borrow().connection.clone();
        let (me, asked) = (Weak::from(self), id.clone());
        let then = move |answer| {
            let Some(me) = me.load().filter(|me| me.ivars().used.borrow().connection == asked) else {
                return;
            };
            me.ivars().reads.set(false);
            match answer {
                Ok(ServicesAnswer::Look(looked)) => {
                    if let Some(tab) = me.ivars().tab.load() {
                        tab.learn(asked, looked.actions.clone());
                    }
                    me.looked(looked.actions);
                }
                Ok(_) => me.failed(&unexpected()),
                Err(why) => me.failed(&why),
            }
        };
        host().ask_services(&ivars.place, Call::Look { id }, Box::new(then));
    }

    fn failed(&self, why: &Explained) {
        self.draw();
        self.say(Some(&why.0));
    }

    fn looked(&self, actions: Vec<ActionView>) {
        let ivars = self.ivars();
        let used = ivars.used.borrow().action.clone();
        let serve = |action: &ActionView| ivars.purpose.takes(action);
        let actions: Vec<ActionView> = actions.into_iter().filter(serve).collect();
        let first = actions.first().map(|action| action.name.clone());
        let is_there = actions.iter().any(|action| action.name == used);
        *ivars.actions.borrow_mut() = actions;
        if is_there {
            return self.draw();
        }
        match first {
            Some(first) => self.turn_to(first),
            None => {
                self.draw();
                self.say(Some(match ivars.purpose {
                    Purpose::Source => t("Dieser Dienst hat keine freigegebene Aktion, die nur liest."),
                    Purpose::Step => t("Dieser Dienst hat keine freigegebene Aktion, die etwas sendet."),
                }));
            }
        }
    }

    /// Goes on with the action `name`, whose arguments are open again.
    fn turn_to(&self, name: String) {
        let connection = self.ivars().used.borrow().connection.clone();
        *self.ivars().used.borrow_mut() = Use {
            connection,
            action: name,
            ..Use::default()
        };
        self.draw();
    }

    fn action(&self) -> Option<ActionView> {
        let used = self.ivars().used.borrow();
        let actions = self.ivars().actions.borrow();
        actions.iter().find(|action| action.name == used.action).cloned()
    }

    /// Whether nobody but the user says what the action is called with.
    fn is_whole(&self, action: &ActionView) -> bool {
        let ivars = self.ivars();
        ivars.purpose == Purpose::Step || is_whole(action, ivars.setting.reading, self.news())
    }

    /// Shows the chosen action with a control for each argument.
    fn draw(&self) {
        let ivars = self.ivars();
        let Some(fields) = ivars.fields.get() else { return };
        let action = self.action();
        let used = ivars.used.borrow().clone();
        let connection = ivars.connections.iter().position(|listed| listed.id == used.connection);
        page::choose(&fields.connection, connection.unwrap_or(0));
        let listed = connection.and_then(|place| ivars.connections.get(place));
        fields.action.removeAllItems();
        for (place, one) in ivars.actions.borrow().iter().enumerate() {
            if let Some(menu) = fields.action.menu() {
                // Straight into the menu, as the button drops a title it has already.
                menu.addItem(&item(self.mtm(), action_title(listed, &one.name, Some(one)), None, ""));
            }
            if one.name == used.action {
                page::choose(&fields.action, place);
            }
        }
        let is_foreign = ivars.purpose == Purpose::Source && action.as_ref().is_some_and(|action| action.foreign);
        fields.foreign.setHidden(!is_foreign);
        self.offer_news(action.as_ref(), &used);
        let about = action
            .as_ref()
            .map(|action| match listed {
                Some(listed) => own::about(&listed.kind, &action.name, &action.description),
                None => action.description.trim(),
            })
            .unwrap_or_default();
        fields.about.setStringValue(&ns(&start(about)));
        fields.about.setToolTip(Some(&ns(about)));
        fields.about.setHidden(about.is_empty());
        let known = action
            .as_ref()
            .map(|action| {
                let statement = listed.and_then(|listed| own::statement(&listed.kind, &action.name));
                let is_open = ivars.purpose.leaves_statements(ivars.setting.reading);
                arguments(&action.schema, &used.arguments, statement.map(|name| (name, is_open)))
            })
            .unwrap_or_default();
        let wordings = action
            .as_ref()
            .map(|action| action.wordings.clone())
            .unwrap_or_default();
        fields.offer_texts(&known, &wordings, &used.text);
        fields
            .step
            .setHidden(ivars.purpose == Purpose::Source || action.is_none());
        let whole = action.as_ref().is_some_and(|action| self.is_whole(action));
        *ivars.arguments.borrow_mut() = fields.offer_arguments(self, known, &used, whole);
        fields.action.setEnabled(action.is_some());
        fields.done.setEnabled(action.is_some());
        build::spin(&fields.spinner, ivars.reads.get());
        self.hide_text();
        self.say(None);
        if fields.window.isVisible() {
            fields.window.recalculateKeyViewLoop();
        }
    }

    /// Offers to start the run by what is new, where the action can tell.
    fn offer_news(&self, action: Option<&ActionView>, used: &Use) {
        let ivars = self.ivars();
        let Some(fields) = ivars.fields.get() else { return };
        let trigger = action.and_then(|action| action.trigger.as_ref());
        let trigger = trigger.filter(|_| ivars.purpose == Purpose::Source);
        fields.news_column.setHidden(trigger.is_none());
        let Some(trigger) = trigger else {
            return fields.news.setState(0);
        };
        let watched = ivars.setting.watched;
        // A template that waits for news wants it wherever the action can tell.
        let wanted = ivars.at.is_none() && ivars.setting.place.is_some_and(|(_, place)| place.news);
        fields.news.setState(isize::from((used.news || wanted) && !watched));
        fields.news.setEnabled(!watched);
        let mut about = vec![if watched {
            t("Eine andere Quelle startet den Lauf schon. Mehr als eine geht nicht.")
        } else {
            t("Der Server sieht selbst nach und startet den Agenten nur, wenn es etwas gibt.")
        }];
        about.extend((trigger.gaps && !watched).then(gaps_words));
        fields.news_about.setStringValue(&ns(&about.join(" ")));
    }

    fn news(&self) -> bool {
        self.ivars().fields.get().is_some_and(|fields| fields.news.state() != 0)
    }

    /// Hides the row of the argument the run fills.
    fn hide_text(&self) {
        let Some(fields) = self.ivars().fields.get() else {
            return;
        };
        let text = self.text();
        if let Some(grid) = fields.grid.borrow().as_ref() {
            for (place, (argument, _)) in (0..).zip(self.ivars().arguments.borrow().iter()) {
                let is_text = text.as_ref() == Some(&argument.name);
                grid.rowAtIndex(place).setHidden(is_text);
            }
        }
        fields.size_arguments();
    }

    /// The argument that takes the text of the run; none for a source.
    fn text(&self) -> Option<String> {
        if self.ivars().purpose == Purpose::Source {
            return None;
        }
        let title = self.ivars().fields.get()?.text.titleOfSelectedItem()?;
        Some(title.to_string())
    }

    fn say(&self, problem: Option<&str>) {
        let Some(fields) = self.ivars().fields.get() else {
            return;
        };
        fields.problem.setStringValue(&ns(problem.unwrap_or_default()));
        fields.problem.setHidden(problem.is_none());
        frame::fit(&fields.window, &fields.content);
        if let Some(why) = problem {
            ide_ui_common::panel::announce(self.mtm(), why);
        }
    }

    fn done(&self) {
        let ivars = self.ivars();
        let (Some(fields), Some(action)) = (ivars.fields.get(), self.action()) else {
            return;
        };
        let text = self.text();
        if ivars.purpose == Purpose::Step && text.is_none() {
            let why = t("Diese Aktion nimmt keinen Text an und kann deshalb kein Schritt sein.");
            return self.say(Some(why));
        }
        // What is still being typed becomes an entry only as the typing ends.
        fields.window.makeFirstResponder(None);
        let read = {
            let shown = ivars.arguments.borrow();
            let known: Vec<Argument> = shown.iter().map(|(argument, _)| argument.clone()).collect();
            let typed: Vec<Typed> = shown.iter().map(|(_, control)| control.typed()).collect();
            fixed(&known, &typed, text.as_deref(), self.is_whole(&action))
        };
        match read {
            Ok(values) => {
                let used = Use {
                    connection: ivars.used.borrow().connection.clone(),
                    action: action.name,
                    arguments: values,
                    text: text.unwrap_or_default(),
                    always: ivars.purpose == Purpose::Step && fields.found.state() == 0,
                    news: self.news(),
                };
                self.end(Some(used));
            }
            Err((name, why)) => {
                self.say(Some(&why.0));
                let shown = ivars.arguments.borrow();
                if let Some((_, control)) = shown.iter().find(|(argument, _)| argument.name == name) {
                    let view = control.view();
                    fields.window.makeFirstResponder(Some(control.focus()));
                    view.scrollRectToVisible(view.bounds());
                }
            }
        }
    }
}

/// A menu that sends `action`, as wide as every field of the sheet.
fn menu(sheet: &UseSheet, action: objc2::runtime::Sel, name: &str) -> Retained<NSPopUpButton> {
    let menu = page::popup(sheet.mtm(), (sheet, action), [""; 0], 0);
    set_label(&menu, Some(name));
    build::fixed_width(&menu, ENTRY);
    menu
}

/// The scrolling place of the arguments, the view they go into and the height it has.
fn scroller(mtm: MainThreadMarker) -> (Retained<NSScrollView>, Retained<NSView>, Retained<NSLayoutConstraint>) {
    let document = flipped(mtm);
    document.setTranslatesAutoresizingMaskIntoConstraints(false);
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&document));
    let width = document
        .widthAnchor()
        .constraintEqualToAnchor(&scroll.contentView().widthAnchor());
    width.setActive(true);
    // Up to the edge of the window, so a scroller that takes room stands beside the fields.
    build::fixed_width(&scroll, WIDTH + INSET);
    let height = scroll.heightAnchor().constraintEqualToConstant(0.0);
    height.setActive(true);
    (scroll, document, height)
}

/// What stands under the title: what the purpose means.
fn about(purpose: Purpose, setting: Setting) -> &'static str {
    if let Some((_, place)) = setting.place {
        return place.action();
    }
    match purpose {
        Purpose::Source if setting.reading == Reading::Beforehand => beforehand_words(),
        Purpose::Source => {
            t("Was du hier festlegst, kann der Agent nicht ändern. Was du offen lässt, bestimmt er selbst.")
        }
        Purpose::Step => t(
            "Der Server führt den Schritt nach dem Lauf einmal aus. Der Agent schreibt nur den Text; alles andere legst du hier fest.",
        ),
    }
}

impl Fields {
    fn new(sheet: &UseSheet) -> Fields {
        let mtm = sheet.mtm();
        let ivars = sheet.ivars();
        let (words, verb) = match (ivars.purpose, ivars.at) {
            (Purpose::Source, None) => (t("Quelle hinzufügen"), t("Hinzufügen")),
            (Purpose::Source, Some(_)) => (t("Quelle bearbeiten"), t("Quelle ändern")),
            (Purpose::Step, None) => (t("Schritt hinzufügen"), t("Hinzufügen")),
            (Purpose::Step, Some(_)) => (t("Schritt bearbeiten"), t("Schritt ändern")),
        };
        let heading = build::wrapping(mtm, words);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(style::PAGE_HEADING)));
        let connection = menu(sheet, sel!(ideUseConnection:), t("Verbindung"));
        for listed in &ivars.connections {
            if let Some(menu) = connection.menu() {
                menu.addItem(&item(mtm, &listed.name, None, ""));
            }
        }
        let action = menu(sheet, sel!(ideUseAction:), t("Aktion"));
        let described = page::note_field(mtm, "", ENTRY);
        let grid = frame::even_grid(mtm);
        frame::add_line(&grid, t("Verbindung"), &connection);
        let chosen = build::column(mtm, space::XXS, &[&action, &described]);
        frame::add_line(&grid, t("Aktion"), &chosen);
        let warning = build::wrapping(mtm, foreign_words(ivars.setting.reading));
        warning.setPreferredMaxLayoutWidth(WIDTH - 36.0);
        let sign = state_symbol(mtm, "person.2.badge.gearshape", &paint::orange());
        let foreign = build::row(mtm, space::M, &[&sign, &warning]);
        let (scroll, document, height) = scroller(mtm);
        let news = build::checkbox(mtm, t("Nur laufen, wenn es hier etwas Neues gibt"));
        let news_about = page::note_field(mtm, "", WIDTH);
        let news_column = build::column(mtm, space::S, &[&news, &news_about]);
        let text = menu(sheet, sel!(ideUseText:), t("Text des Laufs geht in"));
        let text_grid = frame::even_grid(mtm);
        frame::add_line(&text_grid, t("Text des Laufs geht in"), &text);
        let found = build::checkbox(mtm, t("Nur senden, wenn der Lauf etwas gefunden hat"));
        found.setState(isize::from(!ivars.used.borrow().always));
        let step = build::column(mtm, space::L, &[&text_grid, &found]);
        let problem = page::problem(mtm);
        problem.setPreferredMaxLayoutWidth(WIDTH);
        let spinner = build::spinner(mtm, NSControlSize::Small);
        let cancel = build::button(mtm, t("Abbrechen"), sheet, sel!(ideUseCancel:));
        cancel.setKeyEquivalent(&ns("\u{1b}"));
        let done = build::button(mtm, verb, sheet, sel!(ideUseDone:));
        done.setKeyEquivalent(&ns("\r"));
        let buttons = build::row(mtm, space::M, &[&build::spacer(mtm), &spinner, &cancel, &done]);
        build::fixed_width(&buttons, WIDTH);
        let note = page::note_field(mtm, about(ivars.purpose, ivars.setting), WIDTH);
        let content = build::column(
            mtm,
            space::SECTION,
            &[
                &heading,
                &note,
                &grid,
                &foreign,
                &scroll,
                &news_column,
                &step,
                &problem,
                &buttons,
            ],
        );
        scale::set_room_after(&content, space::S, &heading);
        // The three grids read as one.
        scale::set_room_after(&content, space::L - RING, &grid);
        scale::set_room_after(&content, space::L - RING, &scroll);
        content.setEdgeInsets(build::insets(INSET, INSET, INSET, 0.0));
        build::fixed_width(&content, WIDTH + 2.0 * INSET);
        let window = frame::window(mtm);
        window.setTitle(&ns(words));
        window.setContentView(Some(&content));
        scale::follow(&content);
        Fields {
            window,
            content,
            connection,
            action,
            about: described,
            foreign,
            scroll,
            arguments: document,
            height,
            grid: RefCell::default(),
            step,
            text,
            found,
            news,
            news_about,
            news_column,
            problem,
            spinner,
            done,
        }
    }

    /// Offers the arguments of `known` that can take a text, `chosen` or the likeliest picked.
    fn offer_texts(&self, known: &[Argument], wordings: &BTreeMap<String, Wording>, chosen: &str) {
        self.text.removeAllItems();
        let texts = texts(known, wordings);
        let picked = if texts.contains(&chosen) {
            Some(chosen)
        } else {
            likely_text(known, wordings)
        };
        for name in &texts {
            self.text.addItemWithTitle(&ns(name));
        }
        if let Some(picked) = picked {
            self.text.selectItemWithTitle(&ns(picked));
        }
    }

    /// Puts a control for each of `known` into the sheet; `whole` where the action needs what is required from the user.
    fn offer_arguments(
        &self,
        sheet: &UseSheet,
        known: Vec<Argument>,
        used: &Use,
        whole: bool,
    ) -> Vec<(Argument, Control)> {
        let mtm = sheet.mtm();
        for old in self.arguments.subviews().iter() {
            old.removeFromSuperview();
        }
        let grid = frame::even_grid(mtm);
        let mut controls = Vec::new();
        for argument in known {
            let (control, view) = control(
                (sheet, sel!(ideUseEntries:)),
                mtm,
                &argument,
                used,
                argument.is_needed(whole),
            );
            frame::add_line(&grid, argument.title(), &view);
            if matches!(argument.shape, Shape::Statement { .. }) {
                let row = grid.rowAtIndex(grid.numberOfRows() - 1);
                row.setRowAlignment(NSGridRowAlignment::None);
                row.setYPlacement(NSGridCellPlacement::Top);
            }
            controls.push((argument, control));
        }
        self.scroll.setHidden(controls.is_empty());
        self.arguments.addSubview(&grid);
        auto_layout(&[&grid]);
        let within = &self.arguments;
        activate([
            grid.leadingAnchor().constraintEqualToAnchor(&within.leadingAnchor()),
            grid.topAnchor()
                .constraintEqualToAnchor_constant(&within.topAnchor(), RING),
            grid.bottomAnchor()
                .constraintEqualToAnchor_constant(&within.bottomAnchor(), -RING),
        ]);
        scale::follow(&grid);
        *self.grid.borrow_mut() = Some(grid);
        controls
    }

    /// Makes the arguments as high as they are, up to where they scroll.
    fn size_arguments(&self) {
        if let Some(grid) = self.grid.borrow().as_ref() {
            grid.layoutSubtreeIfNeeded();
            self.height
                .setConstant((grid.fittingSize().height + 2.0 * RING).min(HIGHEST));
        }
    }
}

#[cfg(feature = "selftest")]
impl UseSheet {
    /// Presses the button that takes what the sheet set up, once it knows the action.
    pub(super) fn press_done(&self) -> bool {
        let knows = self.action().is_some();
        if knows {
            let me = self.retain();
            me.done();
        }
        knows
    }

    /// Types `value` into the field of the argument `name`; whether there is one.
    pub(super) fn type_in(&self, name: &str, value: &str) -> bool {
        let shown = self.ivars().arguments.borrow();
        let found = shown.iter().find(|(argument, _)| argument.name == name);
        match found {
            Some((_, Control::Field(field))) => field.setStringValue(&ns(value)),
            Some((_, Control::Entries(field))) => {
                let entries: Vec<String> = value.split(',').map(str::to_owned).collect();
                page::set_entries(field, &entries);
            }
            Some((_, Control::Menu(menu))) => menu.selectItemWithTitle(&ns(value)),
            Some((_, Control::Statement(text, _))) => text.setString(&ns(value)),
            None => return false,
        }
        true
    }

    /// Picks the connection whose name or address holds `name`; whether there is one.
    pub(super) fn pick_connection(&self, name: &str) -> bool {
        let mut connections = self.ivars().connections.iter();
        let found = connections.find(|listed| listed.name.contains(name) || listed.address.contains(name));
        let Some(listed) = found else { return false };
        *self.ivars().used.borrow_mut() = Use {
            connection: listed.id.clone(),
            ..Use::default()
        };
        self.look();
        true
    }

    /// Picks the action `name` of the connection; whether there is one.
    pub(super) fn pick_action(&self, name: &str) -> bool {
        let is_there = self.ivars().actions.borrow().iter().any(|action| action.name == name);
        if is_there {
            self.turn_to(name.to_owned());
        }
        is_there
    }

    /// Ticks that the run starts by what is new; whether the action can tell.
    pub(super) fn tick_news(&self) -> bool {
        let Some(fields) = self.ivars().fields.get() else {
            return false;
        };
        let can = !fields.news_column.isHidden() && fields.news.isEnabled();
        if can {
            fields.news.setState(1);
        }
        can
    }

    pub(super) fn window(&self) -> Option<Retained<NSWindow>> {
        self.ivars().fields.get().map(|fields| fields.window.clone())
    }
}
