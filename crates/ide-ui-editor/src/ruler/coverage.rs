//! The marks of a test run with coverage (E350): a tint behind a line's number, green where a test ran the line and
//! orange where none did, both grey once the file changed since the run; the tooltip says which, so the marks do not
//! rest on colour alone (E101).

use objc2_app_kit::NSColor;
use objc2_foundation::NSRect;
use splat_i18n::t;

use crate::host::LineCoverage;

/// How strongly a tint covers the column: the lines no test ran stand out more than those one ran.
const RAN: f64 = 0.16;
const NOT_RAN: f64 = 0.28;

/// Tints `band`, the place of `line` beside its number, as `coverage` says, if the line counts.
pub(super) fn draw(coverage: Option<&dyn LineCoverage>, line: usize, band: NSRect) {
    let Some((coverage, ran)) = coverage.and_then(|c| Some((c, c.at(line)?))) else {
        return;
    };
    let colour = match (coverage.stale(), ran) {
        (true, _) => NSColor::systemGrayColor(),
        (false, true) => NSColor::systemGreenColor(),
        (false, false) => NSColor::systemOrangeColor(),
    };
    colour
        .colorWithAlphaComponent(if ran { RAN } else { NOT_RAN })
        .setFill();
    // NSRectFill copies the colour with its alpha over what is below; the path blends it.
    objc2_app_kit::NSBezierPath::fillRect(band);
}

/// What the tooltip of `line` says of `coverage`, if the line counts.
pub(super) fn tip(coverage: &dyn LineCoverage, line: usize) -> Option<&'static str> {
    let ran = coverage.at(line)?;
    Some(match (coverage.stale(), ran) {
        (false, true) => t("Von Tests ausgeführt"),
        (false, false) => t("Von keinem Test ausgeführt"),
        (true, true) => t("Von Tests ausgeführt; die Datei hat sich seither geändert"),
        (true, false) => t("Von keinem Test ausgeführt; die Datei hat sich seither geändert"),
    })
}
