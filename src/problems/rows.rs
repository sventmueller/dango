//! The rows of the Problems panel's list: a file with how many problems it has, and a problem with the symbol of its
//! severity, which tells it apart without its colour (E101), its message and where it is.

use std::path::Path;

use ide_ui_common::style;
use ide_ui_common::ui_size;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSLayoutConstraintOrientation, NSLineBreakMode, NSStackViewGravity, NSView};
use splat_i18n::{t, tf};

use crate::util::{label, ns};
use ide_window_model::problems::{Group, Problem, Severity, Source};

/// The SF Symbol, the colour (E66) and the spoken name of `severity`.
pub(super) fn look(severity: Severity) -> (&'static str, Retained<NSColor>, &'static str) {
    let shown = match severity {
        Severity::Error => ide_ui_lsp::Severity::Error,
        Severity::Warning => ide_ui_lsp::Severity::Warning,
        Severity::Info => ide_ui_lsp::Severity::Info,
        Severity::Hint => ide_ui_lsp::Severity::Hint,
    };
    let (symbol, color) = match severity {
        Severity::Error => ("xmark.octagon.fill", shown.color()),
        Severity::Warning => ("exclamationmark.triangle.fill", shown.color()),
        Severity::Info => ("info.circle.fill", shown.color()),
        // The editor's hint colour is too faint for a symbol on its own.
        Severity::Hint => ("lightbulb.fill", NSColor::secondaryLabelColor()),
    };
    (symbol, color, shown.name())
}

/// How the panel names `source`.
pub(super) fn source_name(source: &Source) -> String {
    match source {
        Source::Server(name) if name.is_empty() => t("Sprachserver").to_string(),
        Source::Server(name) => name.clone(),
        Source::Terminal => t("Terminal").to_string(),
    }
}

/// A file's row: its name, the folder it is in and how many problems it shows.
pub(super) fn file_row(mtm: MainThreadMarker, group: &Group) -> Retained<NSView> {
    let path = Path::new(&group.relative);
    let name = path
        .file_name()
        .map_or_else(|| group.relative.clone(), |n| n.to_string_lossy().into_owned());
    let folder = path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let count = group.problems.len().to_string();
    let spoken = tf("{}, {} Probleme", &[&group.relative, &count]);
    let (row, text) = ide_ui_common::panel::icon_row(
        mtm,
        ("doc", t("Datei"), &NSColor::secondaryLabelColor()),
        &name,
        0,
        &spoken,
    );
    text.setContentCompressionResistancePriority_forOrientation(300.0, NSLayoutConstraintOrientation::Horizontal);
    if !folder.is_empty() {
        let place = secondary(mtm, &folder);
        place.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
        place.setContentCompressionResistancePriority_forOrientation(200.0, NSLayoutConstraintOrientation::Horizontal);
        row.addView_inGravity(&place, NSStackViewGravity::Leading);
    }
    row.addView_inGravity(&secondary(mtm, &count), NSStackViewGravity::Trailing);
    row.setToolTip(Some(&ns(&group.relative)));
    row.into_super()
}

/// A problem's row, one level below its file.
pub(super) fn problem_row(mtm: MainThreadMarker, problem: &Problem) -> Retained<NSView> {
    let (symbol, color, severity) = look(problem.severity);
    let message: String = problem
        .message
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let place = match problem.column {
        Some(column) => format!("{}:{column}", problem.line),
        None => problem.line.to_string(),
    };
    let source = source_name(&problem.source);
    let spoken = tf(
        "{}: {}, Zeile {}, {}",
        &[severity, &message, &problem.line.to_string(), &source],
    );
    let (row, text) = ide_ui_common::panel::icon_row(mtm, (symbol, severity, &color), &message, 1, &spoken);
    text.setContentCompressionResistancePriority_forOrientation(200.0, NSLayoutConstraintOrientation::Horizontal);
    let at = secondary(mtm, &place);
    at.setContentCompressionResistancePriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
    row.addView_inGravity(&at, NSStackViewGravity::Trailing);
    row.setToolTip(Some(&ns(&format!("{}\n{source}", problem.message))));
    row.into_super()
}

fn secondary(mtm: MainThreadMarker, text: &str) -> Retained<objc2_app_kit::NSTextField> {
    let field = label(mtm, text);
    ui_size::set_system_font(&field, style::SMALL);
    field.setTextColor(Some(&NSColor::secondaryLabelColor()));
    field
}
