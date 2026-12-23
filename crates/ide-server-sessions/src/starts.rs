//! The start of a session in a server on a lane of its own: the session there that runs already is joined, else a new
//! one is started under a key, and a feed opened on it (E424, E428).

use std::collections::HashSet;
use std::sync::Arc;

use ide_agent_host::reach::Unreached;
use ide_server_client::Client;
use ide_session::{LaunchError, PortableLaunch};

use super::calls;
use super::lane::Step;
use super::mirror::Opening;
use super::way::Way;

/// The start of a session in a server as a worker found it.
pub(super) type Started = (calls::Start, Option<Result<Opening, Unreached>>);

/// The words for a start whose outcome stayed unclear: it is not made again, so no second agent runs (E428).
pub(super) fn unclear_start() -> LaunchError {
    LaunchError::Start(splat_i18n::t("Der Server hat zu lange nicht geantwortet.").to_owned())
}

/// Starts `launch` in `client`'s server under `key`, or joins the session there its `resume` names unless it is one of
/// `known`, and opens a feed under `feed`; `done` hears it. Each ask of the start is one step of the lane that runs it,
/// so one the server still makes is asked after after a pause (E424).
pub(super) fn start_there(
    client: Arc<Client>,
    launch: PortableLaunch,
    known: &HashSet<u64>,
    keys: (String, String),
    done: impl FnOnce(Started) + Send + 'static,
) -> Step {
    let (key, feed) = keys;
    let Some(resume) = launch.resume.clone() else {
        return start_new(client, launch, (key, feed), done);
    };
    let known = known.clone();
    calls::running_then(Arc::clone(&client), resume, move |running| match running {
        Ok(Some(there)) if !known.contains(&there) => opened_there(client, there, feed, done),
        Ok(_) => start_new(client, launch, (key, feed), done),
        Err(why) => {
            done((calls::Start::from(why), None));
            Step::Done
        }
    })
}

/// Starts `launch` in `client`'s server under the first of `keys`, as [`start_there`] does where none runs yet.
fn start_new(
    client: Arc<Client>,
    launch: PortableLaunch,
    (key, feed): (String, String),
    done: impl FnOnce(Started) + Send + 'static,
) -> Step {
    let asked = Arc::clone(&client);
    calls::asking_then(
        move || calls::start(&asked, &key, &launch),
        move |outcome| {
            let start = calls::started(outcome);
            match start {
                calls::Start::There(there) => opened_there(client, there, feed, done),
                start => {
                    done((start, None));
                    Step::Done
                }
            }
        },
        calls::ASKS,
    )
}

/// Opens a feed under `feed` on the session `there` in `client`'s server; `done` hears it.
pub(super) fn opened_there(
    client: Arc<Client>,
    there: u64,
    feed: String,
    done: impl FnOnce(Started) + Send + 'static,
) -> Step {
    calls::opening(
        client,
        move |way| calls::open(way, there, &feed),
        move |opened| {
            if let Err(why) = &opened {
                ide_core::diag::report("server", format!("a found session did not open: {why:?}"));
            }
            done((calls::Start::There(there), Some(opened)));
            Step::Done
        },
    )
}

/// Opens a feed of session `id` there under a new key, as a step of the lane that runs it; `done` hears its first batch.
pub fn open(way: Arc<dyn Way>, id: u64, done: impl FnOnce(Result<Opening, Unreached>) + Send + 'static) -> Step {
    let key = format!("feed-{}", ide_thread::ThreadId::new());
    let open = move |way: &dyn Way| calls::open(way, id, &key);
    calls::opening(way, open, move |opened| {
        done(opened);
        Step::Done
    })
}

/// The agent the server knows `launch` by, as it names a tab's.
pub(super) fn agent_of(launch: &PortableLaunch) -> &'static str {
    match launch.path {
        ide_session::PortablePath::Claude { .. } => ide_session::agents::CLAUDE,
        ide_session::PortablePath::Codex { .. } => ide_session::agents::CODEX,
        ide_session::PortablePath::OpenCode { .. } => ide_session::agents::OPENCODE_PRESET,
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_in_a_server_without_sessions_starts_there_or_is_refused_but_never_joins() {
        let (_dir, _hub, client) = crate::testing::served("sa-start");
        let launch = ide_session::Launch::new(
            ide_session::AgentPath::Scripted(ide_session::Script::new(Vec::new())),
            std::env::temp_dir(),
            Vec::new(),
            ide_session::UserChoices::default(),
        );
        let Some(portable) = launch.portable() else {
            return;
        };
        let (tell, heard) = std::sync::mpsc::channel();
        let keys = ("start-1".to_owned(), "feed-1".to_owned());
        let step = start_there(client, portable, &HashSet::new(), keys, move |(start, _)| {
            let _ = tell.send(!matches!(start, calls::Start::Unclear));
        });
        super::super::calls::tests::through(step);
        assert_eq!(
            heard.try_recv().ok(),
            Some(true),
            "a server that answers leaves no start unclear"
        );
    }
}
