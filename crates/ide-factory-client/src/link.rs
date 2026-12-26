//! One question to a factory in a server and its answer, with the paths of a remote workspace's copy moved both ways.

use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_agent_host::reach::Unreached;
use ide_leitstand::wire::Call;
use ide_remote::path_map::PathMap;
use ide_server_client::{AskError, Client, SessionOutcome};
use ide_wire::{Content, capability};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::Route;

/// How long the worker of a lane waits for one answer.
const ASK: Duration = Duration::from_secs(2);

/// A new id for a call that changes an order.
pub fn new_id() -> String {
    ide_thread::ThreadId::new().to_string()
}

/// The answer of the factory that `client` reaches to `call`, read as `T`, with the paths moved by `map` where it runs
/// on another machine; a call the server did not answer leaves open whether it took effect. One under an id of its own
/// ([`Call::once`]) runs at most once, so it may come again. A reason that asking again does not change is reported.
pub fn asked<T: DeserializeOwned>(
    client: &Client,
    map: Option<&PathMap>,
    call: &Call,
    wait: Duration,
) -> Result<T, Unreached> {
    let lost = |why: &dyn Display| {
        ide_core::diag::report(&format!("the factory's answer to {}", call.name()), why);
    };
    let not_understood = |error: serde_json::Error| {
        lost(&error);
        Unreached::Mismatch
    };
    let crossing = match map {
        Some(map) => outgoing(call, map).and_then(|call| Content::of(&call)),
        None => Content::of(call),
    };
    let answer = answer(client, &crossing.map_err(not_understood)?, wait, &lost)?;
    match map {
        Some(map) => incoming(&answer, map),
        None => answer.read(),
    }
    .map_err(not_understood)
}

/// The answer to `call` as it crossed; `lost` hears a reason that asking again does not change.
fn answer(client: &Client, call: &Content, wait: Duration, lost: &dyn Fn(&dyn Display)) -> Result<Content, Unreached> {
    let gone = |why: &dyn Display| {
        lost(why);
        Err(Unreached::Gone)
    };
    if call.once().is_some() {
        return match client.addon_once(capability::ORDERS, call, wait) {
            SessionOutcome::Answered(answer) => Ok(answer),
            SessionOutcome::Running | SessionOutcome::Unanswered | SessionOutcome::NotSent => {
                Err(Unreached::Unanswered)
            }
            SessionOutcome::Busy(_) => Err(Unreached::Unreachable),
            SessionOutcome::Unclear(why) => {
                lost(&why);
                Err(Unreached::Unknowable)
            }
            SessionOutcome::Absent => gone(&"the server has none"),
            SessionOutcome::Refused(why) | SessionOutcome::Untrusted(why) | SessionOutcome::Unreadable(why) => {
                gone(&why)
            }
            SessionOutcome::Unsupported(why) => gone(&why),
        };
    }
    match client.addon(capability::ORDERS, call, wait) {
        Ok(Some(answer)) => Ok(answer),
        Ok(None) => gone(&"the server has none"),
        Err(AskError::Expired | AskError::Closed | AskError::NotSent) => Err(Unreached::Unanswered),
        // It did not run now, which says nothing of what it was about.
        Err(AskError::Refused(why)) if why.passing => Err(Unreached::Unreachable),
        Err(AskError::Unsupported(why)) if why.is(ide_wire::refusal::UNKNOWN) => {
            lost(&why);
            Err(Unreached::Unsupported)
        }
        Err(error @ (AskError::Refused(_) | AskError::Unsupported(_) | AskError::Unreadable(_))) => gone(&error),
    }
}

impl Route {
    /// The answer of the factory there to `call`, with the paths as on this Mac.
    pub(crate) fn reply(&self, call: &Call) -> Result<Value, Unreached> {
        asked(&self.client, self.map.as_ref(), call, ASK)
    }
}

/// `call` with the paths of the copy as they are there.
pub fn outgoing(call: &impl Serialize, map: &PathMap) -> serde_json::Result<Value> {
    let mut value = serde_json::to_value(call)?;
    moved(&mut value, &|path| map.to_there(path));
    Ok(value)
}

/// The `answer` with the paths there as they are in the copy.
pub fn incoming<T: DeserializeOwned>(answer: &Content, map: &PathMap) -> serde_json::Result<T> {
    let mut value: Value = answer.read()?;
    moved(&mut value, &|path| map.to_here(path));
    serde_json::from_value(value)
}

/// Moves every text in `value` that is an absolute path `to` maps; others stay, as the orders' own words and the
/// paths outside the folder do.
pub fn moved(value: &mut Value, to: &dyn Fn(&Path) -> Option<PathBuf>) {
    match value {
        Value::String(text) if text.starts_with('/') => {
            if let Some(moved) = to(Path::new(text.as_str())).and_then(|path| path.to_str().map(str::to_owned)) {
                *text = moved;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| moved(item, to)),
        Value::Object(fields) => fields.values_mut().for_each(|field| moved(field, to)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, mpsc};

    use ide_server::factory::{Answer, Factory};

    use super::*;
    use crate::testing::factory_client;

    #[test]
    fn the_folders_paths_cross_both_ways_and_others_stay() {
        let map = PathMap::new("/copies/app", "/opt/app");
        let call = Call::Detail {
            root: PathBuf::from("/copies/app"),
            order: ide_factory::OrderId("o1".into()),
        };
        let text = outgoing(&call, &map).unwrap().to_string();
        assert!(text.contains("/opt/app") && !text.contains("/copies"), "{text}");
        let answer = Content::of(&["/opt/app/src/a.rs", "/home/me/.local/x", "fix /opt/app"]).unwrap();
        let answer: Vec<String> = incoming(&answer, &map).unwrap();
        assert_eq!(answer, ["/copies/app/src/a.rs", "/home/me/.local/x", "fix /opt/app"]);
    }

    /// A factory whose first answer waits until it is let go.
    struct Late {
        calls: Mutex<usize>,
        held: Mutex<mpsc::Receiver<()>>,
    }

    impl Factory for Late {
        fn call(&self, _call: Call, answer: Answer) {
            *self.calls.lock().unwrap() += 1;
            let _ = self.held.lock().unwrap().recv_timeout(Duration::from_secs(10));
            answer(Content::of(&"o7").ok());
        }

        fn client_left(&self, _client: u64) {}
    }

    #[test]
    fn a_call_that_changes_an_order_runs_once_though_its_answer_was_late() {
        let (let_go, held) = mpsc::channel();
        let late = Arc::new(Late {
            calls: Mutex::default(),
            held: Mutex::new(held),
        });
        let (_dir, client) = factory_client("fc-late", late.clone());
        let call = Call::StartDraft {
            root: "/work/app".into(),
            draft: ide_leitstand::model::draft::Draft::default(),
            once: new_id(),
        };
        let first = asked::<String>(&client, None, &call, Duration::from_millis(20));
        assert_eq!(first.err(), Some(Unreached::Unanswered));
        let_go.send(()).unwrap();
        let mut again = Err(Unreached::Unanswered);
        while again == Err(Unreached::Unanswered) {
            again = asked::<String>(&client, None, &call, Duration::from_secs(10));
        }
        assert_eq!(again, Ok("o7".to_owned()));
        let misread = asked::<u64>(&client, None, &call, Duration::from_secs(10));
        assert_eq!(misread, Err(Unreached::Mismatch));
        assert_eq!(*late.calls.lock().unwrap(), 1);
    }
}
