//! A draft of the central agent, to be read, changed and sent (docs/phase-43.md, E628). What the user writes goes to the
//! server every few seconds and as they leave, and stays on the iPhone while the server is away.

use std::cell::{OnceCell, RefCell};

use ide_central::model::draft::{asks_before_discard, size};
use ide_central::wire::{Call, Draft, DraftDeed, DraftText, Drafts};
use ide_companion::deliver::Failure;
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{UIBarButtonItem, UIColor, UIListContentConfiguration, UIPasteboard, UITextField, UIView};
use serde_json::Value;
use splat_i18n::t;

use super::drafts::ask_discard;
use super::files::{self, Attachment, Chooser};
use super::inputs::{self, Kind, WritingField};
use super::page::{Ask, At, Body, Nothing, Page, deed, entry, small_title, tell};
use super::written;
use crate::appearance::ns;
use crate::hub_link;
use crate::hub_link::pages;
use crate::hub_model::drafts::{Desk, Look, MOST_BYTES, Step, facts, has_to, question, recipients, subject_title};
use crate::hub_model::uploads::Unattached;
use crate::list::{ListController, Row, Section};
use crate::screen;

/// The fields, made once, as they keep what the user types while the rows around them change.
struct Fields {
    to: Option<Retained<UITextField>>,
    subject: Option<Retained<UITextField>>,
    /// What else is sent as text, by its name.
    arguments: Vec<(String, Retained<UITextField>)>,
    text: Retained<WritingField>,
}

pub(super) struct Open {
    id: String,
    desk: RefCell<Desk>,
    fields: OnceCell<Fields>,
    send: OnceCell<Retained<UIBarButtonItem>>,
    chooser: OnceCell<Retained<Chooser>>,
    drawn: RefCell<Option<(Look, bool)>>,
    /// What the server did not take, so it is not offered the same again and again.
    refused: RefCell<Option<DraftText>>,
}

pub(super) fn page(mtm: MainThreadMarker, at: &At, id: &str) -> Retained<ListController> {
    let kept = hub_link::with_written(mtm, |written| written.get(id).cloned()).flatten();
    let body = Open {
        id: id.to_owned(),
        desk: RefCell::new(Desk::with(kept)),
        fields: OnceCell::new(),
        send: OnceCell::new(),
        chooser: OnceCell::new(),
        drawn: RefCell::default(),
        refused: RefCell::default(),
    };
    let (page, list) = Page::open(mtm, t("Entwurf"), at, body);
    small_title(&list);
    let sender = page.clone();
    let send = screen::bar_item(
        mtm,
        t("Senden"),
        None,
        true,
        list.hold(move |list| ask_send(&sender, list)),
    );
    send.setEnabled(false);
    list.navigationItem().setRightBarButtonItem(Some(&send));
    let _ = page.body.send.set(send);
    list
}

impl Open {
    fn find(&self, drafts: &Drafts) -> Option<Draft> {
        drafts.drafts.iter().find(|draft| draft.id == self.id).cloned()
    }

    fn look(&self) -> Look {
        let desk = self.desk.borrow();
        desk.look(&desk.draft().map(|draft| written(draft.at).date).unwrap_or_default())
    }

    /// The user wrote something.
    fn edit(&self, change: impl FnOnce(&mut DraftText)) {
        self.desk.borrow_mut().edit(|editing| change(&mut editing.now));
        self.update(true);
    }

    fn update(&self, current: bool) {
        if let Some(send) = self.send.get() {
            send.setEnabled(current && self.desk.borrow().may_send());
        }
    }

    /// Puts what the draft says into the fields, but for one that says the same in other words.
    fn fill(&self, now: &DraftText, writes: bool) {
        let Some(fields) = self.fields.get() else { return };
        let put = |field: &UITextField, text: &str| {
            let typed = field.text().map(|text| text.to_string()).unwrap_or_default();
            if typed != text {
                field.setText(Some(&ns(text)));
            }
        };
        if let Some(to) = &fields.to {
            let typed = to.text().map(|text| text.to_string()).unwrap_or_default();
            if recipients(&typed) != now.to {
                put(to, &now.to.join(", "));
            }
            to.setEnabled(writes);
        }
        if let Some(subject) = &fields.subject {
            put(subject, now.subject.as_deref().unwrap_or_default());
            subject.setEnabled(writes);
        }
        for (name, field) in &fields.arguments {
            put(
                field,
                now.arguments.get(name).and_then(Value::as_str).unwrap_or_default(),
            );
            field.setEnabled(writes);
        }
        if fields.text.text().to_string() != now.text {
            fields.text.put(&now.text);
        }
        fields.text.setEditable(writes);
    }
}

impl Body for Open {
    type What = Drafts;

    fn asks(&self) -> Ask<Drafts> {
        Box::new(|asker| asker.read(&Call::Drafts {}))
    }

    fn takes(&self, drafts: &Drafts) {
        self.desk.borrow_mut().take(self.find(drafts));
    }

    fn stands(&self, _drafts: &Drafts) -> bool {
        self.update(true);
        self.drawn.borrow().as_ref() == Some(&(self.look(), true))
    }

    fn sections(&self, page: &Page<Open>, _drafts: &Drafts, list: &ListController) -> Vec<Section> {
        let (look, current) = (self.look(), page.is_current());
        let Some(shown) = self.desk.borrow().shown() else {
            return Vec::new();
        };
        self.drawn.replace(Some((look.clone(), current)));
        let mtm = list.mtm();
        if self.fields.get().is_none() {
            let _ = self.fields.set(fields(mtm, page, &shown));
        }
        self.fill(&DraftText::of(&shown), look.may_write);
        self.update(current);
        let mut sections = Vec::new();
        sections.extend(notices(page, &look, list));
        sections.push(head(mtm, self.fields.get(), &shown));
        if let Some(fields) = self.fields.get() {
            let marks: Vec<&str> = look.marks.clone();
            sections.push(Section {
                header: Some(t("Text des Entwurfs").to_owned()),
                footer: (!marks.is_empty()).then(|| marks.join("\n")),
                rows: vec![Row::holding(mtm, view_of(&fields.text))],
            });
        }
        sections.extend(attachments(page, &look, current, list));
        sections.extend(ways(page, &look, current, list));
        sections
    }

    fn nothing(&self) -> Nothing {
        let words = t("Er wurde verworfen, oder er ist die Antwort in einem Chat. Die liest und sendest du am Mac.");
        ("square.and.pencil", t("Entwurf nicht gefunden"), Some(words))
    }

    fn first(&self, page: &Page<Open>, list: &ListController) -> bool {
        let same = {
            let desk = self.desk.borrow();
            let now = desk.editing().map(|editing| &editing.now);
            now.is_some() && now == self.refused.borrow().as_ref()
        };
        page.is_current() && !same && drive(page, list)
    }

    /// Keeps what is not on the server yet and brings it there although the page may go.
    fn left(&self, page: &Page<Open>, list: &ListController) {
        let mtm = list.mtm();
        let kept = self.desk.borrow().to_keep();
        hub_link::with_written(mtm, |written| match kept {
            Some(editing) => written.insert(self.id.clone(), editing),
            None => written.remove(&self.id),
        });
        if !page.is_current() || page.is_busy() {
            return;
        }
        let Ok(Some(step)) = self.desk.borrow_mut().next() else {
            return;
        };
        let (call, page) = (step.call().clone(), page.clone());
        pages::alter(
            mtm,
            &page.at.prefix.clone(),
            move |asker| asker.change(&call),
            move |mtm, done| {
                settled(&page, &step, done.as_ref().map(|drafts| page.body.find(drafts)));
                if done.is_ok() {
                    hub_link::with_written(mtm, |written| written.remove(&page.body.id));
                }
            },
        );
    }
}

fn view_of(view: &UIView) -> Retained<UIView> {
    objc2::Message::retain(view)
}

fn settled(page: &Page<Open>, step: &Step, done: Result<Option<Draft>, &Failure>) {
    let mut desk = page.body.desk.borrow_mut();
    match done {
        Ok(found) => desk.done(step, found),
        Err(why) => {
            if matches!(why, Failure::Refused(_)) {
                page.body
                    .refused
                    .replace(desk.editing().map(|editing| editing.now.clone()));
            }
            desk.failed(step, matches!(why, Failure::Refused(_)));
        }
    }
}

/// Brings the next step to the server: what the user changed, then the sending they agreed to. Whether there was one.
fn drive(page: &Page<Open>, list: &ListController) -> bool {
    let next = page.body.desk.borrow_mut().next();
    let step = match next {
        Ok(Some(step)) => step,
        Ok(None) => return false,
        Err(why) => {
            tell(list, t("Nicht gesendet"), why.words());
            page.show(list);
            return true;
        }
    };
    let call = step.call().clone();
    page.alter(
        list,
        move |asker| asker.change(&call),
        move |page, list, done| {
            let found = page.with(|drafts| page.body.find(drafts)).flatten();
            settled(page, &step, done.map(|()| found));
            if done.is_ok() {
                drive(page, list);
            }
        },
    );
    true
}

fn ask_send(page: &Page<Open>, list: &ListController) {
    let Some(shown) = page.body.desk.borrow().shown() else {
        return;
    };
    let (title, words) = question(&shown);
    let page = page.clone();
    let go = list.hold(move |list| {
        page.body.refused.replace(None);
        page.body.desk.borrow_mut().agree();
        drive(&page, list);
        page.show(list);
    });
    screen::confirm(list, &title, &words, t("Senden"), false, go);
}

fn fields(mtm: MainThreadMarker, page: &Page<Open>, draft: &Draft) -> Fields {
    // The page owns the fields, so they know it weakly.
    let body = |change: fn(&mut DraftText, String)| {
        let page = page.weak();
        move |typed: String| {
            if let Some(page) = page.load() {
                page.body.edit(|text| change(text, typed));
            }
        }
    };
    let words = draft.arguments.iter().filter(|(_, value)| value.is_string());
    let arguments = words.map(|(name, value)| {
        let (page, key) = (page.weak(), name.clone());
        let changed = move |typed: String| {
            if let Some(page) = page.load() {
                page.body.edit(|text| {
                    text.arguments.insert(key.clone(), Value::String(typed));
                });
            }
        };
        let text = value.as_str().unwrap_or_default();
        (name.clone(), inputs::line(mtm, name, text, Kind::Words, changed))
    });
    Fields {
        to: has_to(draft).then(|| {
            let changed = body(|text, typed| text.to = recipients(&typed));
            inputs::line(mtm, t("An:"), &draft.to.join(", "), Kind::Addresses, changed)
        }),
        subject: draft.subject.as_ref().map(|subject| {
            let changed = body(|text, typed| text.subject = Some(typed));
            inputs::line(mtm, subject_title(draft), subject, Kind::Words, changed)
        }),
        arguments: arguments.collect(),
        text: inputs::long_text(
            mtm,
            t("Text des Entwurfs"),
            &draft.text,
            body(|text, typed| text.text = typed),
        ),
    }
}

/// How the draft stands, and the choice between two versions of it.
fn notices(page: &Page<Open>, look: &Look, list: &ListController) -> Option<Section> {
    let mtm = list.mtm();
    let mut rows = Vec::new();
    if let Some(notice) = &look.notice {
        let tint = if notice.fails {
            UIColor::systemRedColor()
        } else {
            UIColor::secondaryLabelColor()
        };
        rows.push(Row::plain(entry(mtm, (notice.symbol, &tint), &notice.text, "")));
    }
    if look.gone {
        let words = t("Dieser Entwurf wurde an anderer Stelle verworfen. Der Text steht nur noch hier.");
        rows.push(Row::plain(entry(
            mtm,
            ("trash", &UIColor::secondaryLabelColor()),
            words,
            "",
        )));
    }
    if look.outrun {
        let words = t("Dieser Entwurf wurde an anderer Stelle geändert, während du hier geschrieben hast.");
        let sign = ("arrow.triangle.branch", &*UIColor::systemOrangeColor());
        rows.push(Row::plain(entry(mtm, sign, words, "")));
        for (title, mine) in [(t("Meine Fassung behalten"), true), (t("Andere Fassung zeigen"), false)] {
            let page = page.clone();
            rows.push(Row::tapped(deed(mtm, title, false), move |list| {
                page.body.desk.borrow_mut().settle(mine);
                page.show(list);
            }));
        }
    }
    (!rows.is_empty()).then(|| Section {
        rows,
        ..Section::default()
    })
}

/// Where the draft goes, with the fields of a line.
fn head(mtm: MainThreadMarker, fields: Option<&Fields>, draft: &Draft) -> Section {
    let mut rows: Vec<Row> = (facts(draft).iter())
        .map(|(name, value)| fact(mtm, name, value))
        .collect();
    if let Some(fields) = fields {
        let mut put = |name: &str, field: &UITextField| {
            rows.push(Row::holding(mtm, inputs::labelled(mtm, name, field, true)));
        };
        if let Some(to) = &fields.to {
            put(t("An:"), to);
        }
        if let Some(subject) = &fields.subject {
            put(subject_title(draft), subject);
        }
        for (name, field) in &fields.arguments {
            put(name, field);
        }
    }
    Section {
        rows,
        ..Section::default()
    }
}

/// A row that says `value` of `name`.
pub(super) fn fact(mtm: MainThreadMarker, name: &str, value: &str) -> Row {
    let content = UIListContentConfiguration::valueCellConfiguration(mtm);
    content.setText(Some(&ns(name)));
    content.setSecondaryText(Some(&ns(value)));
    content.secondaryTextProperties().setNumberOfLines(0);
    Row::plain(content)
}

fn attachments(page: &Page<Open>, look: &Look, current: bool, list: &ListController) -> Option<Section> {
    let mtm = list.mtm();
    if look.files.is_empty() && !look.takes_files {
        return None;
    }
    let changes = look.takes_files && current && !page.is_busy();
    let mut rows = Vec::new();
    for (id, name, bytes) in &look.files {
        let content = entry(mtm, ("paperclip", &UIColor::tintColor()), name, &size(*bytes));
        let what = Attachment {
            draft: page.body.id.clone(),
            attachment: id.clone(),
        };
        let (at, title) = (page.at.clone(), name.clone());
        let mut row = Row::opening(content, move |list| {
            Some(files::preview(list.mtm(), &at, &title, what.clone()))
        });
        if changes {
            let (page, id) = (page.clone(), id.clone());
            let gone = list.hold(move |list| {
                use_draft(&page, list, DraftDeed::Detach { attachment: id.clone() });
            });
            let red = UIColor::systemRedColor();
            row.swipes = vec![screen::swipe(mtm, t("Entfernen"), "trash", &red, gone)];
        }
        rows.push(row);
    }
    if changes {
        for (place, title, _) in files::From::offered(mtm) {
            let title = match place {
                files::From::Camera => title,
                files::From::Photos => t("Foto anhängen"),
                files::From::Files => t("Datei anhängen"),
            };
            let page = page.clone();
            rows.push(Row::tapped(deed(mtm, title, false), move |list| {
                choose(&page, list, place)
            }));
        }
    }
    Some(Section {
        header: Some(t("Anhänge").to_owned()),
        rows,
        ..Section::default()
    })
}

fn choose(page: &Page<Open>, list: &ListController, place: files::From) {
    let chooser = page.body.chooser.get_or_init(|| {
        let (page, weak) = (page.weak(), Weak::from(list));
        Chooser::new(list.mtm(), move |file| {
            if let (Some(page), Some(list)) = (page.load(), weak.load()) {
                attach(&page, &list, file);
            }
        })
    });
    chooser.present(list, place, 1);
}

fn attach(page: &Page<Open>, list: &ListController, file: Result<files::Chosen, Unattached>) {
    let file = match file {
        Ok(file) => file,
        Err(why) => return tell(list, t("Nicht angehängt"), &why.words()),
    };
    let taken: u64 = page.body.look().files.iter().map(|(_, _, bytes)| bytes).sum();
    if taken + file.bytes > MOST_BYTES {
        return tell(list, t("Nicht angehängt"), &Unattached::TooLarge.words());
    }
    let (name, content) = (file.name, file.content);
    use_draft(page, list, DraftDeed::Attach { name, content });
}

fn use_draft(page: &Page<Open>, list: &ListController, what: DraftDeed) {
    let call = page.body.desk.borrow().deed(what);
    if let Some(call) = call {
        page.alter(list, move |asker| asker.change(&call), |_, _, _| {});
    }
}

/// What else the user can do with the draft.
fn ways(page: &Page<Open>, look: &Look, current: bool, list: &ListController) -> Option<Section> {
    let mtm = list.mtm();
    let mut rows = Vec::new();
    if look.copies {
        let page = page.clone();
        rows.push(Row::tapped(deed(mtm, t("Text kopieren"), false), move |_| {
            let text = page
                .body
                .desk
                .borrow()
                .shown()
                .map(|draft| draft.text)
                .unwrap_or_default();
            // SAFETY: the pasteboard is used on the main thread, where a tap arrives.
            unsafe { UIPasteboard::generalPasteboard().setString(Some(&ns(&text))) };
        }));
    }
    if look.discards && current {
        let page = page.clone();
        rows.push(Row::tapped(deed(mtm, t("Verwerfen"), true), move |list| {
            discard(&page, list)
        }));
    }
    (!rows.is_empty()).then(|| Section {
        rows,
        ..Section::default()
    })
}

fn discard(page: &Page<Open>, list: &ListController) {
    let page = page.clone();
    let asks = page.body.desk.borrow().draft().is_none_or(asks_before_discard);
    let go = list.hold(move |list| {
        let call = page.body.desk.borrow().deed(DraftDeed::Discard {});
        let Some(call) = call else { return };
        page.alter(
            list,
            move |asker| asker.change(&call),
            |_, list, done| {
                if let (Ok(()), Some(navigation)) = (done, list.navigationController()) {
                    navigation.popViewControllerAnimated(true);
                }
            },
        );
    });
    if asks {
        ask_discard(list, go);
    } else {
        go();
    }
}
