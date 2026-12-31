//! What the central agent remembers: the user's instructions, its notes and those it only proposes (docs/phase-43.md,
//! E627).

use ide_central::model::memory::origin;
use ide_central::wire::{Call, Memory, Note, Versions};
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIBarButtonItem, UIBarButtonSystemItem, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIColor, UILayoutConstraintAxis, UIStackViewAlignment, UIStackViewDistribution,
};
use splat_i18n::{t, tf};

use super::page::{Ask, At, Body, Nothing, Page, entry, small_title};
use super::search::Seeker;
use super::written;
use crate::appearance::ns;
use crate::hub_model::pages::Area;
use crate::list::{ListController, Row, Section};
use crate::message_text::message;
use crate::view_kit::{Text, label, stack};
use crate::{screen, ui_helpers, write_sheet};

struct All {
    seeker: std::cell::OnceCell<Retained<Seeker>>,
}

pub(super) fn page(mtm: MainThreadMarker, at: &At) -> Retained<ListController> {
    let body = All {
        seeker: std::cell::OnceCell::new(),
    };
    let (page, list) = Page::open(mtm, Area::Memory.title(), at, body);
    let (weak, shown) = (page.weak(), Weak::from(&*list));
    let seeker = Seeker::new(mtm, move |_| {
        if let (Some(page), Some(list)) = (weak.load(), shown.load()) {
            page.show(&list);
        }
    });
    seeker.show(&list, t("Notizen durchsuchen"));
    let _ = page.body.seeker.set(seeker);
    let add = ui_helpers::action(&*list, move |list: &ListController| write(&page, list, None));
    let add = UIBarButtonItem::initWithBarButtonSystemItem_primaryAction(
        UIBarButtonItem::alloc(mtm),
        UIBarButtonSystemItem::Add,
        Some(&add),
    );
    add.setAccessibilityLabel(Some(&ns(t("Neue Notiz"))), mtm);
    list.navigationItem().setRightBarButtonItem(Some(&add));
    list
}

impl Body for All {
    type What = Memory;

    fn asks(&self) -> Ask<Memory> {
        let call = Call::Memory { search: String::new() };
        Box::new(move |asker| asker.read(&call))
    }

    fn sections(&self, page: &Page<All>, memory: &Memory, list: &ListController) -> Vec<Section> {
        let mtm = list.mtm();
        let sought = self
            .seeker
            .get()
            .map(|seeker| seeker.sought().to_lowercase())
            .unwrap_or_default();
        let fits = |note: &&Note| sought.is_empty() || note.text.to_lowercase().contains(&sought);
        let (proposed, notes): (Vec<_>, Vec<_>) = memory.notes.iter().filter(fits).partition(|note| note.proposed);
        let mut sections = Vec::new();
        if !proposed.is_empty() {
            let words = t(
                "Sie entstanden, während Texte von Dritten im Gespräch waren, und gelten erst, wenn du sie übernimmst.",
            );
            sections.push(Section {
                header: Some(t("Vorgeschlagene Notizen").to_owned()),
                footer: Some(words.to_owned()),
                rows: proposed.into_iter().map(|note| proposal(page, note, list)).collect(),
            });
        }
        if sought.is_empty() {
            sections.push(instructions(page, memory, list));
        }
        let mut rows: Vec<Row> = notes.into_iter().map(|note| note_row(page, note, list)).collect();
        if rows.is_empty() {
            let words = if sought.is_empty() {
                t("Noch keine. Bitte die Zentrale, sich etwas zu merken, oder schreib selbst eine Notiz.")
            } else {
                t("Keine Notiz enthält diesen Text.")
            };
            rows.push(Row::plain(entry(mtm, ("", &UIColor::secondaryLabelColor()), words, "")));
        }
        sections.push(Section {
            header: Some(t("Notizen").to_owned()),
            footer: Some(t("Alles auf einmal exportierst du am Mac.").to_owned()),
            rows,
        });
        sections
    }

    fn nothing(&self) -> Nothing {
        ("brain", Area::Memory.title(), None)
    }
}

fn instructions(page: &Page<All>, memory: &Memory, list: &ListController) -> Section {
    let mtm = list.mtm();
    let empty = memory.instructions.trim().is_empty();
    let text = if empty {
        t("Noch keine Anweisungen.")
    } else {
        memory.instructions.trim()
    };
    let content = entry(mtm, ("person.text.rectangle", &UIColor::tintColor()), text, "");
    let (to, kept) = (page.clone(), memory.instructions.clone());
    let change = move |list: &ListController| {
        let to = to.clone();
        let weak = Weak::from(list);
        let texts = (
            t("Anweisungen"),
            t("Gelten in jedem Gespräch der Zentrale. Sie schreibt hier nie selbst."),
            t("Sichern"),
        );
        write_sheet::present_draft(list, texts, &kept, move |text| {
            if let Some(list) = weak.load() {
                has(&to, &list, Call::SetInstructions { text });
            }
        });
    };
    let mut row = Row {
        opens: true,
        ..Row::tapped(content, change)
    };
    if !empty && page.is_current() {
        let to = page.clone();
        let clear = list.hold(move |list| {
            let to = to.clone();
            let go = list.hold(move |list| {
                has(&to, list, Call::SetInstructions { text: String::new() });
            });
            let words = t("30 Tage lang lassen sie sich unter „Frühere Fassungen“ wiederherstellen.");
            screen::confirm(list, t("Die Anweisungen löschen?"), words, t("Löschen"), true, go);
        });
        row.menu = vec![
            earlier(page, None, list),
            screen::destructive(mtm, t("Löschen"), "trash", clear),
        ];
    }
    let mut rows = vec![row];
    let at = page.clone();
    rows.push(Row::opening(
        entry(mtm, ("", &UIColor::labelColor()), t("Frühere Fassungen"), ""),
        move |list| Some(versions(list, &at, None)),
    ));
    Section {
        header: Some(t("Anweisungen").to_owned()),
        footer: Some(t("Gelten in jedem Gespräch der Zentrale. Sie schreibt hier nie selbst.").to_owned()),
        rows,
    }
}

fn has(page: &Page<All>, list: &ListController, call: Call) {
    page.alter(list, move |asker| asker.change(&call), |_, _, _| {});
}

/// Lets the user write `note` anew, or a new one without it.
fn write(page: &Page<All>, list: &ListController, note: Option<&Note>) {
    let (to, id, weak) = (page.clone(), note.map(|note| note.id.clone()), Weak::from(list));
    let title = if note.is_some() { t("Notiz") } else { t("Neue Notiz") };
    let texts = (title, t("Die Zentrale kennt sie in jedem Gespräch."), t("Sichern"));
    write_sheet::present_draft(list, texts, note.map_or("", |note| &note.text), move |text| {
        if let Some(list) = weak.load() {
            has(&to, &list, Call::SaveNote { note: id, text });
        }
    });
}

fn note_row(page: &Page<All>, note: &Note, list: &ListController) -> Row {
    let mtm = list.mtm();
    let content = entry(
        mtm,
        ("note.text", &UIColor::secondaryLabelColor()),
        &note.text,
        &origin(note, &written(note.at).day),
    );
    let (to, known) = (page.clone(), note.clone());
    let mut row = Row {
        opens: true,
        ..Row::tapped(content, move |list| write(&to, list, Some(&known)))
    };
    row.menu = vec![earlier(page, Some(note.id.clone()), list)];
    if page.is_current() {
        let drop = || {
            let (to, id) = (page.clone(), note.id.clone());
            list.hold(move |list| delete(&to, list, &id))
        };
        row.swipes = vec![screen::swipe(
            mtm,
            t("Löschen"),
            "trash",
            &UIColor::systemRedColor(),
            drop(),
        )];
        row.menu.push(screen::destructive(mtm, t("Löschen"), "trash", drop()));
    }
    row
}

fn delete(page: &Page<All>, list: &ListController, id: &str) {
    let (to, note) = (page.clone(), id.to_owned());
    let go = list.hold(move |list| has(&to, list, Call::DeleteNote { note: note.clone() }));
    let words = t("Sie wird mit ihren früheren Fassungen gelöscht. Das lässt sich nicht widerrufen.");
    screen::confirm(list, t("Diese Notiz löschen?"), words, t("Löschen"), true, go);
}

/// A note the agent proposes, with the two buttons that decide on it.
fn proposal(page: &Page<All>, note: &Note, list: &ListController) -> Row {
    let mtm = list.mtm();
    let text = message(mtm, &note.text, Text::Body, &UIColor::labelColor());
    let whose = origin(note, &written(note.at).day);
    let whose = label(mtm, &whose, &Text::Footnote.font(), &UIColor::secondaryLabelColor(), 0);
    let can = page.is_current() && !page.is_busy();
    let button = |title: &str, filled: bool, call: Call| {
        let config = if filled {
            UIButtonConfiguration::filledButtonConfiguration(mtm)
        } else {
            UIButtonConfiguration::grayButtonConfiguration(mtm)
        };
        config.setTitle(Some(&ns(title)));
        config.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
        let to = page.clone();
        let tapped = ui_helpers::action(list, move |list: &ListController| has(&to, list, call.clone()));
        let button = UIButton::buttonWithConfiguration_primaryAction(&config, Some(&tapped));
        button.setEnabled(can);
        button.setAccessibilityLabel(Some(&ns(&format!("{title}, {}", note.text))), mtm);
        crate::view_kit::activate(&[button.heightAnchor().constraintGreaterThanOrEqualToConstant(44.0)]);
        button
    };
    let id = || note.id.clone();
    let drop = button(t("Verwerfen"), false, Call::DeleteNote { note: id() });
    let take = button(t("Übernehmen"), true, Call::AcceptNote { note: id() });
    let across = UILayoutConstraintAxis::Horizontal;
    let buttons = stack(mtm, &[&drop, &take], across, 8.0, UIStackViewAlignment::Fill);
    buttons.setDistribution(UIStackViewDistribution::FillEqually);
    let down = UILayoutConstraintAxis::Vertical;
    let all = stack(mtm, &[&text, &whose, &buttons], down, 8.0, UIStackViewAlignment::Fill);
    Row::holding(mtm, all.into_super())
}

fn earlier(page: &Page<All>, note: Option<String>, list: &ListController) -> Retained<objc2_ui_kit::UIAction> {
    let to = page.clone();
    let open = list.hold(move |list| list.push(&versions(list, &to, note.clone()), true));
    screen::action(list.mtm(), t("Frühere Fassungen"), Some("clock.arrow.circlepath"), open)
}

/// What a note said before, or the instructions without one.
struct Before {
    note: Option<String>,
    memory: Page<All>,
}

fn versions(list: &ListController, page: &Page<All>, note: Option<String>) -> Retained<objc2_ui_kit::UIViewController> {
    let body = Before {
        note,
        memory: page.clone(),
    };
    let (_, list) = Page::open(list.mtm(), t("Frühere Fassungen"), &page.at, body);
    small_title(&list);
    Retained::into_super(Retained::into_super(list))
}

impl Body for Before {
    type What = Versions;
    const FOLLOWS: bool = false;

    fn asks(&self) -> Ask<Versions> {
        let call = Call::EarlierVersions {
            note: self.note.clone(),
        };
        Box::new(move |asker| asker.read(&call))
    }

    fn sections(&self, page: &Page<Before>, found: &Versions, list: &ListController) -> Vec<Section> {
        let rows = found.versions.iter().map(|version| {
            let until = tf("Bis {}", &[&written(version.until).date]);
            let words = if version.text.trim().is_empty() {
                t("Leer")
            } else {
                &version.text
            };
            let content = entry(list.mtm(), ("", &UIColor::labelColor()), words, &until);
            let (page, text) = (page.clone(), version.text.clone());
            Row::tapped(content, move |list| back(&page, list, &text))
        });
        let rows: Vec<Row> = rows.collect();
        if rows.is_empty() {
            return Vec::new();
        }
        vec![Section {
            footer: Some(t("Tippe auf eine Fassung, um sie wiederherzustellen.").to_owned()),
            rows,
            ..Section::default()
        }]
    }

    fn nothing(&self) -> Nothing {
        let words = t("Keine früheren Fassungen in den letzten 30 Tagen.");
        ("clock.arrow.circlepath", words, None)
    }
}

/// Puts `text` in place of what the note or the instructions say now.
fn back(page: &Page<Before>, list: &ListController, text: &str) {
    let (page, text) = (page.clone(), text.to_owned());
    let words = if text.trim().is_empty() {
        t("Leer").to_owned()
    } else {
        text.clone()
    };
    let go = list.hold(move |list| {
        let text = text.clone();
        let call = match &page.body.note {
            Some(note) => Call::SaveNote {
                note: Some(note.clone()),
                text,
            },
            None => Call::SetInstructions { text },
        };
        let memory = &page.body.memory;
        memory.alter(list, move |asker| asker.change(&call), |_, _, _| {});
        if let Some(navigation) = list.navigationController() {
            navigation.popViewControllerAnimated(true);
        }
    });
    screen::confirm(
        list,
        t("Diese Fassung wiederherstellen?"),
        &words,
        t("Wiederherstellen"),
        false,
        go,
    );
}
