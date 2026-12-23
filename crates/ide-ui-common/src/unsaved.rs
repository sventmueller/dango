//! Telling the user that a change of the settings was not kept, in one way wherever they made it (E508): a warning on
//! the front window that says why. The control they used shows the setting's value again, which is its caller's part.

use std::io;

use ide_core::explain::Explain;
use ide_core::main_thread::{main_soon, marker};
use splat_i18n::t;

/// Whether `written`, the outcome of changing a setting, kept the change; if not, it logs that `what` failed and warns
/// the user once the current event is over.
pub fn kept(what: &str, written: io::Result<()>) -> bool {
    match written {
        Ok(()) => true,
        Err(error) => {
            crate::diag::report(what, &error);
            warn(&error);
            false
        }
    }
}

/// Warns the user that a change of the settings was not kept because of `error`; from any thread.
pub fn warn(error: &io::Error) {
    let why = error.explain();
    main_soon(move || {
        if let Some(mtm) = marker() {
            crate::alert::notice(
                mtm,
                "unsaved-setting",
                t("Die Einstellung ließ sich nicht sichern."),
                &why,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_written_change_counts_as_kept() {
        assert!(kept("saving a test's setting", Ok(())));
        assert!(!kept(
            "saving a test's setting",
            Err(io::Error::from(io::ErrorKind::StorageFull))
        ));
    }
}
