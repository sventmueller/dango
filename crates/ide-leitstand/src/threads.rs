//! The threads the Leitstand starts, each of which may not start.

use ide_core::explain::{Explain, Explained};

/// Runs `f` on a new thread called `name`; the error says, in the user's words, why the thread did not start.
pub(super) fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> Result<(), Explained> {
    ide_core::thread::detach(name, f).map_err(|unstarted| {
        Explained(splat_i18n::tf(
            "Konnte keinen Thread starten: {}",
            &[&unstarted.error.explain()],
        ))
    })
}
