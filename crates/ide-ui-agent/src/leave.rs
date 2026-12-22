//! Asks before a resting session is ended to start again while commands or agents it started still run.

use dispatch2::MainThreadBound;
use ide_ui_common::util::main_on_run_loop;
use objc2::MainThreadMarker;
use splat_i18n::t;

use crate::tab::AgentTab;

/// Runs `act`, which ends the session of `tab`, at once where none runs, else once its background work is known: with
/// some left only if the user agrees. A session that works by itself asks no question here; `act` looks at that.
pub(crate) fn to_end(tab: &AgentTab, act: impl FnOnce(&AgentTab) + 'static) {
    let state = tab.state.borrow();
    let handle = (!state.busy()).then(|| state.source().handle()).flatten();
    let reported = ide_agent_host::finish::delegates(state.thread());
    drop(state);
    let Some(handle) = handle else { return act(tab) };
    if reported {
        if agreed(tab.mtm) {
            act(tab);
        }
        return;
    }
    let bound = MainThreadBound::new((tab.me.borrow().clone(), act), tab.mtm);
    let answered = move |working: Option<bool>| {
        main_on_run_loop(move || {
            let Some(mtm) = ide_core::main_thread::marker() else {
                return;
            };
            let (tab, act) = bound.into_inner(mtm);
            if let Some(tab) = tab.upgrade()
                && (working == Some(false) || agreed(mtm))
            {
                act(&tab);
            }
        });
    };
    if (ide_core::lane::WORK.ask(move || handle.has_process_work(), answered)).is_err() {
        ide_core::diag::report("starting the session again", "the work lane took no work");
        objc2_app_kit::NSBeep();
    }
}

fn agreed(mtm: MainThreadMarker) -> bool {
    let question = t("Sitzung neu starten? Befehle und Agenten, die im Hintergrund noch laufen, enden dabei.");
    crate::dialogs::confirm(mtm, question, t("Neu starten"))
}
