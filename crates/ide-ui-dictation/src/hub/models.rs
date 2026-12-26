//! Downloading a local model with lowspeak's model store, into the folders Lowspeak uses too, so either app finds
//! what the other downloaded.

use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lowspeak::models::LocalModel;

use super::{State, engine};
use ide_ui_common::util::main_soon;

/// The download that runs, and the model whose last download failed.
#[derive(Default)]
pub(super) struct Downloads {
    running: Option<Running>,
    failed: Option<LocalModel>,
    changed: Option<Rc<dyn Fn()>>,
}

struct Running {
    model: LocalModel,
    fraction: f64,
    cancel: Arc<AtomicBool>,
}

enum Step {
    Progress(f64),
    Done(Result<(), engine::EngineError>),
}

/// Starts downloading `model` unless a download runs; `changed` is called on the main thread at each step.
pub fn download(state: &Rc<State>, model: LocalModel, changed: impl Fn() + 'static) {
    let Some(back) = super::back(state) else { return };
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut downloads = state.models.borrow_mut();
        if downloads.running.is_some() {
            return;
        }
        downloads.running = Some(Running {
            model,
            fraction: 0.0,
            cancel: Arc::clone(&cancel),
        });
        downloads.failed = None;
        downloads.changed = Some(Rc::new(changed));
    }
    let spawned = ide_ui_common::util::spawn("ide.dictation-model", move || {
        let mut shown = 0.0;
        let result = engine::download(model, &cancel, &mut |fraction| {
            if fraction - shown >= 0.01 {
                shown = fraction;
                let back = back.clone();
                main_soon(move || {
                    back.with(|state| step(state, model, Step::Progress(fraction)));
                });
            }
        });
        main_soon(move || {
            back.with(|state| step(state, model, Step::Done(result)));
        });
    });
    if let Err(error) = spawned {
        step(
            state,
            model,
            Step::Done(Err(engine::EngineError::Lowspeak(error.to_string()))),
        );
    }
}

/// Takes in a step of the download of `model` on the main thread and tells whoever started it.
fn step(state: &State, model: LocalModel, step: Step) {
    let changed = {
        let mut downloads = state.models.borrow_mut();
        let downloads = &mut *downloads;
        let Some(running) = downloads.running.as_mut().filter(|r| r.model == model) else {
            return;
        };
        match step {
            Step::Progress(fraction) => running.fraction = fraction,
            Step::Done(result) => {
                let cancelled = running.cancel.load(Ordering::SeqCst);
                downloads.running = None;
                if let Err(error) = result
                    && !cancelled
                {
                    ide_ui_common::diag::report("dictation", format!("downloading {}: {error}", model.raw_value()));
                    downloads.failed = Some(model);
                }
            }
        }
        downloads.changed.clone()
    };
    if let Some(changed) = changed {
        changed();
    }
}

/// Stops the download that runs; the model stays missing.
pub fn cancel_download(state: &State) {
    if let Some(running) = &state.models.borrow().running {
        running.cancel.store(true, Ordering::SeqCst);
    }
}

/// The model being downloaded and how far, from 0 to 1.
pub fn downloading(state: &State) -> Option<(LocalModel, f64)> {
    let downloads = state.models.borrow();
    downloads.running.as_ref().map(|r| (r.model, r.fraction))
}

pub fn download_failed(state: &State) -> Option<LocalModel> {
    state.models.borrow().failed
}

pub fn installed(model: LocalModel) -> bool {
    engine::installed_models().contains(&model)
}
