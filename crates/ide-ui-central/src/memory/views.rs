//! What the sheet shows: the instructions and the notes, or what a search of the conversation found.

use ide_central::model::memory::{Found, Piece, origin};
use ide_central::wire::{Entries, Memory, Version};
use ide_ui_common::util::{ns, set_label};
use ide_ui_common::{build, paint, style};
use ide_ui_settings::form;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSAccessibility, NSAutoresizingMaskOptions, NSBorderType, NSScrollView, NSTextView, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::{MemorySheet, Part, Shown};
use crate::written::written;

type Views = Vec<Retained<NSView>>;

/// The height of the field for a text that is changed.
const EDITOR: f64 = 130.0;

pub(super) fn of(sheet: &MemorySheet, shown: &Shown) -> Views {
    let mtm = sheet.mtm();
    let mut views = Vec::new();
    if let Some(why) = &shown.problem {
        let problem = form::problem(mtm);
        problem.setStringValue(&ns(why));
        problem.setHidden(false);
        views.push(problem.into_super().into_super());
    }
    match shown.part {
        Part::Notes => match &shown.memory {
            Some(memory) => views.extend(notes(sheet, shown, memory)),
            None if shown.problem.is_none() => views.push(form::note(mtm, t("Das Gedächtnis wird gelesen …"))),
            None => {}
        },
        Part::History => views.extend(history(mtm, shown)),
    }
    views
}

fn notes(sheet: &MemorySheet, shown: &Shown, memory: &Memory) -> Views {
    let mtm = sheet.mtm();
    let searches = !shown.search.trim().is_empty();
    let mut views = Vec::new();
    if !searches {
        views.push(form::heading(mtm, t("Anweisungen")));
        views.push(form::note(
            mtm,
            t("Gelten in jedem Gespräch der Zentrale. Sie schreibt hier nie selbst."),
        ));
        views.push(instructions(sheet, shown, &memory.instructions));
    }
    let entry = |place: usize| {
        let note = memory.notes.get(place)?;
        let piece = Piece::Note(note.id.clone());
        let below = origin(note, &written(note.at).day);
        let ways: &[(&str, Sel)] = if note.proposed {
            &[
                (t("Löschen …"), sel!(ideMemoryDelete:)),
                (t("Bearbeiten"), sel!(ideMemoryEdit:)),
                (t("Übernehmen"), sel!(ideMemoryAccept:)),
            ]
        } else {
            &[
                (t("Löschen …"), sel!(ideMemoryDelete:)),
                (t("Frühere Fassungen"), sel!(ideMemoryEarlier:)),
                (t("Bearbeiten"), sel!(ideMemoryEdit:)),
            ]
        };
        Some(boxed(sheet, shown, &piece, (&note.text, &below), (ways, place)))
    };
    let of = |proposed: bool| {
        let places = memory.notes.iter().enumerate();
        places
            .filter(move |(_, note)| note.proposed == proposed)
            .map(|(place, _)| place)
    };
    let mut proposed = of(true).filter_map(entry).peekable();
    if proposed.peek().is_some() {
        views.push(form::heading(mtm, t("Vorgeschlagene Notizen")));
        views.push(form::note(
            mtm,
            t("Sie entstanden, während Texte von Dritten im Gespräch waren, und gelten erst, wenn du sie übernimmst."),
        ));
        views.extend(proposed);
    }
    views.push(form::heading(mtm, t("Notizen")));
    if shown.edits == Some(Piece::New) {
        views.push(boxed(sheet, shown, &Piece::New, ("", ""), (&[], 0)));
    }
    let before = views.len();
    views.extend(of(false).filter_map(entry));
    if views.len() == before && shown.edits != Some(Piece::New) {
        let none = if searches {
            t("Keine Notiz enthält diesen Text.")
        } else {
            t(
                "Noch keine Notizen. Die Zentrale merkt sich, worum du sie bittest, und du kannst selbst welche schreiben.",
            )
        };
        views.push(form::note(mtm, none));
    }
    if shown.edits != Some(Piece::New) {
        let new = build::push_button(mtm, t("Neue Notiz"), sheet, sel!(ideMemoryNew:));
        views.push(form::line(mtm, &[&new]));
    }
    views
}

fn instructions(sheet: &MemorySheet, shown: &Shown, text: &str) -> Retained<NSView> {
    let ways: &[(&str, Sel)] = &[
        (t("Frühere Fassungen"), sel!(ideMemoryEarlierInstructions:)),
        (t("Bearbeiten"), sel!(ideMemoryEditInstructions:)),
    ];
    let below = if text.is_empty() {
        t("Noch keine Anweisungen.")
    } else {
        ""
    };
    boxed(sheet, shown, &Piece::Instructions, (text, below), (ways, 0))
}

/// `piece` in a box of its own: its text and the line `below` it, or the field while it is changed, and its buttons.
fn boxed(
    sheet: &MemorySheet,
    shown: &Shown,
    piece: &Piece,
    (text, below): (&str, &str),
    (ways, tag): (&[(&str, Sel)], usize),
) -> Retained<NSView> {
    let mtm = sheet.mtm();
    let column = column(mtm);
    let edits = shown.edits.as_ref() == Some(piece);
    if edits {
        let editor = sheet.editor(text);
        build::add_full_width(&column, &scrolled(&editor));
    } else if !text.is_empty() {
        build::add_full_width(&column, &words(mtm, text));
    }
    if !below.is_empty() && !edits {
        build::add_full_width(&column, &form::note_field(mtm, below, form::TEXT));
    }
    let editing: [(&str, Sel); 2] = [
        (t("Abbrechen"), sel!(ideMemoryGiveUp:)),
        (t("Sichern"), sel!(ideMemorySave:)),
    ];
    let row = build::row(mtm, 8.0, &[&build::spacer(mtm)]);
    for (title, action) in if edits { &editing } else { ways } {
        let button = build::small_button(mtm, title, sheet, *action);
        button.setTag(tag.cast_signed());
        let about: String = text.chars().take(60).collect();
        if !about.is_empty() {
            set_label(&button, Some(&tf("{}: {}", &[title, &about])));
        }
        row.addArrangedSubview(&button);
    }
    build::add_full_width(&column, &row);
    if let Some((_, versions)) = shown.earlier.as_ref().filter(|(open, _)| open == piece) {
        earlier(sheet, &column, versions);
    }
    padded(mtm, &column)
}

fn column(mtm: MainThreadMarker) -> Retained<objc2_app_kit::NSStackView> {
    build::column(mtm, 6.0, &[])
}

/// `column` in the box of a group, as far from its edges as the rows of one.
fn padded(mtm: MainThreadMarker, column: &NSView) -> Retained<NSView> {
    let holder = NSView::new(mtm);
    holder.addSubview(column);
    ide_ui_common::util::auto_layout(&[column]);
    let (across, above) = (form::PADDING, form::INSET);
    ide_ui_common::util::activate([
        (column.topAnchor()).constraintEqualToAnchor_constant(&holder.topAnchor(), above),
        (column.leadingAnchor()).constraintEqualToAnchor_constant(&holder.leadingAnchor(), across),
        (column.trailingAnchor()).constraintEqualToAnchor_constant(&holder.trailingAnchor(), -across),
        (column.bottomAnchor()).constraintEqualToAnchor_constant(&holder.bottomAnchor(), -above),
    ]);
    form::boxed(mtm, &holder).into_super()
}

fn words(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    let words = build::wrapping(mtm, text);
    words.setPreferredMaxLayoutWidth(form::TEXT);
    words.setSelectable(true);
    words.into_super().into_super()
}

/// What stood there before, each with the button that brings it back.
fn earlier(sheet: &MemorySheet, column: &objc2_app_kit::NSStackView, versions: &[Version]) {
    let mtm = sheet.mtm();
    build::add_full_width(column, &build::line(mtm));
    if versions.is_empty() {
        let none = t("Keine früheren Fassungen in den letzten 30 Tagen.");
        build::add_full_width(column, &form::note_field(mtm, none, form::TEXT));
    }
    for (place, version) in versions.iter().enumerate() {
        let until = tf("Bis {}", &[&written(version.until).date]);
        let caption = form::note_field(mtm, &until, form::CONTROLS);
        let restore = build::small_button(mtm, t("Wiederherstellen"), sheet, sel!(ideMemoryRestore:));
        restore.setTag(place.cast_signed());
        set_label(&restore, Some(&tf("{}: {}", &[t("Wiederherstellen"), &until])));
        build::add_full_width(
            column,
            &build::row(mtm, 8.0, &[&caption, &build::spacer(mtm), &restore]),
        );
        build::add_full_width(column, &words(mtm, &version.text));
    }
}

fn history(mtm: MainThreadMarker, shown: &Shown) -> Views {
    let Some(Entries { entries, earlier }) = &shown.found else {
        let asks = t("Gib oben ein, wonach du im ganzen Gespräch mit der Zentrale suchst.");
        return vec![form::note(mtm, asks)];
    };
    let mut views: Views = (entries.iter())
        .filter_map(|entry| Some((Found::of(entry, &shown.search)?, written(entry.at))))
        .map(|(found, at)| {
            let column = column(mtm);
            let who = tf("{}, {}", &[&found.who, &at.date]);
            build::add_full_width(&column, &form::note_field(mtm, &who, form::TEXT));
            build::add_full_width(&column, &words(mtm, &found.text));
            padded(mtm, &column)
        })
        .collect();
    if views.is_empty() {
        views.push(form::note(mtm, t("Im Verlauf steht nichts davon.")));
    }
    if *earlier {
        views.push(form::note(
            mtm,
            t("Es gibt weitere Treffer. Suche genauer, um sie zu sehen."),
        ));
    }
    views
}

/// A plain text to change.
pub(crate) fn text_view(mtm: MainThreadMarker, text: &str) -> Retained<NSTextView> {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(form::TEXT, EDITOR));
    let view = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    view.setMinSize(NSSize::new(0.0, EDITOR));
    view.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
    view.setVerticallyResizable(true);
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    view.setRichText(false);
    view.setAllowsUndo(true);
    view.setTextContainerInset(NSSize::new(4.0, 6.0));
    ide_ui_common::ui_size::set_text_font(&view, &style::body());
    view.setTextColor(Some(&paint::text()));
    view.setString(&ns(text));
    view.setAccessibilityLabel(Some(&ns(t("Inhalt"))));
    view
}

pub(crate) fn scrolled(view: &NSTextView) -> Retained<NSView> {
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(view.mtm()), view.frame());
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setDocumentView(Some(view));
    build::fixed_height(&scroll, EDITOR);
    scroll.into_super()
}
