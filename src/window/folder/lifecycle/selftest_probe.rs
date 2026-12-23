//! What the self-test reads from the parts of a window's folder, kept out of the production code.

use super::*;

/// The panels whose views wait until the window comes forward.
pub(crate) fn waiting_panels(controller: &WindowController) -> Vec<Panel> {
    let waiting = controller.folder().state.attachments.waiting();
    let parts = controller.folder().parts().iter().enumerate();
    parts
        .filter(|(at, _)| waiting & (1 << at) != 0)
        .filter_map(|(_, part)| part.panel)
        .collect()
}
