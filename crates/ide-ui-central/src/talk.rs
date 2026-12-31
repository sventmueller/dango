//! The fixed tab: the conversation with the central agent in a centred column with the message field below it, or what
//! has to be done before there is one. It shows the app's one conversation, so two windows never differ; an entry keeps
//! its view while it reads the same, so what the user selected or is writing on a card stays.

mod card;
mod entries;
mod items;
mod message;
pub(crate) mod opened;
pub(crate) mod parts;
#[cfg(feature = "selftest")]
mod selftest_probe;

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use ide_central::model::SYMBOL;
use ide_central::model::talk::{Conversation, Stage};
use ide_central::wire::{Call, Entries, Said, SettingsPage, TalkEntry};
use ide_ui_agent_cards::text::CardText;
use ide_ui_agent_kit::{State, style, text_size, ui};
use ide_ui_common::panel::{EmptyButton, EmptyState, empty_state};
use ide_ui_common::util::{Observation, activate, flipped, guarded, observe};
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_common::{build, constant};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSLayoutConstraint, NSScrollView, NSStackView, NSTextDelegate, NSTextView, NSTextViewDelegate, NSView,
    NSViewBoundsDidChangeNotification,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSSize, NSString, NSURL};
use splat_i18n::t;

use crate::host::{Away, ask, host};
use crate::written::written;
use card::CardView;
use entries::{Ctx, Drawn};
use items::{Item, Key, Reads};
use message::Message;

/// The widest the column gets.
const WIDEST: f64 = 620.0;
/// The room beside it at the least, and above and below what is in it.
const MARGIN: f64 = 20.0;
/// The room between two entries.
const GAP: f64 = 14.0;
/// How near its end the conversation counts as read to the end, so it goes on following it.
const NEAR: f64 = 40.0;

/// An item that shows.
struct Shown {
    item: Item,
    view: Retained<NSView>,
    /// The text of an answer that is being written.
    writes: Option<Retained<CardText>>,
    card: Option<Retained<CardView>>,
}

pub struct Ivars {
    /// The window whose tab it is.
    workspace: WorkspaceId,
    kit: Rc<State>,
    ui: OnceCell<Ui>,
    shown: RefCell<Vec<Shown>>,
    stage: RefCell<Option<Stage>>,
    /// Why nothing could be asked as the stage was drawn.
    away: RefCell<Option<Away>>,
    /// The entries whose folded text shows.
    open: RefCell<HashSet<u64>>,
    /// Earlier entries are on their way.
    asks_earlier: Cell<bool>,
    /// A card to bring into view once it is read.
    sought: Cell<Option<u64>>,
    changes: OnceCell<Vec<Observation>>,
}

struct Ui {
    scroll: Retained<NSScrollView>,
    column: Retained<NSStackView>,
    /// The width of the column, which follows that of the view.
    width: Retained<NSLayoutConstraint>,
    message: Retained<Message>,
    message_width: Retained<NSLayoutConstraint>,
    /// What stands in place of the conversation while there is none.
    instead: RefCell<Option<Retained<NSView>>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `HubView` does not implement Drop; objc2 drops its ivars.
    /// The conversation with the central agent.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEHubView"]
    #[ivars = Ivars]
    pub struct HubView;

    unsafe impl NSObjectProtocol for HubView {}

    unsafe impl NSTextDelegate for HubView {}

    unsafe impl NSTextViewDelegate for HubView {
        /// Opens pages and addresses only: the text may be written by strangers, and a file or another app's link in
        /// it is nothing to open with a click.
        #[unsafe(method(textView:clickedOnLink:atIndex:))]
        fn clicked_on_link(&self, _view: &NSTextView, link: &AnyObject, _index: usize) -> bool {
            guarded(true, || !leads_to_web(link))
        }
    }

    impl HubView {
        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: The superclass's implementation, with this method's signature.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            guarded((), || self.follow_width());
        }

        #[unsafe(method(ideHubEarlier:))]
        fn earlier_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.read_earlier());
        }

        #[unsafe(method(ideHubOpenTask:))]
        fn open_task_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(TalkEntry { said: Said::Task(task), .. }) = entry_of(sender) {
                    host().open_task(self.ivars().workspace, &task);
                }
            });
        }

        #[unsafe(method(ideHubDraft:))]
        fn draft_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(TalkEntry { said: Said::Drafted { draft, .. }, .. }) = entry_of(sender) {
                    crate::tabs::open_draft(self.ivars().workspace, &draft);
                }
            });
        }

        #[unsafe(method(ideHubBarred:))]
        fn barred_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(TalkEntry { said: Said::Barred { page, .. }, .. }) = entry_of(sender) {
                    match page {
                        SettingsPage::MacSources => host().show_sources(),
                        SettingsPage::Connectors => host().show_services(),
                        SettingsPage::Central => host().show_settings(),
                        SettingsPage::Unknown => {}
                    }
                }
            });
        }

        #[unsafe(method(ideHubFold:))]
        fn fold_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(id) = build::place_of(sender) {
                    self.fold(id as u64);
                }
            });
        }

        #[unsafe(method(ideHubMemory:))]
        fn memory_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(window) = self.window() {
                    crate::memory::show(&window);
                }
            });
        }

        #[unsafe(method(ideHubRepeat:))]
        fn repeat_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let said = host().conversation().and_then(|talk| items::last_said(&talk));
                if let (Some((entry, text, files)), Some(ui)) = (said, self.ivars().ui.get()) {
                    ui.message.again(entry, text, files);
                }
            });
        }

        #[unsafe(method(ideHubFile:))]
        fn file_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let said = host().conversation();
                if let Some((entry, file)) = said.and_then(|talk| items::file_at(&talk, build::tag_of(sender))) {
                    opened::open(self, entry, file);
                }
            });
        }

        #[unsafe(method(ideHubSettings:))]
        fn settings_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().show_settings());
        }

        #[unsafe(method(ideHubServers:))]
        fn servers_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().show_servers());
        }

        #[unsafe(method(ideHubSetUp:))]
        fn set_up_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(window) = self.window() {
                    crate::settings::set_up(&window);
                }
            });
        }
    }
);

/// The entry whose button `sender` is.
fn entry_of(sender: Option<&AnyObject>) -> Option<TalkEntry> {
    let id = u64::try_from(build::tag_of(sender)).ok()?;
    let talk = host().conversation()?;
    talk.entries.iter().find(|entry| entry.id == id).cloned()
}

/// Whether `link` is a page or an address to write to.
fn leads_to_web(link: &AnyObject) -> bool {
    let address = match link.downcast_ref::<NSURL>() {
        Some(url) => url.absoluteString().map(|address| address.to_string()),
        None => link.downcast_ref::<NSString>().map(ToString::to_string),
    };
    let address = address.unwrap_or_default().to_lowercase();
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| address.starts_with(scheme))
}

/// How wide the column is in a view `width` wide.
fn column_width(width: f64) -> f64 {
    (width - 2.0 * MARGIN).clamp(40.0, style::chat(WIDEST).max(40.0))
}

impl HubView {
    /// The conversation for the fixed tab of the window `workspace`.
    pub fn new(mtm: MainThreadMarker, workspace: WorkspaceId) -> Retained<HubView> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            workspace,
            kit: Rc::default(),
            ui: OnceCell::new(),
            shown: RefCell::default(),
            stage: RefCell::default(),
            away: RefCell::default(),
            open: RefCell::default(),
            asks_earlier: Cell::default(),
            sought: Cell::default(),
            changes: OnceCell::new(),
        });
        // SAFETY: NSView's plain initializer, called once on the newly allocated view.
        let this: Retained<HubView> = unsafe { msg_send![super(this), init] };
        let _ = this.ivars().ui.set(this.build(mtm));
        this.watch(mtm);
        this.refresh();
        this
    }

    fn build(&self, mtm: MainThreadMarker) -> Ui {
        let column = ui::column(mtm, GAP, &[]);
        ui::keep_spacing(&column, GAP);
        let document = flipped(mtm);
        document.addSubview(&column);
        document.setTranslatesAutoresizingMaskIntoConstraints(false);
        let scroll = NSScrollView::new(mtm);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDocumentView(Some(&document));
        let message = Message::new(mtm, &self.ivars().kit, self.ivars().workspace);
        self.addSubview(&scroll);
        self.addSubview(&message);
        ide_ui_common::util::auto_layout(&[&scroll, &message]);
        let clip = scroll.contentView();
        let width = column.widthAnchor().constraintEqualToConstant(column_width(600.0));
        let message_width = message.widthAnchor().constraintEqualToConstant(column_width(600.0));
        activate([
            scroll.topAnchor().constraintEqualToAnchor(&self.topAnchor()),
            scroll.leadingAnchor().constraintEqualToAnchor(&self.leadingAnchor()),
            scroll.trailingAnchor().constraintEqualToAnchor(&self.trailingAnchor()),
            scroll.bottomAnchor().constraintEqualToAnchor(&message.topAnchor()),
            message.centerXAnchor().constraintEqualToAnchor(&self.centerXAnchor()),
            message
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&self.bottomAnchor(), -MARGIN),
            message_width.clone(),
            document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
            document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
            document.widthAnchor().constraintEqualToAnchor(&clip.widthAnchor()),
            column
                .centerXAnchor()
                .constraintEqualToAnchor(&document.centerXAnchor()),
            column
                .topAnchor()
                .constraintEqualToAnchor_constant(&document.topAnchor(), MARGIN),
            column
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&document.bottomAnchor(), -MARGIN),
            width.clone(),
        ]);
        Ui {
            scroll,
            column,
            width,
            message,
            message_width,
            instead: RefCell::default(),
        }
    }

    fn watch(&self, mtm: MainThreadMarker) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let me = Weak::from(self);
        let follow = |act: fn(&HubView)| {
            let me = me.clone();
            move || {
                if let Some(me) = me.load() {
                    act(&me);
                }
            }
        };
        let (talk, overview) = (follow(HubView::refresh), follow(HubView::refresh));
        let (sized, scrolled) = (follow(HubView::text_size_changed), follow(HubView::scrolled));
        let clip = ui.scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        let bounds = constant!(NSViewBoundsDidChangeNotification);
        let _ = self.ivars().changes.set(vec![
            observe(mtm, &NSString::from_str(crate::TALK_CHANGED), None, move |_| talk()),
            observe(mtm, &NSString::from_str(crate::CHANGED), None, move |_| overview()),
            observe(mtm, bounds, Some(&clip), move |_| scrolled()),
            text_size::watch(mtm, sized),
        ]);
    }

    /// Shows what the app knows now.
    fn refresh(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let talk = host().conversation();
        let away = host().away();
        let stage = Stage::of(talk.as_deref(), away.is_some(), host().refuses());
        let empty = Conversation::default();
        let talk = talk.as_deref().unwrap_or(&empty);
        self.show_stage(ui, (&stage, away.as_ref()), talk);
        self.take(ui, talk);
        ui.message.follow(&stage, away.as_ref(), talk);
        self.ivars().stage.replace(Some(stage));
        self.ivars().away.replace(away);
        if let Some(card) = self.ivars().sought.get() {
            self.reveal(card);
        }
    }

    /// Puts what `stage` asks of the user in the conversation's place, unless there is one to read.
    fn show_stage(&self, ui: &Ui, (stage, away): (&Stage, Option<&Away>), talk: &Conversation) {
        let has_talk = !talk.entries.is_empty();
        let words = self.words(stage, away).filter(|_| !has_talk);
        ui.scroll.setHidden(words.is_some());
        ui.message.setHidden(words.is_some() && *stage != Stage::Talks);
        let is_same =
            self.ivars().stage.borrow().as_ref() == Some(stage) && self.ivars().away.borrow().as_ref() == away;
        if is_same && ui.instead.borrow().is_some() == words.is_some() {
            return;
        }
        if let Some(old) = ui.instead.take() {
            old.removeFromSuperview();
        }
        let Some(words) = words else { return };
        let view = Retained::into_super(empty_state(self.mtm(), words));
        self.addSubview(&view);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            view.centerXAnchor().constraintEqualToAnchor(&self.centerXAnchor()),
            view.centerYAnchor().constraintEqualToAnchor(&self.centerYAnchor()),
        ]);
        ui.instead.replace(Some(view));
    }

    fn words<'a>(&'a self, stage: &'a Stage, away: Option<&'a Away>) -> Option<EmptyState<'a>> {
        let mut button = None;
        let (symbol, title, detail) = match stage {
            Stage::Reads => return None,
            Stage::Away => {
                let away = away?;
                button = crate::away::button(away, self, sel!(ideHubServers:));
                let own = t("Sobald der Server wieder da ist, geht das Gespräch hier weiter.");
                (away.symbol, away.title.as_str(), crate::away::text(away, own))
            }
            Stage::Refuses(why) => (SYMBOL, t("Zentrale nicht verfügbar"), why.as_str()),
            Stage::SetUp => {
                button = Some(EmptyButton::Push {
                    title: t("Einrichten …"),
                    target: self,
                    action: sel!(ideHubSetUp:),
                });
                (
                    SYMBOL,
                    t("Zentrale einrichten"),
                    t(
                        "Sag der Zentrale, was du willst. Sie findet das Projekt, gibt Agenten Arbeit und behält den Überblick. Wähle dafür zuerst, wer antwortet und was die Zentrale sehen darf.",
                    ),
                )
            }
            Stage::Talks => (
                SYMBOL,
                t("Womit soll es losgehen?"),
                t(
                    "Schreib unten, was zu tun ist. Eine Anweisung, die die Zentrale selbst formuliert, siehst du immer zuerst auf einer Karte.",
                ),
            ),
        };
        Some(EmptyState {
            symbol,
            title,
            detail,
            width: ide_ui_common::style::EXPLANATION_WIDTH * 1.4,
            semibold: false,
            button,
        })
    }

    /// Shows `talk`: only what reads differently gets a new view.
    fn take(&self, ui: &Ui, talk: &Conversation) {
        let was_at_end = self.is_at_end();
        let anchor = self.first_in_view(ui);
        let mut old = self.ivars().shown.take();
        let new: Vec<Shown> = (items::items(talk, written).into_iter())
            .filter_map(|item| {
                let place = old.iter().position(|shown| shown.item.key == item.key);
                let kept = place.map(|place| old.remove(place));
                self.shown(item, kept, talk)
            })
            .collect();
        for (place, shown) in new.iter().enumerate() {
            let stands = ui.column.arrangedSubviews();
            if stands.iter().nth(place).is_some_and(|view| view == shown.view) {
                continue;
            }
            shown.view.removeFromSuperview();
            ui.column
                .insertArrangedSubview_atIndex(&shown.view, place.cast_signed());
            (shown.view.widthAnchor())
                .constraintEqualToAnchor(&ui.column.widthAnchor())
                .setActive(true);
        }
        for view in ui.column.arrangedSubviews().iter().skip(new.len()) {
            view.removeFromSuperview();
        }
        self.ivars().shown.replace(new);
        self.layoutSubtreeIfNeeded();
        if was_at_end {
            self.scroll_to_end();
        } else if let Some((view, above)) = anchor {
            // SAFETY: Asking a view for its superview on the main thread, where views live.
            let stays = unsafe { view.superview() }.is_some();
            if stays {
                self.scroll_to(ui, view.frame().origin.y - above);
            }
        }
    }

    /// `item` with its view: the one it had in `kept` where that still reads the same or can take the change.
    fn shown(&self, item: Item, kept: Option<Shown>, talk: &Conversation) -> Option<Shown> {
        let mtm = self.mtm();
        if let Some(kept) = kept {
            if kept.item.reads == item.reads {
                return Some(kept);
            }
            if let Some(kept) = changed_in_place(kept, &item, talk) {
                return Some(kept);
            }
        }
        let plain = |view| Shown {
            item: item.clone(),
            view,
            writes: None,
            card: None,
        };
        match (&item.key, &item.reads) {
            (Key::Earlier, _) => Some(plain(entries::earlier(mtm, self))),
            (Key::Works, _) => Some(plain(entries::working(mtm))),
            (Key::Day(_), Reads::Words(words)) => Some(plain(entries::day(mtm, words))),
            (Key::Day(_), _) => None,
            (Key::Entry(id), reads) => {
                let entry = entry(talk, *id)?;
                if let Said::Card(card) = &entry.said {
                    let card = CardView::new(mtm, *id, card, &self.ivars().kit);
                    let view = Retained::into_super(card.clone());
                    return Some(Shown {
                        card: Some(card),
                        ..plain(view)
                    });
                }
                let ctx = Ctx {
                    mtm,
                    kit: &self.ivars().kit,
                    target: self,
                    width: self.ivars().ui.get().map_or(WIDEST, |ui| ui.width.constant()),
                    is_open: self.ivars().open.borrow().contains(id),
                    may_repeat: matches!(reads, Reads::Entry { may_repeat: true, .. }),
                };
                let Drawn { view, writes } = entries::draw(&ctx, entry)?;
                Some(Shown { writes, ..plain(view) })
            }
        }
    }

    fn fold(&self, id: u64) {
        {
            let mut open = self.ivars().open.borrow_mut();
            if !open.remove(&id) {
                open.insert(id);
            }
        }
        (self.ivars().shown.borrow_mut()).retain(|shown| shown.item.key != Key::Entry(id));
        self.refresh();
    }

    fn follow_width(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let width = column_width(self.bounds().size.width);
        if (ui.width.constant() - width).abs() < 0.5 {
            return;
        }
        let was_at_end = self.is_at_end();
        ui.width.setConstant(width);
        ui.message_width.setConstant(width);
        if was_at_end {
            self.layoutSubtreeIfNeeded();
            self.scroll_to_end();
        }
    }

    /// Draws every entry anew at the text size of now; the cards keep what the user wrote on them.
    fn text_size_changed(&self) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.message.text_size_changed();
        }
        for shown in self.ivars().shown.borrow().iter() {
            if let Some(card) = &shown.card {
                card.text_size_changed();
            }
        }
        (self.ivars().shown.borrow_mut()).retain(|shown| shown.card.is_some());
        self.follow_width();
        self.refresh();
    }

    fn is_at_end(&self) -> bool {
        let Some(ui) = self.ivars().ui.get() else { return true };
        let seen = ui.scroll.documentVisibleRect();
        let height = ui.scroll.documentView().map_or(0.0, |view| view.frame().size.height);
        seen.origin.y + seen.size.height >= height - NEAR
    }

    pub(crate) fn scroll_to_end(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let height = ui.scroll.documentView().map_or(0.0, |view| view.frame().size.height);
        self.scroll_to(ui, height - ui.scroll.contentView().bounds().size.height);
    }

    fn scroll_to(&self, ui: &Ui, y: f64) {
        let clip = ui.scroll.contentView();
        clip.scrollToPoint(NSPoint::new(0.0, y.max(0.0)));
        ui.scroll.reflectScrolledClipView(&clip);
    }

    /// The first entry in view and how far it lies below the top, which stays its place as others come before it.
    fn first_in_view(&self, ui: &Ui) -> Option<(Retained<NSView>, f64)> {
        let top = ui.scroll.documentVisibleRect().origin.y;
        let shown = self.ivars().shown.borrow();
        let entries = shown.iter().filter(|shown| matches!(shown.item.key, Key::Entry(_)));
        let mut below = entries.filter(|shown| shown.view.frame().origin.y + shown.view.frame().size.height > top);
        below
            .next()
            .map(|shown| (shown.view.clone(), shown.view.frame().origin.y - top))
    }

    /// Reads what was said before once the user scrolls to the beginning.
    fn scrolled(&self) {
        let is_scrolled_up = self.ivars().ui.get().is_some_and(|ui| {
            let at = ui.scroll.documentVisibleRect().origin.y;
            at < NEAR && !self.is_at_end()
        });
        if is_scrolled_up {
            self.read_earlier();
        }
    }

    fn read_earlier(&self) {
        let before = host().conversation().and_then(|talk| talk.before());
        let Some(before) = before.filter(|_| !host().is_away()) else {
            return;
        };
        if self.ivars().asks_earlier.replace(true) {
            return;
        }
        let me = Weak::from(self);
        ask::<Entries>(Call::EarlierTalk { before }, move |found| {
            if let Some(me) = me.load() {
                me.ivars().asks_earlier.set(false);
            }
            match found {
                Ok(found) => host().change(Box::new(move |held| held.take_earlier(before, found))),
                Err(why) => ide_core::diag::report("reading earlier entries of the hub's conversation", why),
            }
        });
    }

    /// Brings the card `id` into view, now or once it is read.
    pub fn reveal(&self, id: u64) {
        let view = self.view_of(id);
        self.ivars().sought.set(view.is_none().then_some(id));
        if let (Some(view), Some(ui)) = (view, self.ivars().ui.get()) {
            self.layoutSubtreeIfNeeded();
            self.scroll_to(ui, view.frame().origin.y - MARGIN);
            if let Some(window) = self.window() {
                window.recalculateKeyViewLoop();
            }
        }
    }

    fn view_of(&self, id: u64) -> Option<Retained<NSView>> {
        let shown = self.ivars().shown.borrow();
        let mut found = shown.iter().filter(|shown| shown.item.key == Key::Entry(id));
        found.next().map(|shown| shown.view.clone())
    }

    /// Puts the keyboard's focus into the message field.
    pub fn write(&self) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.message.take_focus();
        }
    }
}

fn entry(talk: &Conversation, id: u64) -> Option<&TalkEntry> {
    talk.entries.iter().find(|entry| entry.id == id)
}

/// `kept` with what `item` says by now, where its view can take that.
fn changed_in_place(mut kept: Shown, item: &Item, talk: &Conversation) -> Option<Shown> {
    let Key::Entry(id) = item.key else { return None };
    match (&entry(talk, id)?.said, &kept.card, &kept.writes) {
        (Said::Card(card), Some(view), _) => view.follow(card),
        (Said::Agent { text, writes: true, .. }, _, Some(view)) if view.update_markdown(text) => {}
        _ => return None,
    }
    kept.item = item.clone();
    Some(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_column_keeps_its_margins_and_does_not_grow_without_end() {
        assert_eq!(column_width(400.0), 360.0);
        assert_eq!(column_width(2000.0), style::chat(WIDEST));
        assert_eq!(column_width(0.0), 40.0);
    }

    #[test]
    fn only_pages_and_addresses_open_from_the_text() {
        let leads = |link: &str| leads_to_web(&NSString::from_str(link));
        assert!(leads("https://example.org") && leads("MAILTO:a@example.org"));
        assert!(!leads("file:///etc/passwd") && !leads("x-other://run") && !leads("notes.md"));
    }
}
