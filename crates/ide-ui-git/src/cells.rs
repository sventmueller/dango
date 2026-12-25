//! The pieces the rows of the Git panel and the review share: a row's height, a file's icon and name, its status
//! letter, and pills.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSFont, NSLineBreakMode, NSStackView, NSUserInterfaceLayoutOrientation, NSView};
use objc2_foundation::NSSize;

use super::model::{Mark, RowKey};
use ide_ui_common::paint;
use ide_ui_common::ui_size::{self, font_like, scaled, system};
use ide_ui_common::util::label;

const SECTION_HEIGHT: f64 = 26.0;
/// The height of a worktree's row, whose text has two lines.
const TREE_HEIGHT: f64 = 36.0;

/// The height of a pill with a symbol, as tall as VS Code's ref badges.
const BADGE_HEIGHT: f64 = 18.0;

/// How hard a view resists being narrower than its content unless told otherwise, as AppKit has it.
const TEXT_RESISTANCE: f32 = 750.0;

pub(crate) fn height(key: Option<&RowKey>) -> f64 {
    scaled(match key {
        Some(RowKey::Section(_)) => SECTION_HEIGHT,
        Some(RowKey::Worktree(_)) => TREE_HEIGHT,
        _ => ide_ui_common::style::ROW_HEIGHT,
    })
}

/// Colours that keep their meaning in light and dark mode and with more contrast; the letter carries it as well.
pub(super) fn mark_color(mark: Mark) -> Retained<NSColor> {
    match mark {
        Mark::Modified | Mark::TypeChanged => paint::orange(),
        Mark::Added | Mark::Untracked => paint::green(),
        Mark::Deleted => paint::red(),
        Mark::Renamed | Mark::Copied => paint::blue(),
        Mark::Conflict => paint::purple(),
    }
}

/// A file's icon, name and folder in a row; the name is the stack's label for VoiceOver.
pub(super) fn file_text(
    mtm: MainThreadMarker,
    path: &std::path::Path,
    deleted: bool,
) -> (Retained<NSStackView>, Retained<objc2_app_kit::NSTextField>) {
    // git names an untracked folder it lists as one entry with a slash at the end, as `git status` shows it.
    let folder_row = path.as_os_str().as_encoded_bytes().ends_with(b"/");
    let icon = ide_ui_icons::image_view(mtm, path, folder_row);
    ide_ui_icons::show_scaled(&icon, path, folder_row, scaled(1.0));
    icon.widthAnchor()
        .constraintEqualToConstant(scaled(16.0))
        .setActive(true);
    let mut shown = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    if folder_row {
        shown.push('/');
    }
    let name = label(mtm, &shown);
    name.setFont(Some(&system(ide_ui_common::style::BODY)));
    name.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    if deleted {
        name.setTextColor(Some(&paint::text_muted()));
    }
    let folder = label(
        mtm,
        &path.parent().map_or_else(String::new, |p| p.display().to_string()),
    );
    folder.setFont(Some(&font_like(&ide_ui_common::style::small_system())));
    folder.setTextColor(Some(&paint::text_muted()));
    folder.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
    folder.setContentCompressionResistancePriority_forOrientation(
        100.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    let text = NSStackView::new(mtm);
    text.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    text.setSpacing(scaled(ide_ui_common::style::space::SNUG));
    for view in [&*icon as &NSView, &name, &folder] {
        text.addArrangedSubview(view);
    }
    (text, name)
}

/// The mark of a file a commit or stash entry changed in `change`'s way.
pub(super) fn change_mark(change: ide_git::Change) -> Mark {
    use ide_git::Change;
    match change {
        Change::Added => Mark::Added,
        Change::Deleted => Mark::Deleted,
        Change::Renamed { .. } => Mark::Renamed,
        Change::Copied { .. } => Mark::Copied,
        Change::Unmerged => Mark::Conflict,
        Change::Modified => Mark::Modified,
    }
}

/// A file's status letter in its colour.
pub(super) fn letter_label(mtm: MainThreadMarker, mark: Mark) -> Retained<objc2_app_kit::NSTextField> {
    let letter = label(mtm, mark.letter());
    ui_size::set_font(
        &letter,
        &NSFont::monospacedSystemFontOfSize_weight(
            ide_ui_common::style::SMALL,
            ide_ui_common::constant!(objc2_app_kit::NSFontWeightBold),
        ),
    );
    letter.setTextColor(Some(&mark_color(mark)));
    letter.setAlignment(objc2_app_kit::NSTextAlignment::Center);
    let width = letter.widthAnchor().constraintEqualToConstant(12.0);
    ui_size::follow_length(&width, 12.0);
    width.setActive(true);
    letter.setContentHuggingPriority_forOrientation(750.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    letter
}

/// A rounded label in `fill`, as a count or a branch beside a commit.
pub(super) fn pill(mtm: MainThreadMarker, text: &str, fill: &NSColor, color: &NSColor) -> Retained<NSView> {
    pill_with(mtm, None, text, (fill, color), TEXT_RESISTANCE)
}

/// A pill with the symbol `symbol_name` before its text, or only the symbol when `text` is empty. Its text gives way
/// in a narrow row before that of a pill with a higher `resistance`, the symbol last.
pub(super) fn pill_with(
    mtm: MainThreadMarker,
    symbol_name: Option<&str>,
    text: &str,
    (fill, color): (&NSColor, &NSColor),
    resistance: f32,
) -> Retained<NSView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    let with_symbol = symbol_name.is_some();
    row.setSpacing(scaled(ide_ui_common::style::space::XXS));
    let vertical = scaled(if with_symbol { 0.0 } else { 1.0 });
    row.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: vertical,
        left: scaled(if with_symbol { 5.0 } else { 6.0 }),
        bottom: vertical,
        right: scaled(6.0),
    });
    if let Some(image) = symbol_name.and_then(|name| ide_ui_common::util::symbol(name, "")) {
        let icon = objc2_app_kit::NSImageView::imageViewWithImage(&image, mtm);
        icon.setSymbolConfiguration(Some(
            &objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight(
                scaled(10.0),
                ide_ui_common::constant!(objc2_app_kit::NSFontWeightRegular),
            ),
        ));
        icon.setContentTintColor(Some(color));
        icon.setContentCompressionResistancePriority_forOrientation(
            TEXT_RESISTANCE + 10.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        ide_ui_common::util::hide_from_voiceover(&icon);
        row.addArrangedSubview(&icon);
    }
    if !text.is_empty() {
        let words = label(mtm, text);
        let font = if with_symbol {
            NSFont::systemFontOfSize(scaled(NSFont::systemFontSize() - 1.0))
        } else {
            NSFont::monospacedDigitSystemFontOfSize_weight(
                scaled(NSFont::smallSystemFontSize()),
                ide_ui_common::constant!(objc2_app_kit::NSFontWeightMedium),
            )
        };
        words.setFont(Some(&font));
        words.setTextColor(Some(color));
        words.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        words.setContentCompressionResistancePriority_forOrientation(
            resistance,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        row.addArrangedSubview(&words);
    }
    let pill = objc2_app_kit::NSBox::new(mtm);
    pill.setBoxType(objc2_app_kit::NSBoxType::Custom);
    pill.setTitlePosition(objc2_app_kit::NSTitlePosition::NoTitle);
    pill.setBorderWidth(0.0);
    pill.setCornerRadius(scaled(if with_symbol { BADGE_HEIGHT / 2.0 } else { 7.0 }));
    pill.setFillColor(fill);
    pill.setContentViewMargins(NSSize::new(0.0, 0.0));
    if let Some(content) = pill.contentView() {
        content.addSubview(&row);
        ide_ui_common::util::pin_edges(&row, &content);
    }
    if with_symbol {
        // The stack's insets across do not make the box taller, so it gets its height here.
        pill.heightAnchor()
            .constraintEqualToConstant(scaled(BADGE_HEIGHT))
            .setActive(true);
    }
    pill.setContentHuggingPriority_forOrientation(750.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    pill.setContentCompressionResistancePriority_forOrientation(
        740.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    pill.into_super()
}
