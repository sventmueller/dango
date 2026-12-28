//! What an agent tells the user away from its thread: a notification of the server's, a few at a time.

use std::time::{Duration, Instant};

use ide_agent_host::notices::masked;
use ide_agent_host::notify::Notice;
use ide_companion::Device;
use ide_core::LockRepairing;
use ide_mcp::link::Reason;
use splat_i18n::tf;

use super::calls::{Call, Who};
use crate::hub::Hub;

/// The most characters of a notification.
const LONGEST: usize = 300;
/// How many notifications one agent sends in [`WITHIN`].
const MOST: usize = 3;
const WITHIN: Duration = Duration::from_secs(10 * 60);

/// Notes one more notification of `agent` at `now`, unless it sent its share already.
fn may(sent: &mut Vec<(String, Instant)>, agent: &str, now: Instant) -> bool {
    sent.retain(|(_, at)| now.duration_since(*at) < WITHIN);
    if sent.iter().filter(|(by, _)| by == agent).count() >= MOST {
        return false;
    }
    sent.push((agent.to_owned(), now));
    true
}

pub(super) fn run(hub: &Hub, call: &Call, who: &Who) -> Result<String, Reason> {
    if hub.companion().identity().device == Device::Linux {
        return Err(
            "This server has no notifications; write it into your answer, which the user reads in the thread.".into(),
        );
    }
    let text = call.text("text").split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text.chars().count() > LONGEST {
        return Err(Reason::from(format!("A notification has 1 to {LONGEST} characters.")));
    }
    let mut told = hub
        .tool_server()
        .told
        .lock_repairing("the notifications of agents", |_| {});
    if !may(&mut told, &who.key, Instant::now()) {
        return Err(Reason::from(format!(
            "You sent {MOST} notifications in the last ten minutes; write the rest into your answer."
        )));
    }
    drop(told);
    hub.agents().post_notice(&Notice {
        key: format!("told {}", who.key),
        title: tf("Nachricht von „{}“", &[&who.name]),
        body: masked(text),
    });
    Ok("The user gets the notification, if they allow the app any.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_agent_sends_a_few_notifications_at_a_time() {
        let (mut sent, start) = (Vec::new(), Instant::now());
        for _ in 0..MOST {
            assert!(may(&mut sent, "a", start));
        }
        assert!(!may(&mut sent, "a", start));
        assert!(may(&mut sent, "b", start), "another agent has its own share");
        assert!(may(&mut sent, "a", start + WITHIN), "later again");
    }
}
