//! The self-test's hooks of `decorate.rs`.

use super::*;

pub(crate) fn set_diagnostics(view: &dyn Editor, diagnostics: &[Diagnostic]) {
    let source = crate::selftest_probe::main_slot(view);
    set_diagnostics_from(view, source, diagnostics);
}
