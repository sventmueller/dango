//! The control of an argument in the sheet of a source or a step, and what the user put into it.

use ide_ui_common::build;
use ide_ui_common::style::{self, space};
use ide_ui_common::ui_size;
use ide_ui_common::util::{fixed_size, item, ns, set_action, set_label};
use ide_ui_settings::form::sheet::ENTRY;
use ide_ui_settings::form::{self as page};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSBorderType, NSPopUpButton, NSScrollView, NSTextField, NSTextView, NSTokenField, NSView,
    NSWritingDirection,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::arguments::{Argument, Shape, Typed, plain};
use crate::services::Use;

/// How much of a service's description shows; its tool tip has all.
const DESCRIPTION: usize = 240;
/// How high the field of a statement is.
const STATEMENT: f64 = 96.0;

/// The control of an argument.
pub(super) enum Control {
    Field(Retained<NSTextField>),
    /// The menu of a choice, whose first entry fixes nothing.
    Menu(Retained<NSPopUpButton>),
    Entries(Retained<NSTokenField>),
    /// A text over several lines and the view it scrolls in.
    Statement(Retained<NSTextView>, Retained<NSScrollView>),
}

impl Control {
    pub(super) fn typed(&self) -> Typed {
        match self {
            Control::Field(field) => Typed::Text(field.stringValue().to_string()),
            Control::Entries(field) => Typed::Entries(page::entries(field)),
            Control::Statement(text, _) => Typed::Text(text.string().to_string()),
            Control::Menu(menu) => Typed::Picked(usize::try_from(menu.indexOfSelectedItem() - 1).ok()),
        }
    }

    pub(super) fn view(&self) -> &NSView {
        match self {
            Control::Field(field) => field,
            Control::Menu(menu) => menu,
            Control::Entries(field) => field,
            Control::Statement(_, scroll) => scroll,
        }
    }

    /// What the user types into.
    pub(super) fn focus(&self) -> &NSView {
        match self {
            Control::Statement(text, _) => text,
            _ => self.view(),
        }
    }

    fn name(&self, name: &str) {
        match self {
            Control::Field(field) => set_label(field, Some(name)),
            Control::Menu(menu) => set_label(menu, Some(name)),
            Control::Entries(field) => set_label(field, Some(name)),
            Control::Statement(text, _) => text.setAccessibilityLabel(Some(&ns(name))),
        }
    }
}

/// A field for `words`, a statement over several lines.
fn statement_field(mtm: MainThreadMarker, words: &str) -> Control {
    let frame = NSRect::new(NSPoint::ZERO, NSSize::new(ENTRY, STATEMENT));
    let text = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    text.setRichText(false);
    text.setAllowsUndo(true);
    text.setAutomaticQuoteSubstitutionEnabled(false);
    text.setAutomaticDashSubstitutionEnabled(false);
    text.setAutomaticTextReplacementEnabled(false);
    text.setAutomaticSpellingCorrectionEnabled(false);
    text.setContinuousSpellCheckingEnabled(false);
    ui_size::set_text_font(&text, &style::mono(style::CODE));
    // SQL reads from left to right in every language.
    text.setBaseWritingDirection(NSWritingDirection::LeftToRight);
    text.setString(&ns(words));
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setDocumentView(Some(&text));
    fixed_size(&scroll, ENTRY, STATEMENT);
    Control::Statement(text, scroll)
}

/// The start of a service's description.
pub(super) fn start(about: &str) -> String {
    match about.char_indices().nth(DESCRIPTION) {
        Some((end, _)) => format!("{} …", about.get(..end).unwrap_or_default().trim_end()),
        None => about.to_owned(),
    }
}

/// The control of `argument`, `needed` where the action does not go without it, and the text under it.
///
/// `resized` goes to `target` once entries were typed, as their field may be higher then.
pub(super) fn control(
    (target, resized): (&AnyObject, Sel),
    mtm: MainThreadMarker,
    argument: &Argument,
    used: &Use,
    needed: bool,
) -> (Control, Retained<NSView>) {
    let typed = argument.typed(used.arguments.get(&argument.name));
    let control = match (&argument.shape, typed) {
        (Shape::Choice(values), typed) => {
            let open = if needed {
                t("Bitte wählen")
            } else {
                t("Nicht festgelegt")
            };
            let menu = NSPopUpButton::new(mtm);
            for title in std::iter::once(open.to_owned()).chain(values.iter().map(plain)) {
                if let Some(entries) = menu.menu() {
                    entries.addItem(&item(mtm, &title, None, ""));
                }
            }
            let place = match typed {
                Typed::Picked(Some(place)) => place + 1,
                _ => 0,
            };
            page::choose(&menu, place);
            Control::Menu(menu)
        }
        (Shape::List(_), Typed::Entries(entries)) => {
            let field = page::entries_field(mtm, ENTRY);
            page::set_entries(&field, &entries);
            field.setPlaceholderString(Some(&ns(t("Mehrere mit Komma trennen"))));
            set_action(&field, target, resized);
            Control::Entries(field)
        }
        (Shape::Statement { .. }, Typed::Text(words)) => statement_field(mtm, &words),
        (shape, typed) => {
            let text = match typed {
                Typed::Text(text) => text,
                Typed::Picked(_) | Typed::Entries(_) => String::new(),
            };
            let field = NSTextField::textFieldWithString(&ns(&text), mtm);
            let hint = match (shape, needed) {
                (Shape::Json(_), _) => t("JSON"),
                (_, true) => t("Erforderlich"),
                (_, false) => t("Nicht festgelegt"),
            };
            field.setPlaceholderString(Some(&ns(hint)));
            Control::Field(field)
        }
    };
    let view = control.view();
    if matches!(control, Control::Field(_) | Control::Menu(_)) {
        build::fixed_width(view, ENTRY);
    }
    let mut about = Vec::new();
    if needed {
        about.push(t("Erforderlich").to_owned());
    }
    if !argument.about.is_empty() {
        about.push(start(&argument.about));
    }
    if let Shape::List(known) = &argument.shape
        && !known.is_empty()
    {
        about.push(tf("Möglich: {}", &[&known.join(", ")]));
    }
    let about = about.join(" · ");
    let name = if about.is_empty() {
        argument.title().to_owned()
    } else {
        format!("{}, {about}", argument.title())
    };
    control.name(&name);
    let column = build::column(mtm, space::XXS, &[view]);
    if !about.is_empty() {
        let note = page::note_field(mtm, &about, ENTRY);
        note.setToolTip(Some(&ns(&argument.about)));
        column.addArrangedSubview(&note);
    }
    (control, column.into_super())
}
