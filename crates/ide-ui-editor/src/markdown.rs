//! What a Markdown document offers beyond the code editor (E59): the format commands of splat's toolbar in the Format
//! menu and the format bar over the document (E195), pasting from Word or the web as Markdown, exports to PDF, HTML and
//! Word, opening it in Splat, and the switch of the preview beside it, which the app shows. The commands go through the editor's one action
//! `ideMarkdown:`, told apart by the menu item's tag.

mod bar;
mod format;
mod insert;
mod paste;
mod splat_app;

#[cfg(feature = "export")]
use ide_ui_common::workspace_host::Trust;
use std::ops::Range;
use std::path::{Path, PathBuf};

use dispatch2::MainThreadBound;
use objc2::rc::{Retained, Weak};
use objc2::{DefinedClass, MainThreadMarker, sel};
use objc2_app_kit::NSMenuItem;
use objc2_foundation::NSRange;
use splat_i18n::t;
use splat_markdown::commands::Edit;
use splat_markdown::text::Byte;

use crate::EditorTextView;
use crate::util::{ns, separator, submenu, tagged};
pub use bar::FormatBar;
#[cfg(feature = "export")]
use ide_ui_export as export;
pub use splat_app::open_in_splat_item;

/// A command of the menus, by the tag of its menu item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Bold text.
    Bold = 1,
    /// Italic text.
    Italic,
    /// Struck-through text.
    Strikethrough,
    /// Inline code.
    Code,
    /// A link.
    Link,
    /// A heading of level 1.
    Heading1,
    /// A heading of level 2.
    Heading2,
    /// A heading of level 3.
    Heading3,
    /// A bullet list.
    BulletList,
    /// A numbered list.
    NumberedList,
    /// A task list.
    TaskList,
    /// A quote.
    Quote,
    /// A code block.
    CodeBlock,
    /// Pasting without formatting.
    PastePlain,
    /// An export to PDF.
    ExportPdf,
    /// An export to HTML.
    ExportHtml,
    /// An export to Word.
    ExportWord,
    /// Opening the document in Splat.
    OpenInSplat,
    /// Underlined text.
    Underline,
    /// Highlighted text.
    Highlight,
    /// Superscript.
    Superscript,
    /// Subscript.
    Subscript,
    /// Text without its formatting.
    RemoveFormatting,
    /// A plain paragraph.
    Paragraph,
    /// A heading of level 4.
    Heading4,
    /// A heading of level 5.
    Heading5,
    /// A heading of level 6.
    Heading6,
    /// A picture.
    Image,
    /// A table.
    Table,
    /// A formula.
    Formula,
    /// A table of contents.
    Toc,
    /// A footnote.
    Footnote,
    /// A horizontal rule.
    Rule,
    /// The preview beside the document, shown or hidden.
    Preview,
}

const ALL: [Command; 34] = [
    Command::Bold,
    Command::Italic,
    Command::Strikethrough,
    Command::Code,
    Command::Link,
    Command::Heading1,
    Command::Heading2,
    Command::Heading3,
    Command::BulletList,
    Command::NumberedList,
    Command::TaskList,
    Command::Quote,
    Command::CodeBlock,
    Command::PastePlain,
    Command::ExportPdf,
    Command::ExportHtml,
    Command::ExportWord,
    Command::OpenInSplat,
    Command::Underline,
    Command::Highlight,
    Command::Superscript,
    Command::Subscript,
    Command::RemoveFormatting,
    Command::Paragraph,
    Command::Heading4,
    Command::Heading5,
    Command::Heading6,
    Command::Image,
    Command::Table,
    Command::Formula,
    Command::Toc,
    Command::Footnote,
    Command::Rule,
    Command::Preview,
];

impl Command {
    fn of_tag(tag: isize) -> Option<Command> {
        ALL.into_iter().find(|command| *command as isize == tag)
    }

    /// The name of its shortcut in the keymap (E26), for those that have one.
    fn shortcut(self) -> Option<&'static str> {
        Some(match self {
            Command::Bold => "format.bold",
            Command::Italic => "format.italic",
            Command::Strikethrough => "format.strikethrough",
            Command::Code => "format.code",
            Command::Link => "format.link",
            Command::Heading1 => "format.heading1",
            Command::Heading2 => "format.heading2",
            Command::Heading3 => "format.heading3",
            Command::PastePlain => "edit.pastePlain",
            _ => return None,
        })
    }

    fn title(self) -> &'static str {
        match self {
            Command::Bold => t("Fett"),
            Command::Italic => t("Kursiv"),
            Command::Strikethrough => t("Durchgestrichen"),
            Command::Code => t("Code"),
            Command::Link => t("Link …"),
            Command::Heading1 => t("Überschrift 1"),
            Command::Heading2 => t("Überschrift 2"),
            Command::Heading3 => t("Überschrift 3"),
            Command::BulletList => t("Aufzählung"),
            Command::NumberedList => t("Nummerierte Liste"),
            Command::TaskList => t("Aufgabe"),
            Command::Quote => t("Zitat"),
            Command::CodeBlock => t("Codeblock"),
            Command::PastePlain => t("Als reinen Text einsetzen"),
            Command::ExportPdf => t("PDF …"),
            Command::ExportHtml => t("HTML …"),
            Command::ExportWord => t("Word …"),
            Command::OpenInSplat => t("In Splat öffnen"),
            Command::Underline => t("Unterstrichen"),
            Command::Highlight => t("Textmarker"),
            Command::Superscript => t("Hochgestellt"),
            Command::Subscript => t("Tiefgestellt"),
            Command::RemoveFormatting => t("Formatierung entfernen"),
            Command::Paragraph => t("Fließtext"),
            Command::Heading4 => t("Überschrift 4"),
            Command::Heading5 => t("Überschrift 5"),
            Command::Heading6 => t("Überschrift 6"),
            Command::Image => t("Bild …"),
            Command::Table => t("Tabelle …"),
            Command::Formula => t("Formel"),
            Command::Toc => t("Inhaltsverzeichnis"),
            Command::Footnote => t("Fußnote"),
            Command::Rule => t("Trennlinie"),
            Command::Preview => t("Vorschau daneben ein-/ausblenden"),
        }
    }

    fn item(self, mtm: MainThreadMarker, shortcut: &dyn Fn(&str) -> String) -> Retained<NSMenuItem> {
        let key = self.shortcut().map(shortcut).unwrap_or_default();
        tagged(mtm, self.title(), sel!(ideMarkdown:), &key, self as isize)
    }
}

/// The Format menu, with the shortcut `shortcut` gives each command's name in the keymap (E26).
pub fn format_menu(mtm: MainThreadMarker, shortcut: &dyn Fn(&str) -> String) -> Retained<NSMenuItem> {
    use Command::*;
    let groups: [&[Command]; 4] = [
        &[Bold, Italic, Strikethrough, Code],
        &[Link],
        &[Heading1, Heading2, Heading3],
        &[BulletList, NumberedList, TaskList, Quote, CodeBlock],
    ];
    let mut items = Vec::new();
    for (n, group) in groups.iter().enumerate() {
        if n > 0 {
            items.push(separator(mtm));
        }
        items.extend(group.iter().map(|command| command.item(mtm, shortcut)));
    }
    submenu(mtm, t("Format"), items).0
}

/// The File menu's submenu of the exports of Markdown documents.
#[cfg(feature = "export")]
pub fn export_menu(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    let no_key = |_: &str| String::new();
    let exports = [Command::ExportPdf, Command::ExportHtml, Command::ExportWord]
        .iter()
        .map(|command| command.item(mtm, &no_key))
        .collect();
    submenu(mtm, t("Exportieren"), exports).0
}

/// The File menu's entry that opens a Markdown document in Splat, hidden where Splat is not installed; Launch Services
/// tells that on a thread of its own after the next frame, the first of the app's window at its start.
pub fn open_in_splat_menu_item(mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    let open = Command::OpenInSplat.item(mtm, &|_: &str| String::new());
    open.setHidden(true);
    let entry = MainThreadBound::new(Weak::from(&*open), mtm);
    crate::util::after_frame(move || {
        ide_core::thread::detach_or_run("Splat lookup", move || {
            let installed = splat_app::location().is_some();
            crate::util::main_soon(move || {
                if let Some(open) = MainThreadMarker::new().and_then(|mtm| entry.get(mtm).load()) {
                    open.setHidden(!installed);
                }
            });
        });
    });
    open
}

/// The View menu's entry that shows or hides the preview beside a Markdown document.
pub fn preview_item(mtm: MainThreadMarker, shortcut: &dyn Fn(&str) -> String) -> Retained<NSMenuItem> {
    Command::Preview.item(mtm, shortcut)
}

/// The Edit menu's entry that pastes text without its formatting.
pub fn paste_plain_item(mtm: MainThreadMarker, shortcut: &dyn Fn(&str) -> String) -> Retained<NSMenuItem> {
    Command::PastePlain.item(mtm, shortcut)
}

/// Runs the command of the menu item tagged `tag` on the editor `view`.
pub fn perform(view: &EditorTextView, tag: isize) {
    if let Some(choice) = format::Choice::of_tag(tag) {
        format::choose(view, choice);
        return;
    }
    let Some(command) = Command::of_tag(tag) else { return };
    match command {
        Command::Preview => crate::host::toggle_preview(view),
        Command::PastePlain => paste::plain(view),
        #[cfg(feature = "export")]
        Command::ExportPdf => export_as(view, export::Kind::Pdf),
        #[cfg(feature = "export")]
        Command::ExportHtml => export_as(view, export::Kind::Html),
        #[cfg(feature = "export")]
        Command::ExportWord => export_as(view, export::Kind::Word),
        Command::OpenInSplat => {
            if let Some(path) = view.document().path() {
                splat_app::open(path);
            }
        }
        command => format::run(view, command),
    }
}

/// Asks where the Markdown document of `view` goes as `kind`, then writes it there.
#[cfg(feature = "export")]
fn export_as(view: &EditorTextView, kind: export::Kind) {
    if let Some(source) = source_of(view) {
        export::ask(objc2::MainThreadOnly::mtm(view), view.window().as_deref(), source, kind);
    }
}

/// What an export of the document `view` shows makes a file of.
#[cfg(feature = "export")]
pub fn source_of(view: &EditorTextView) -> Option<export::Source> {
    let document = view.document();
    let path = document.path()?;
    Some(export::Source {
        text: document.text().to_string(),
        doc_dir: path.parent().map(std::path::Path::to_path_buf),
        title: path.file_stem()?.to_string_lossy().into_owned(),
        trusted: view.workspace().is_some_and(|c| c.is_trusted()),
    })
}

/// Whether the menu item of an `ideMarkdown:` command applies to the editor `view`; `None` for other items.
pub fn validate(view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
    if item.action() == Some(sel!(ideShowPreview:)) {
        return Some(is_markdown(view));
    }
    (item.action() == Some(sel!(ideMarkdown:))).then(|| match Command::of_tag(item.tag()) {
        Some(Command::PastePlain) => view.isEditable(),
        Some(Command::OpenInSplat) => is_markdown(view) && splat_app::location().is_some(),
        Some(Command::Preview) => is_markdown(view),
        #[cfg(feature = "export")]
        Some(Command::ExportPdf | Command::ExportHtml | Command::ExportWord) => is_markdown(view),
        Some(_) => is_markdown(view) && view.isEditable(),
        None => false,
    })
}

/// ⌘V: in a Markdown document, rich text from Word or the web goes in as Markdown; whether the paste was taken.
pub(crate) fn paste(view: &EditorTextView) -> bool {
    is_markdown(view) && paste::rich(view, &objc2_app_kit::NSPasteboard::generalPasteboard())
}

/// Shows the format bar of `view` while it holds a Markdown document, else hides it, where every editor has its own.
pub(crate) fn refresh_bar(view: &EditorTextView) {
    let bar = view.ivars().around.format.borrow();
    let Some(bar) = bar.as_ref() else { return };
    let title = view.document().path().map(crate::display_name).unwrap_or_default();
    bar.show(is_markdown(view).then_some(view), &title);
}

/// Whether `view` shows a Markdown document; a large one is plain text (E235).
pub fn is_markdown(view: &EditorTextView) -> bool {
    let document = view.document();
    !document.is_large() && document.path().is_some_and(is_markdown_path)
}

/// Whether `path` names a Markdown file, by its extension.
pub(crate) fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["md", "markdown", "mdown", "mkd", "mkdn"].contains(&e.to_ascii_lowercase().as_str()))
}

/// The folder of the document `view` shows, where relative links and pictures start.
fn doc_dir(view: &EditorTextView) -> Option<PathBuf> {
    view.document().path()?.parent().map(PathBuf::from)
}

/// The text of `view` and its selection, in bytes.
fn text_and_selection(view: &EditorTextView) -> (String, Range<Byte>) {
    let document = view.document();
    let text = document.text();
    let selected = view.selectedRange();
    let byte = |utf16: usize| Byte::new(text.utf16_to_byte(utf16).unwrap_or_else(|_| text.to_string().len()));
    let range = byte(selected.location)..byte(selected.location + selected.length);
    (text.to_string(), range)
}

/// The UTF-16 offset of byte `at` of `text`.
fn utf16(text: &str, at: Byte) -> usize {
    text.get(..at.get())
        .map_or_else(|| text.encode_utf16().count(), |s| s.encode_utf16().count())
}

/// Makes `edit` in `view` like typing does, as one undo step named `name`, and selects what it says.
fn apply(view: &EditorTextView, edit: &Edit, name: &str) {
    let (text, _) = text_and_selection(view);
    let start = utf16(&text, edit.range.start);
    let range = NSRange::new(start, utf16(&text, edit.range.end) - start);
    let replacement = ns(&edit.replacement);
    let replaced = std::cell::Cell::new(false);
    crate::undo_step(view, || {
        if view.shouldChangeTextInRange_replacementString(range, Some(&replacement)) {
            if let Some(storage) = view.storage() {
                storage.replaceCharactersInRange_withString(range, &replacement);
            }
            view.didChangeText();
            replaced.set(true);
        }
    });
    if !replaced.get() {
        return;
    }
    if let Some(undo) = view.undoManager() {
        undo.setActionName(&ns(name));
    }
    let edited = edit.applied_to(&text);
    let from = utf16(&edited, edit.selection.start);
    view.setSelectedRange(NSRange::new(from, utf16(&edited, edit.selection.end) - from));
    view.scrollRangeToVisible(view.selectedRange());
}

/// What the self-test calls directly, without menus, panels or the general pasteboard.
#[cfg(feature = "selftest")]
pub mod selftest {
    #[cfg(feature = "export")]
    pub use super::export::seen as export_seen;
    #[cfg(feature = "export")]
    pub use super::export::{Kind, Outcome, Source, start as export_to};
    pub use super::format::link_with;
    pub use super::paste::rich as paste_from;
    #[cfg(feature = "export")]
    pub use super::source_of;
    pub use super::splat_app::saved_now as saved_for_splat;
    pub use super::{Command, perform, validate};
}
