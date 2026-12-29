//! How many files this process may have open at once. The systems start a process with few, 256 on macOS and 1024 on
//! Linux, while a server needs about ten for each terminal it shows.

use std::sync::OnceLock;

use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// The most the limit is raised to: macOS refuses more than its `OPEN_MAX` where the hard limit is unlimited.
const MOST: u64 = 10_240;

/// The limit this process was started with, once it was raised.
static BEFORE: OnceLock<Rlimit> = OnceLock::new();

/// Raises the limit of this process as far as the system lets it, for good; one that is high enough stays.
pub fn raise() {
    let now = getrlimit(Resource::Nofile);
    let Some(current) = raised(&now) else { return };
    let wanted = Rlimit {
        current: Some(current),
        maximum: now.maximum,
    };
    match setrlimit(Resource::Nofile, wanted) {
        Ok(()) => {
            let _ = BEFORE.set(now);
        }
        Err(error) => crate::diag::report("raising the limit of open files", error),
    }
}

/// What to raise the limit `now` to; `None` where it is high enough or cannot go higher.
fn raised(now: &Rlimit) -> Option<u64> {
    let most = now.maximum.map_or(MOST, |maximum| maximum.min(MOST));
    now.current.filter(|&current| current < most).map(|_| most)
}

/// The limit this process had before [`raise`], which the shells of the user's terminals get; `None` where it was not
/// raised.
pub fn before() -> Option<Rlimit> {
    BEFORE.get().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(current: Option<u64>, maximum: Option<u64>) -> Rlimit {
        Rlimit { current, maximum }
    }

    #[test]
    fn the_limit_only_rises_and_never_past_what_the_system_allows() {
        assert_eq!(raised(&limit(Some(256), None)), Some(MOST));
        assert_eq!(raised(&limit(Some(1024), Some(524_288))), Some(MOST));
        assert_eq!(raised(&limit(Some(1024), Some(4096))), Some(4096));
        assert_eq!(raised(&limit(Some(4096), Some(4096))), None);
        assert_eq!(raised(&limit(Some(65_536), None)), None);
        assert_eq!(raised(&limit(None, None)), None);
    }

    #[test]
    fn a_raised_limit_holds_and_the_earlier_one_stays_known() {
        let first = getrlimit(Resource::Nofile);
        raise();
        let now = getrlimit(Resource::Nofile);
        assert_eq!(raised(&now), None);
        assert_eq!(before().is_some(), raised(&first).is_some());
    }
}
