//! How long a call waits for its page, counted in steps, without WebKit. The time the user takes to answer whether a
//! site is allowed does not count as the page's.

use std::time::Duration;

/// How often a call looks at its page.
pub(super) const STEP: Duration = Duration::from_millis(100);
/// The steps a page gets to load or to answer a script: 30 seconds.
const PAGE_STEPS: u32 = 300;
/// The steps a page gets to settle after a click: 10 seconds.
const ACT_STEPS: u32 = 100;
/// The steps the user gets to answer: 10 minutes.
const USER_STEPS: u32 = 6000;
/// The steps in a row a page loads nothing before it counts as settled.
const CALM_STEPS: u32 = 4;

/// What a call sees of its page at a step.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Seen {
    pub(super) loading: bool,
    /// The user is being asked about a site.
    pub(super) asking: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Turn {
    Wait,
    /// The page loaded or settled.
    Settled,
    /// The page took too long to load or settle.
    Slow,
    /// The page took too long to answer a script.
    Silent,
    /// The user took too long to answer.
    Unanswered,
}

#[derive(Debug)]
pub(super) struct Wait {
    settling: bool,
    left: u32,
    asked: u32,
    calm: u32,
}

impl Wait {
    /// For a page asked to load.
    pub(super) fn load() -> Wait {
        Wait {
            settling: true,
            ..Wait::answer()
        }
    }

    /// For a page asked by a script.
    pub(super) fn answer() -> Wait {
        Wait {
            settling: false,
            left: PAGE_STEPS,
            asked: 0,
            calm: 0,
        }
    }

    /// For a page that was clicked or typed into.
    pub(super) fn settle() -> Wait {
        Wait {
            left: ACT_STEPS,
            ..Wait::load()
        }
    }

    /// For a call that itself ends after `seconds` at the latest.
    pub(super) fn lasting(seconds: u32) -> Wait {
        Wait {
            left: PAGE_STEPS + seconds.saturating_mul(10),
            ..Wait::answer()
        }
    }

    pub(super) fn step(&mut self, seen: Seen) -> Turn {
        if seen.asking {
            self.asked += 1;
            self.calm = 0;
            return if self.asked >= USER_STEPS {
                Turn::Unanswered
            } else {
                Turn::Wait
            };
        }
        self.calm = if seen.loading { 0 } else { self.calm + 1 };
        if self.settling && self.calm >= CALM_STEPS {
            return Turn::Settled;
        }
        self.left = self.left.saturating_sub(1);
        match (self.left, self.settling) {
            (0, true) => Turn::Slow,
            (0, false) => Turn::Silent,
            _ => Turn::Wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOADING: Seen = Seen {
        loading: true,
        asking: false,
    };
    const CALM: Seen = Seen {
        loading: false,
        asking: false,
    };
    const ASKING: Seen = Seen {
        loading: true,
        asking: true,
    };

    fn after(wait: &mut Wait, steps: u32, seen: Seen) -> Turn {
        let mut turn = Turn::Wait;
        for _ in 0..steps {
            turn = wait.step(seen);
            if turn != Turn::Wait {
                break;
            }
        }
        turn
    }

    #[test]
    fn a_page_settles_once_it_loaded_nothing_for_a_while() {
        let mut wait = Wait::load();
        assert_eq!(after(&mut wait, 50, LOADING), Turn::Wait);
        assert_eq!(after(&mut wait, CALM_STEPS - 1, CALM), Turn::Wait);
        assert_eq!(wait.step(LOADING), Turn::Wait, "it loads the next page");
        assert_eq!(after(&mut wait, CALM_STEPS - 1, CALM), Turn::Wait);
        assert_eq!(wait.step(CALM), Turn::Settled);
    }

    #[test]
    fn a_page_that_never_ends_is_slow_and_one_clicked_sooner() {
        assert_eq!(after(&mut Wait::load(), PAGE_STEPS - 1, LOADING), Turn::Wait);
        assert_eq!(after(&mut Wait::load(), PAGE_STEPS, LOADING), Turn::Slow);
        assert_eq!(after(&mut Wait::settle(), ACT_STEPS, LOADING), Turn::Slow);
    }

    #[test]
    fn a_script_without_an_answer_ends_the_call_however_calm_the_page_is() {
        assert_eq!(after(&mut Wait::answer(), PAGE_STEPS - 1, CALM), Turn::Wait);
        assert_eq!(after(&mut Wait::answer(), PAGE_STEPS, CALM), Turn::Silent);
    }

    #[test]
    fn a_call_that_waits_gets_the_time_it_asked_for_beside_the_pages() {
        let mut wait = Wait::lasting(120);
        assert_eq!(after(&mut wait, PAGE_STEPS + 1199, CALM), Turn::Wait);
        assert_eq!(wait.step(CALM), Turn::Silent);
    }

    #[test]
    fn the_users_time_is_not_the_pages_and_ends_too() {
        let mut wait = Wait::load();
        assert_eq!(after(&mut wait, USER_STEPS - 1, ASKING), Turn::Wait);
        assert_eq!(after(&mut wait, PAGE_STEPS - 1, LOADING), Turn::Wait);
        assert_eq!(wait.step(ASKING), Turn::Unanswered);
    }
}
