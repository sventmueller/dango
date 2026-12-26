//! The jobs that wait on the main thread for the login shell's environment.

use super::delivery::{AppNews, Delivery};
use super::state::Bridge;
use super::{environment, threads};

impl Bridge {
    /// Runs `job` on the main thread with the login shell's environment once it is known, or with none after waiting
    /// for it in vain, after the jobs that wait already; no lane's worker is held while it waits, and the jobs queue
    /// their lane work in the order they came.
    pub(super) fn with_environment(&self, job: impl FnOnce(&'static [(String, String)]) + 'static) {
        let mut waiting = self.environment.borrow_mut();
        let services = self.services();
        if waiting.is_empty()
            && let Some(login) = services.login()
        {
            drop(waiting);
            return job(login);
        }
        waiting.push(Box::new(job));
        if waiting.len() > 1 {
            return;
        }
        drop(waiting);
        let back = self.back();
        let started = threads::spawn("order-environment", move || {
            // The jobs ask for it themselves and find none after a wait in vain.
            let _ = services.wait_login(environment::ENVIRONMENT_WAIT);
            back.deliver(Delivery::App(AppNews::Environment));
        });
        if let Err(why) = started {
            ide_core::diag::report("waiting for the login environment", why);
            self.environment_known();
        }
    }

    /// The login shell's environment is known, or waiting for it gave up: the jobs that waited run, oldest first.
    pub(super) fn environment_known(&self) {
        let login = self.services().login().unwrap_or_else(environment::unknown);
        let waiting = std::mem::take(&mut *self.environment.borrow_mut());
        for job in waiting {
            job(login);
        }
    }
}
