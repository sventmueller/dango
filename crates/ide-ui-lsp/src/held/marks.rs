//! A server's diagnostics as marks in the text, and those still being converted.

use std::collections::BTreeMap;
use std::ops::Range;

use ide_document::Change;
use ide_lsp::lsp_types::{Diagnostic, DiagnosticSeverity};
use objc2::rc::Retained;
use objc2_app_kit::NSColor;

use super::blocks::Ranged;

/// How serious a diagnostic is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Hint,
    Info,
    Warning,
    Error,
}

impl Severity {
    pub(crate) fn of(diagnostic: &Diagnostic) -> Severity {
        match diagnostic.severity {
            Some(DiagnosticSeverity::WARNING) => Severity::Warning,
            Some(DiagnosticSeverity::INFORMATION) => Severity::Info,
            Some(DiagnosticSeverity::HINT) => Severity::Hint,
            _ => Severity::Error,
        }
    }

    /// The symbol that tells the severity apart without its colour (E101).
    pub fn symbol(self) -> &'static str {
        match self {
            Severity::Error => "✕",
            Severity::Warning => "⚠",
            Severity::Info => "ℹ",
            Severity::Hint => "·",
        }
    }

    /// The severity as VoiceOver says it.
    pub fn name(self) -> &'static str {
        match self {
            Severity::Error => splat_i18n::t("Fehler"),
            Severity::Warning => splat_i18n::t("Warnung"),
            Severity::Info => splat_i18n::t("Information"),
            Severity::Hint => splat_i18n::t("Hinweis"),
        }
    }

    /// The system colour its marks and symbols show in.
    pub fn color(self) -> Retained<NSColor> {
        match self {
            Severity::Error => NSColor::systemRedColor(),
            Severity::Warning => NSColor::systemOrangeColor(),
            Severity::Info => NSColor::systemBlueColor(),
            Severity::Hint => NSColor::tertiaryLabelColor(),
        }
    }
}

/// A diagnostic where it is in the document now, in UTF-16 code units.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Mark {
    pub(crate) range: Range<usize>,
    pub(crate) severity: Severity,
    pub(crate) message: String,
    /// As the server sent it, for the code actions of its place.
    pub(crate) diagnostic: Diagnostic,
    /// The slot of the server that sent it, which replaces only its own (E140).
    pub(crate) source: u64,
}

impl Ranged for Mark {
    fn range(&self) -> &Range<usize> {
        &self.range
    }

    fn each_range(&mut self, mut f: impl FnMut(&mut Range<usize>)) {
        f(&mut self.range);
    }
}

/// The diagnostics of at least `Info` by the line they start on, with the most serious one's severity and every
/// message.
pub(crate) type LineMarks = BTreeMap<usize, (Severity, String)>;

/// Moves `range` with an edit; `false` when the edit touched it.
pub fn follow(range: &mut Range<usize>, change: &Change) -> bool {
    change.carry(range)
}

/// The conversions under way: the number of the latest, and per server slot the one that counts with the edits made
/// since its text was taken.
#[derive(Debug, Default)]
pub(crate) struct Arriving {
    pub(crate) issued: u64,
    pub(crate) pending: Vec<(u64, u64, Vec<Change>)>,
}

impl Arriving {
    /// The server of slot `source` sent diagnostics that show at once: one of its conversions under way no longer
    /// counts.
    pub(crate) fn forget(&mut self, source: u64) {
        self.pending.retain(|(slot, _, _)| *slot != source);
    }

    pub(crate) fn start(&mut self, source: u64) -> u64 {
        self.forget(source);
        self.issued += 1;
        self.pending.push((source, self.issued, Vec::new()));
        self.issued
    }

    /// The edits since conversion `ticket` of `source` took its text, unless a later one replaced it.
    pub(crate) fn finish(&mut self, source: u64, ticket: u64) -> Option<Vec<Change>> {
        let at = self
            .pending
            .iter()
            .position(|(slot, number, _)| *slot == source && *number == ticket)?;
        Some(self.pending.swap_remove(at).2)
    }
}

/// The document changed as `change` says, which the marks of the conversions under way follow once they are done.
pub(crate) fn edited(arriving: &mut Arriving, change: &Change) {
    for (_, _, changes) in &mut arriving.pending {
        changes.push(change.clone());
    }
}

#[cfg(test)]
mod tests {
    use ide_document::{Document, Edit};

    use super::*;

    #[test]
    fn only_the_latest_conversion_of_a_server_counts_and_hears_of_the_edits_since() {
        let mut document = Document::untitled("ab\n");
        let mut arriving = Arriving::default();
        let first = arriving.start(1);
        let other = arriving.start(2);
        let latest = arriving.start(1);
        let change = document
            .apply(Edit {
                range_utf16: 0..0,
                text: "x".into(),
            })
            .unwrap();
        edited(&mut arriving, &change);
        assert_eq!(arriving.finish(1, first), None, "replaced by a later list");
        assert_eq!(arriving.finish(1, latest).map(|edits| edits.len()), Some(1));
        arriving.forget(2);
        assert_eq!(arriving.finish(2, other), None, "a list shown at once replaced it");
    }
}
