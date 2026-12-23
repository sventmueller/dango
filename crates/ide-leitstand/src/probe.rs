//! The self-test's one way into the Leitstand: the scripted sessions and agent paths it plays instead of real ones,
//! and what it reads of orders, intake, sessions and the wake lock (R12), as plain data.

pub use crate::intake::selftest_probe::{issues_held, issues_taken, read_issues_now, reading_issues, takes_issues};
pub use crate::publish::selftest_probe::publish_now;
pub use crate::selftest_probe::{
    WakeLock, desk_answers, has_gates, hunks_read, order_ids, order_log, prompts_of, seed_logs, simulate_sleep,
    started_at, use_agents, use_script, use_scripts, wake_lock,
};
pub use crate::sessions::probe::{end_session, session_followers, session_found, start_scripted};
