//! Work on a repository tried again while its fault goes away by itself (E519), such as an `index.lock` another git
//! holds or a git stopped at its time limit; any other fault, and one that stays, is the work's answer.

use std::time::Duration;

use ide_factory::fault::Fault;

use crate::model::faults::GIT_TIMED_OUT;

/// How long to wait before each further try.
const PAUSES: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_secs(2),
    Duration::from_secs(5),
];

/// How often work that ran into git's time limit is tried again, which takes that long once more each time.
const AFTER_TIMEOUT: usize = 1;

/// What `work` gives once it has no fault that goes away by itself, or after the last try; `work` hears whether it
/// was tried before. Blocks through the pauses.
pub(super) fn patiently<T>(work: impl FnMut(bool) -> T, fault: impl Fn(&T) -> Option<Fault>) -> T {
    patiently_with(work, fault, std::thread::sleep)
}

fn patiently_with<T>(
    mut work: impl FnMut(bool) -> T,
    fault: impl Fn(&T) -> Option<Fault>,
    sleep: impl Fn(Duration),
) -> T {
    let mut timeouts = 0;
    let mut given = work(false);
    for pause in PAUSES {
        let Some(fault) = fault(&given).filter(Fault::transient) else {
            break;
        };
        timeouts += usize::from(fault.code() == GIT_TIMED_OUT);
        if timeouts > AFTER_TIMEOUT {
            break;
        }
        ide_core::diag::report("trying an order's git again", fault.detail());
        sleep(pause);
        given = work(true);
    }
    given
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use ide_factory::fault::FaultKind;

    use super::*;
    use crate::model::faults::of_git;

    /// How often work that fails with each of `faults` in turn ran, what it gave at last, and the pauses between.
    fn tried(faults: Vec<Fault>) -> (usize, Option<Fault>, Vec<Duration>) {
        let (mut runs, mut faults) = (0, faults.into_iter());
        let slept = RefCell::new(Vec::new());
        let given = patiently_with(
            |again| {
                assert_eq!(again, runs > 0);
                runs += 1;
                faults.next()
            },
            Clone::clone,
            |pause| slept.borrow_mut().push(pause),
        );
        (runs, given, slept.into_inner())
    }

    fn held() -> Fault {
        of_git(&ide_git::Error::Failed {
            command: "git commit".into(),
            code: Some(128),
            output: "fatal: Unable to create '/w/.git/index.lock': File exists.".into(),
        })
    }

    #[test]
    fn a_held_lock_is_waited_for_and_its_fault_forgotten() {
        assert_eq!(tried(vec![held(), held()]), (3, None, PAUSES[..2].to_vec()));
    }

    #[test]
    fn a_lock_that_stays_is_the_answer_after_the_last_try() {
        assert_eq!(tried(vec![held(); 9]), (4, Some(held()), PAUSES.to_vec()));
    }

    #[test]
    fn a_timeout_is_tried_once_more_and_other_faults_never() {
        let timeout = of_git(&ide_git::Error::TimedOut);
        assert_eq!(tried(vec![timeout.clone(); 9]).0, 2);
        let lasting = Fault::new(FaultKind::Permanent, "", "bad object");
        assert_eq!(tried(vec![lasting.clone(); 9]), (1, Some(lasting), Vec::new()));
        assert_eq!(tried(vec![Fault::said("Git ist fehlgeschlagen.")]).0, 1);
    }
}
