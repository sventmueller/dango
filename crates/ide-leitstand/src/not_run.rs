//! Why a step of an order has no result (E508): a check that could not run neither passed nor failed, and its order
//! stops with its fault, which is put into the user's words only when it shows (E519).

use std::io;

use ide_core::explain::Explain;
use ide_factory::checks::{Cause, Faulty};
use ide_factory::fault::Fault;

use crate::model::faults::{self, Stopped};

#[derive(Debug)]
pub(super) enum NotRun {
    /// The work was lost before it answered: a lane took no more, a thread did not start or the work panicked.
    Lost,
    Git(ide_git::Error),
    /// A file, a folder or a program the step needs.
    System(io::Error),
    /// There is no snapshot of the refs from before the turn, as after a restart.
    NoRefsBefore,
    /// The secrets scan of what is to go out.
    OutgoingScan(Cause),
    /// The kept account of the day's spending.
    DayAccount(io::Error),
    /// The project's prompt template at `place`.
    Template {
        place: String,
        source: io::Error,
    },
}

/// An error that can stop a step of an order.
pub(super) trait ToFault {
    /// What the order's log keeps of it.
    fn to_fault(&self) -> Fault;
}

impl ToFault for ide_git::Error {
    fn to_fault(&self) -> Fault {
        faults::of_git(self)
    }
}

impl ToFault for io::Error {
    fn to_fault(&self) -> Fault {
        faults::of_io(self)
    }
}

impl ToFault for NotRun {
    fn to_fault(&self) -> Fault {
        let stopped = match self {
            NotRun::Git(error) => return error.to_fault(),
            NotRun::System(error) => return error.to_fault(),
            NotRun::Lost => Stopped::Lost,
            NotRun::NoRefsBefore => Stopped::NoRefsBefore,
            NotRun::OutgoingScan(cause) => Stopped::OutgoingScan(Box::new(cause.fault())),
            NotRun::DayAccount(error) => Stopped::DayAccount(Box::new(error.to_fault())),
            NotRun::Template { place, source } => Stopped::Template {
                place: place.clone(),
                of: Box::new(source.to_fault()),
            },
        };
        stopped.fault()
    }
}

impl Faulty for NotRun {
    fn fault(&self) -> Fault {
        self.to_fault()
    }
}

impl Explain for NotRun {
    fn explain(&self) -> String {
        faults::words(&self.to_fault())
    }
}

impl std::fmt::Display for NotRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.to_fault().detail())
    }
}

impl std::error::Error for NotRun {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NotRun::Git(error) => Some(error),
            NotRun::System(error) | NotRun::DayAccount(error) | NotRun::Template { source: error, .. } => Some(error),
            NotRun::OutgoingScan(cause) => Some(cause.source()),
            NotRun::Lost | NotRun::NoRefsBefore => None,
        }
    }
}

impl From<ide_git::Error> for NotRun {
    fn from(error: ide_git::Error) -> NotRun {
        NotRun::Git(error)
    }
}

impl From<io::Error> for NotRun {
    fn from(error: io::Error) -> NotRun {
        NotRun::System(error)
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::*;

    #[test]
    fn a_cause_keeps_its_source_and_says_it_in_the_users_words() {
        let gone = || io::Error::from(io::ErrorKind::NotFound);
        let template = NotRun::Template {
            place: "build.md".into(),
            source: gone(),
        };
        assert_eq!(template.explain(), format!("build.md: {}", gone().explain()));
        assert!(template.source().is_some());
        let outgoing = NotRun::OutgoingScan(NotRun::from(gone()).into());
        assert!(outgoing.explain().ends_with(&gone().explain()));
        let inner = outgoing.source().and_then(Error::source);
        assert!(inner.is_some_and(|source| source.is::<io::Error>()));
    }
}
