//! What a connection does now, as one value: which masters it has, whether they still end, and an opening that waits
//! for their end. It starts and ends nothing itself; [`Connection`](super::Connection) holds it under its one lock.

use std::path::PathBuf;
use std::sync::Arc;

use ide_process::ProcessId;

use super::State;

/// What hears of a connection's states.
pub(super) type Changed = Arc<dyn Fn(&State) + Send + Sync>;

/// The processes of an open connection.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Masters {
    pub(super) first: ProcessId,
    /// The further masters, for sessions the server refused on the first.
    pub(super) more: Vec<Further>,
}

/// A master beside the first.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Further {
    pub(super) control: PathBuf,
    pub(super) id: ProcessId,
    pub(super) ready: bool,
}

enum Phase {
    /// No master runs; the state says how that came about.
    Idle(State),
    Running {
        /// Tells this opening from others, so that the watcher of an earlier one stays quiet.
        opening: u64,
        masters: Masters,
        connected: bool,
    },
    /// The masters end, after which the connection is as `becomes` says or `next` opens it again.
    Closing { becomes: State, next: Option<Changed> },
}

pub(super) struct Machine {
    phase: Phase,
    openings: u64,
}

/// What closing leaves to do.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Close {
    /// The caller ends these masters, if there are any, and then calls [`Machine::ended`].
    End(Option<Masters>),
    /// Someone else does so already.
    Underway,
}

impl Machine {
    pub(super) fn new() -> Machine {
        Machine {
            phase: Phase::Idle(State::Closed),
            openings: 0,
        }
    }

    /// The state as the user sees it: a connection that closes counts as closed, and as connecting once it opens again.
    pub(super) fn state(&self) -> State {
        match &self.phase {
            Phase::Idle(state) => state.clone(),
            Phase::Running { connected: false, .. } | Phase::Closing { next: Some(_), .. } => State::Connecting,
            Phase::Running { connected: true, .. } => State::Connected,
            Phase::Closing { becomes, next: None } => becomes.clone(),
        }
    }

    pub(super) fn is_closing(&self) -> bool {
        matches!(self.phase, Phase::Closing { .. })
    }

    /// Whether the caller opens the connection now; while it closes, the opening is kept for its end.
    pub(super) fn may_open(&mut self, changed: &Changed) -> bool {
        match &mut self.phase {
            Phase::Idle(_) => true,
            Phase::Running { .. } => false,
            Phase::Closing { next, .. } => {
                *next = Some(Arc::clone(changed));
                false
            }
        }
    }

    /// The master `first` started; the number of this opening.
    pub(super) fn started(&mut self, first: ProcessId) -> u64 {
        self.openings += 1;
        self.phase = Phase::Running {
            opening: self.openings,
            masters: Masters {
                first,
                more: Vec::new(),
            },
            connected: false,
        };
        self.openings
    }

    /// No master started, for the reason `why`.
    pub(super) fn not_started(&mut self, why: String) {
        self.phase = Phase::Idle(State::Failed(why));
    }

    /// The master of `opening` answers; false when that opening is over.
    pub(super) fn connected(&mut self, opening: u64) -> bool {
        match &mut self.phase {
            Phase::Running {
                opening: now,
                connected,
                ..
            } if *now == opening => {
                *connected = true;
                true
            }
            _ => false,
        }
    }

    /// The masters of `opening`; `None` when that opening is over.
    pub(super) fn masters(&mut self, opening: u64) -> Option<&mut Masters> {
        match &mut self.phase {
            Phase::Running {
                opening: now, masters, ..
            } if *now == opening => Some(masters),
            _ => None,
        }
    }

    /// The user closes the connection, which also calls off an opening that waits.
    pub(super) fn close(&mut self) -> Close {
        let closing = Phase::Closing {
            becomes: State::Closed,
            next: None,
        };
        match std::mem::replace(&mut self.phase, closing) {
            Phase::Idle(_) => Close::End(None),
            Phase::Running { masters, .. } => Close::End(Some(masters)),
            Phase::Closing { .. } => Close::Underway,
        }
    }

    /// The first master of `opening` ended by itself with ssh's `message`: what the connection becomes and the masters
    /// the caller still ends before it calls [`Machine::ended`]; `None` when that opening is over.
    pub(super) fn broke(&mut self, opening: u64, message: String) -> Option<(State, Masters)> {
        self.masters(opening)?;
        let connected = self.state() == State::Connected;
        let becomes = if connected {
            State::Disconnected(message)
        } else {
            State::Failed(message)
        };
        let closing = Phase::Closing {
            becomes: becomes.clone(),
            next: None,
        };
        match std::mem::replace(&mut self.phase, closing) {
            Phase::Running { masters, .. } => Some((becomes, masters)),
            _ => None,
        }
    }

    /// The masters are gone; what hears of the opening that waited for that and that the caller now makes.
    pub(super) fn ended(&mut self) -> Option<Changed> {
        let Phase::Closing { becomes, next } = &mut self.phase else {
            return None;
        };
        let next = next.take();
        self.phase = Phase::Idle(becomes.clone());
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet() -> Changed {
        Arc::new(|_| {})
    }

    fn masters(first: u64) -> Masters {
        Masters {
            first: ProcessId(first),
            more: Vec::new(),
        }
    }

    fn running(first: u64) -> (Machine, u64) {
        let mut machine = Machine::new();
        assert!(machine.may_open(&quiet()));
        let opening = machine.started(ProcessId(first));
        (machine, opening)
    }

    #[test]
    fn it_opens_connects_and_closes() {
        let (mut machine, opening) = running(1);
        assert_eq!(machine.state(), State::Connecting);
        assert!(!machine.may_open(&quiet()), "it opens already");
        assert!(machine.connected(opening));
        assert_eq!(machine.state(), State::Connected);
        assert!(!machine.may_open(&quiet()), "it is open");
        assert_eq!(machine.close(), Close::End(Some(masters(1))));
        assert_eq!(machine.state(), State::Closed);
        assert!(machine.ended().is_none());
        assert_eq!(machine.state(), State::Closed);
        assert!(machine.may_open(&quiet()));
    }

    #[test]
    fn an_opening_while_it_closes_waits_for_the_end() {
        for connect in [false, true] {
            let (mut machine, opening) = running(1);
            if connect {
                machine.connected(opening);
            }
            machine.close();
            assert!(!machine.may_open(&quiet()));
            assert_eq!(machine.state(), State::Connecting);
            assert!(machine.is_closing());
            assert!(machine.ended().is_some(), "it opens right after");
            assert!(machine.may_open(&quiet()));
        }
    }

    #[test]
    fn closing_again_calls_off_the_opening_that_waits() {
        let (mut machine, _) = running(1);
        machine.close();
        machine.may_open(&quiet());
        assert_eq!(machine.close(), Close::Underway);
        assert_eq!(machine.state(), State::Closed);
        assert!(machine.ended().is_none());
        machine.close();
        machine.may_open(&quiet());
        machine.close();
        machine.may_open(&quiet());
        assert!(machine.ended().is_some(), "the last wish counts");
    }

    #[test]
    fn a_master_that_ends_by_itself_says_why_and_lets_an_opening_wait() {
        let (mut machine, opening) = running(1);
        assert_eq!(
            machine.broke(opening, "refused".into()),
            Some((State::Failed("refused".into()), masters(1)))
        );
        assert_eq!(machine.state(), State::Failed("refused".into()));
        assert!(!machine.may_open(&quiet()), "its further masters still end");
        assert!(machine.ended().is_some());
        let opening = machine.started(ProcessId(2));
        machine.connected(opening);
        let (becomes, _) = machine.broke(opening, "gone".into()).unwrap();
        assert_eq!(becomes, State::Disconnected("gone".into()));
        assert_eq!(machine.close(), Close::Underway);
        assert!(machine.ended().is_none());
        assert_eq!(machine.state(), State::Closed, "the user closed it meanwhile");
    }

    #[test]
    fn the_watcher_of_an_earlier_opening_changes_nothing() {
        let (mut machine, first) = running(1);
        machine.close();
        assert!(!machine.connected(first));
        assert_eq!(machine.broke(first, "killed".into()), None);
        assert_eq!(machine.state(), State::Closed);
        machine.ended();
        let second = machine.started(ProcessId(2));
        assert!(!machine.connected(first));
        assert!(machine.masters(first).is_none());
        assert_eq!(machine.broke(first, "killed".into()), None);
        assert_eq!(machine.masters(second), Some(&mut masters(2)));
        assert_eq!(machine.state(), State::Connecting);
    }

    #[test]
    fn closing_what_is_not_open_ends_no_master_and_forgets_a_failure() {
        let mut machine = Machine::new();
        machine.not_started("no ssh".into());
        assert_eq!(machine.state(), State::Failed("no ssh".into()));
        assert_eq!(machine.close(), Close::End(None));
        assert!(!machine.may_open(&quiet()), "its files still go");
        assert!(machine.ended().is_some());
        assert_eq!(machine.state(), State::Closed);
    }
}
