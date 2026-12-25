//! The service across its runs: started when something needs it, and after it failed only once some time has passed.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::{LockIgnoringPoison, system};

use crate::error::{Error, ServiceError};
use crate::link::{Bounds, Ended, Link};
use crate::starter::Starter;

/// The wait after the first failure; it doubles with each further one.
const FIRST_REST: Duration = Duration::from_millis(500);
const LONGEST_REST: Duration = Duration::from_secs(30);

/// A run that lasted this long starts the count of failures anew.
const STABLE: Duration = Duration::from_secs(120);

/// A rest up to this long is waited for; a longer one is an error the caller hears at once.
const PATIENCE: Duration = Duration::from_secs(2);

pub(crate) struct Service {
    starter: Box<dyn Starter>,
    bounds: Bounds,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    link: Option<Arc<Link>>,
    runs: u64,
    /// Failures in a row.
    failures: u32,
    rests_until: Option<Instant>,
}

impl Service {
    pub(crate) fn new(starter: Box<dyn Starter>, bounds: Bounds) -> Service {
        Service {
            starter,
            bounds,
            state: Mutex::default(),
        }
    }

    /// The run under way, or a new one.
    pub(crate) fn link(&self) -> Result<Arc<Link>, Error> {
        let mut state = self.state.lock_ignoring_poison();
        if let Some(link) = &state.link {
            let Some((ended, at)) = link.ended() else {
                return Ok(link.clone());
            };
            let link = link.clone();
            state.link = None;
            if ended != Ended::Stopped {
                let lasted = at.saturating_duration_since(link.started);
                state.failed(at, lasted);
            }
            // The system starts no second one under the same name before the first is gone.
            let patience = Instant::now() + PATIENCE;
            while system::exists(link.pid) && Instant::now() < patience {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        if let Some(until) = state.rests_until {
            let left = until.saturating_duration_since(Instant::now());
            if left > PATIENCE {
                return Err(ServiceError::Resting(left).into());
            }
            std::thread::sleep(left);
            state.rests_until = None;
        }
        state.runs += 1;
        let started = self.starter.start().map_err(|error| ServiceError::Start(error).into());
        match started.and_then(|started| Link::new(started, state.runs, self.bounds)) {
            Ok(link) => {
                state.link = Some(link.clone());
                Ok(link)
            }
            Err(error) => {
                state.failed(Instant::now(), Duration::ZERO);
                Err(error)
            }
        }
    }

    /// Ends the run under way, if there is one; what needs it next starts another.
    pub(crate) fn stop(&self) {
        if let Some(link) = self.current() {
            link.end(Ended::Stopped);
        }
    }

    /// The run under way; none is started.
    pub(crate) fn current(&self) -> Option<Arc<Link>> {
        let state = self.state.lock_ignoring_poison();
        state.link.clone().filter(|link| link.ended().is_none())
    }
}

impl State {
    fn failed(&mut self, at: Instant, lasted: Duration) {
        self.failures = if lasted >= STABLE { 1 } else { self.failures + 1 };
        self.rests_until = Some(at + rest(self.failures));
    }
}

/// The wait after `failures` in a row.
fn rest(failures: u32) -> Duration {
    let factor = 2u32.saturating_pow(failures.saturating_sub(1));
    FIRST_REST.saturating_mul(factor).min(LONGEST_REST)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::starter::Started;

    struct Broken;

    impl Starter for Broken {
        fn start(&self) -> std::io::Result<Started> {
            Err(std::io::Error::other("no"))
        }
    }

    #[test]
    fn the_rest_doubles_up_to_its_longest() {
        let rests: Vec<u128> = (1..=8).map(|n| rest(n).as_millis()).collect();
        assert_eq!(rests, [500, 1000, 2000, 4000, 8000, 16000, 30000, 30000]);
    }

    #[test]
    fn a_service_that_does_not_start_is_left_alone_for_a_while() {
        let service = Service::new(Box::new(Broken), Bounds::default());
        service.state.lock().unwrap().failures = 5;
        let failed =
            |wanted: fn(&ServiceError) -> bool| matches!(service.link(), Err(Error::Service(error)) if wanted(&error));
        assert!(failed(|error| matches!(error, ServiceError::Start(_))));
        assert!(failed(|error| matches!(error, ServiceError::Resting(_))));
        assert!(service.current().is_none());
    }
}
