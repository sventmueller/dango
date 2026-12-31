//! What the user writes to the central agent: the same field as under a thread, with its dictation and what it attaches.
//! Words alone go through the outbox and leave once the server answers; with files they go at once or stay in the field.

use std::cell::{Cell, OnceCell, RefCell};
use std::time::Duration;

use ide_central::wire::Call;
use ide_companion::outbox::Entry;
use ide_companion::{Action, server_target};
use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::NSUUID;
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIButton, UIColor, UIContentSizeCategoryAdjusting, UIContentSizeCategoryExtraLarge,
    UILayoutConstraintAxis, UILayoutPriorityDefaultHigh, UIMenuElement, UIScrollView, UIStackViewAlignment, UIView,
};
use splat_i18n::t;

use super::files::{Chooser, Chosen, From};
use super::{DICTATION, HubController};
use crate::appearance::ns;
use crate::context::launched_with;
use crate::hub_model::uploads::{Unattached, Upload, Uploads};
use crate::outbox::going::Unkept;
use crate::thread::attach::{Shared, TILE, plus_button, tile};
use crate::thread::bar::{Bar, removable};
use crate::thread_model::draft::dictated;
use crate::ui_helpers::{action, alert};
use crate::view_kit::{Text, activate, label, round, stack, symbol};
use crate::{deliver, hub_link, later, link, prompts, screen, voice};

/// The widest tile of a file without a picture.
const WIDE: f64 = 150.0;
/// Until the demo writes, by when the page stands at its end.
const WRITES: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Writing {
    bar: OnceCell<Bar>,
    chooser: OnceCell<Retained<Chooser>>,
    files: RefCell<Uploads<Shared>>,
    dictating: Cell<bool>,
    /// A message with files is on its way.
    sends: Cell<bool>,
}

impl HubController {
    /// The field, to stand under the conversation.
    pub(super) fn field(&self) -> Retained<UIView> {
        let mtm = self.mtm();
        let writing = &self.ivars().writing;
        let bar = writing.bar.get_or_init(|| {
            let tapped = action(self, Self::send_tapped);
            let bar = Bar::new(mtm, &tapped, ProtocolObject::from_ref(self), &self.plus());
            bar.root
                .setBackgroundColor(Some(&UIColor::systemGroupedBackgroundColor()));
            bar.text
                .setAccessibilityLabel(Some(&ns(t("Nachricht an die Zentrale"))), mtm);
            bar.set_talk(&self.microphone());
            bar
        });
        bar.root.clone()
    }

    fn plus(&self) -> Retained<UIButton> {
        let mtm = self.mtm();
        let items = From::offered(mtm).into_iter().map(|(place, title, symbol)| {
            let weak = Weak::from(self);
            let choose = screen::action(mtm, title, Some(symbol), move || {
                if let Some(this) = weak.load() {
                    this.choose(place);
                }
            });
            Retained::into_super(choose)
        });
        let items: Vec<Retained<UIMenuElement>> = items.collect();
        plus_button(mtm, &items)
    }

    fn choose(&self, place: From) {
        let mtm = self.mtm();
        if hub_link::with_hub(mtm, |hub| hub.held().is_some_and(|held| held.takes_files)) != Some(true) {
            let why = t("Dieser Server nimmt noch keine Dateien an. Aktualisiere den Server.");
            return alert(self, t("Nicht angehängt"), why);
        }
        let writing = &self.ivars().writing;
        let chooser = writing.chooser.get_or_init(|| {
            let weak = Weak::from(self);
            Chooser::new(mtm, move |file| {
                if let Some(this) = weak.load() {
                    this.attach(file);
                }
            })
        });
        hub_link::stay(mtm);
        chooser.present(self, place, writing.files.borrow().room());
    }

    fn attach(&self, file: Result<Chosen, Unattached>) {
        let attached = file.and_then(|file| self.ivars().writing.files.borrow_mut().attach(file));
        self.show_files();
        if let Err(why) = attached {
            self.tell(t("Nicht angehängt"), &why.words());
        }
    }

    fn show_files(&self) {
        let mtm = self.mtm();
        let writing = &self.ivars().writing;
        let Some(bar) = writing.bar.get() else { return };
        let files = writing.files.borrow();
        let tiles: Vec<Retained<UIView>> = (files.files().iter().enumerate())
            .map(|(at, file)| {
                let gone = action(self, move |this: &Self| {
                    this.ivars().writing.files.borrow_mut().detach(at);
                    this.show_files();
                });
                removable(mtm, &of_file(mtm, file), &gone)
            })
            .collect();
        let count = tiles.len();
        if count == 0 {
            bar.set_above(&[], 0);
        } else {
            bar.set_above(&[&strip(mtm, &tiles)], count);
        }
        drop(files);
        self.update_field();
    }

    /// The button whose dictation goes into the field and, on a tap on the send button, on to the server.
    fn microphone(&self) -> Retained<UIButton> {
        let (weak, changed) = (Weak::from(self), Weak::from(self));
        voice::dictation_button(
            self.mtm(),
            DICTATION.to_owned(),
            move |text, send| {
                if let Some(this) = weak.load() {
                    this.dictated(text, send);
                }
            },
            move |dictating| {
                if let Some(this) = changed.load() {
                    this.ivars().writing.dictating.set(dictating);
                    this.update_field();
                }
            },
        )
    }

    /// Adds dictated `text` to what is typed and sends it all when `send`.
    fn dictated(&self, text: &str, send: bool) {
        let Some(bar) = self.ivars().writing.bar.get() else {
            return;
        };
        if !text.is_empty() {
            hub_link::stay(self.mtm());
            bar.set_typed(&dictated(&bar.typed(), text));
        }
        self.update_field();
        if send && !bar.typed().is_empty() {
            self.send_tapped();
        }
    }

    pub(super) fn update_field(&self) {
        let writing = &self.ivars().writing;
        let Some(bar) = writing.bar.get() else { return };
        bar.root.setHidden(self.prefix().is_none());
        let sends = writing.sends.get();
        let mut look = bar.held(writing.dictating.get()).look(self.works(), false, !sends);
        look.attaches = !sends && writing.files.borrow().room() > 0;
        bar.update(look, true, t("Nachricht an die Zentrale"));
        bar.set_busy(sends);
    }

    pub(super) fn fit_field(&self) {
        if let Some(bar) = self.ivars().writing.bar.get() {
            bar.fit();
        }
    }

    /// Sends what the field holds, what is dictated along with it, or stops the agent while it holds nothing.
    fn send_tapped(&self) {
        let mtm = self.mtm();
        let writing = &self.ivars().writing;
        let Some(bar) = writing.bar.get() else { return };
        if writing.sends.get() || (writing.dictating.get() && voice::send_dictation(mtm, DICTATION)) {
            return;
        }
        let text = bar.typed();
        if !writing.files.borrow().files().is_empty() {
            return self.say_with_files(&text);
        }
        if !text.is_empty() {
            return self.say(None, text);
        }
        let Some(prefix) = self.prefix().filter(|_| self.works()) else {
            return;
        };
        let weak = Weak::from(self);
        hub_link::change(mtm, &prefix, Call::StopTalk {}, move |_, done| {
            if let (Some(this), Err(why)) = (weak.load(), &done) {
                this.failed(why);
            }
        });
    }

    fn say_with_files(&self, text: &str) {
        let mtm = self.mtm();
        let writing = &self.ivars().writing;
        let Some(prefix) = self.prefix() else { return };
        let id = || NSUUID::new().UUIDString().to_string();
        let call = writing.files.borrow_mut().say(text, id);
        writing.sends.set(true);
        self.ivars().follow.set(true);
        self.update_field();
        let (weak, said) = (Weak::from(self), text.to_owned());
        hub_link::change(mtm, &prefix, call, move |_, done| {
            let Some(this) = weak.load() else { return };
            this.ivars().writing.sends.set(false);
            match done {
                Ok(()) => {
                    this.ivars().writing.files.borrow_mut().clear();
                    this.show_files();
                    this.said(&said);
                }
                Err(why) => {
                    this.update_field();
                    this.failed(&why);
                }
            }
        });
    }

    /// Puts `text` into the outbox, in place of what the command `old` said, from where it goes out once.
    pub(super) fn say(&self, old: Option<String>, text: String) {
        let mtm = self.mtm();
        let Some(prefix) = self.prefix().filter(|_| !text.is_empty()) else {
            return;
        };
        if !self.ivars().storing.begin() {
            return;
        }
        self.ivars().follow.set(true);
        let weak = Weak::from(self);
        let said = text.clone();
        let kept = move |mtm: MainThreadMarker, kept: Result<(), Unkept>| {
            if let Some(this) = weak.load() {
                this.ivars().storing.end();
                match kept {
                    Ok(()) => this.said(&said),
                    Err(why) => alert(&this, t("Nicht gesendet"), why.reason()),
                }
            }
            deliver::pump(mtm);
        };
        if launched_with("-demo") {
            let call = Uploads::<()>::default().say(&text, String::new);
            return hub_link::change(mtm, &prefix, call, move |mtm, _| kept(mtm, Ok(())));
        }
        let server = server_target(&prefix);
        let entry = Entry::new(link::command(Action::Say { server, text }), Vec::new());
        prompts::keep_instead(mtm, old, entry, kept);
    }

    /// The end of the conversation, as `-open hub/end` shows it; with `-writes` the demo then fills the field and brings
    /// up the keyboard.
    pub(crate) fn show_end(&self) {
        self.scroll_to_end(false);
        if !(launched_with("-demo") && launched_with("-writes")) {
            return;
        }
        let weak = Weak::from(self);
        later::after(self.mtm(), WRITES, move |_| {
            let Some(this) = weak.load() else { return };
            let Some(bar) = this.ivars().writing.bar.get() else {
                return;
            };
            bar.set_typed("Compare the sketch with the page.\nName what is missing.\nThen write the ticket.");
            this.attach(Ok(Upload {
                name: "Pricing sketch.txt".into(),
                bytes: 2,
                content: "b2s=".into(),
                thumb: None,
            }));
            bar.text.becomeFirstResponder();
        });
    }

    /// `text` is on its way, so the field lets go of it unless the user typed on.
    fn said(&self, text: &str) {
        if let Some(bar) = self.ivars().writing.bar.get()
            && bar.typed() == text
        {
            bar.set_typed("");
        }
        self.show();
    }

    /// Takes back what the command `id` says, unless it is on its way.
    pub(super) fn take_back(&self, id: &str, text: &str) {
        if prompts::is_sending(self.mtm(), id) {
            return;
        }
        prompts::settle(&[id.to_owned()]);
        if let Some(bar) = self.ivars().writing.bar.get()
            && bar.typed().is_empty()
        {
            bar.set_typed(text);
        }
        self.show();
    }
}

/// `file` as its picture, or as its symbol and name.
fn of_file(mtm: MainThreadMarker, file: &Upload<Shared>) -> Retained<UIView> {
    if let Some(Shared(thumb)) = &file.thumb {
        let tile = tile(mtm, thumb);
        tile.setIsAccessibilityElement(true, mtm);
        tile.setAccessibilityLabel(Some(&ns(&file.name)), mtm);
        return tile;
    }
    let sign = symbol(mtm, "doc", &UIColor::secondaryLabelColor(), Text::Footnote);
    let name = label(mtm, &file.name, &Text::Caption.font(), &UIColor::labelColor(), 2);
    name.setAdjustsFontForContentSizeCategory(true);
    let words = stack(
        mtm,
        &[&sign, &name],
        UILayoutConstraintAxis::Vertical,
        2.0,
        UIStackViewAlignment::Leading,
    );
    let tile = UIView::new(mtm);
    // SAFETY: UIKit's own constant, which never changes.
    tile.setMaximumContentSizeCategory(Some(unsafe { UIContentSizeCategoryExtraLarge }));
    tile.setBackgroundColor(Some(&UIColor::secondarySystemFillColor()));
    round(&tile, 10.0);
    words.setTranslatesAutoresizingMaskIntoConstraints(false);
    tile.setTranslatesAutoresizingMaskIntoConstraints(false);
    tile.addSubview(&words);
    activate(&[
        words
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&tile.leadingAnchor(), 8.0),
        // The badge that removes it stands in the corner.
        words
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&tile.trailingAnchor(), -26.0),
        words.centerYAnchor().constraintEqualToAnchor(&tile.centerYAnchor()),
        tile.heightAnchor().constraintEqualToConstant(TILE),
        tile.widthAnchor().constraintLessThanOrEqualToConstant(WIDE),
    ]);
    tile
}

/// `tiles` in a row that scrolls sideways where the field is too narrow for them.
fn strip(mtm: MainThreadMarker, tiles: &[Retained<UIView>]) -> Retained<UIView> {
    let views: Vec<&UIView> = tiles.iter().map(|tile| &**tile).collect();
    let row = stack(
        mtm,
        &views,
        UILayoutConstraintAxis::Horizontal,
        8.0,
        UIStackViewAlignment::Center,
    );
    let scroll = UIScrollView::new(mtm);
    scroll.setShowsHorizontalScrollIndicator(false);
    row.setTranslatesAutoresizingMaskIntoConstraints(false);
    scroll.addSubview(&row);
    let content = scroll.contentLayoutGuide();
    let fills = scroll.widthAnchor().constraintEqualToConstant(10_000.0);
    fills.setPriority(UILayoutPriorityDefaultHigh);
    activate(&[
        row.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
        row.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
        row.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
        row.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
        scroll.heightAnchor().constraintEqualToConstant(TILE),
        fills,
    ]);
    scroll.into_super()
}
