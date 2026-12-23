//! `restart-if-idle`: has an outdated server restart with the installed program in one step if nothing runs in it
//! (E454). A command of its own rather than a word after `restart`, which older programs would ignore and restart by
//! force; they answer this one with their usage, which tells the app to look and restart in two steps.

use std::time::{Duration, Instant};

use ide_server::{AskError, Client, ConnectError, handover};
use ide_wire::{Call, Endpoint, Reply, Status, refusal};

use crate::cli_error::CliError;
use crate::reach::{ASK, ask_older, connect, status_of, wait_for_server};
use crate::service;

/// The command.
pub(crate) const IF_IDLE: &str = "restart-if-idle";

/// How long the server that agreed may take to go, its orders' logs written.
const GOING: Duration = Duration::from_secs(40);

/// What the command prints, as the app reads it.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    /// The installed program serves now.
    Restarted,
    /// It did not restart, as its status tells work runs in it or that it cannot tell.
    Busy(Box<Status>),
}

pub(crate) fn if_idle(endpoint: &Endpoint) -> Result<(), CliError> {
    println!("{}", if_idle_at(endpoint, service::start)?);
    Ok(())
}

/// What `restart-if-idle` prints of the server at `endpoint`, where `start` starts the installed program.
pub(crate) fn if_idle_at(
    endpoint: &Endpoint,
    start: impl FnOnce() -> Result<(), CliError>,
) -> Result<String, CliError> {
    let outcome = match connect(endpoint) {
        Err(CliError::NoServer(ConnectError::Older(status))) => older(endpoint, &status.instance, start),
        Err(CliError::NoServer(ConnectError::Unreachable(_))) => started(endpoint, start),
        // It runs and cannot say now what runs in it, so nothing may end it (E454).
        Err(CliError::NoServer(error)) if !error.is_of_another_version() => Ok(Outcome::Busy(Box::new(Status {
            unknown: true,
            ..Status::default()
        }))),
        Err(error) => Err(error),
        Ok(client) => asked(endpoint, client, start),
    }?;
    Ok(serde_json::to_string(&outcome)?)
}

fn asked(
    endpoint: &Endpoint,
    client: Client,
    start: impl FnOnce() -> Result<(), CliError>,
) -> Result<Outcome, CliError> {
    let instance = client.welcome().instance.clone();
    match client.ask(Call::Restart { if_idle: true }, ASK) {
        Ok(Reply::Done) => {
            drop(client);
            follow(endpoint, &instance, start)
        }
        Err(AskError::Refused(why)) if why.is(refusal::IN_USE) => Ok(Outcome::Busy(Box::new(status_of(&client)?))),
        Ok(_) => Err(CliError::Unexpected),
        Err(error) => Err(CliError::Call(error.into())),
    }
}

/// [`asked`] of a server of 1.0.48, whose `instance` goes once it agreed.
fn older(
    endpoint: &Endpoint,
    instance: &str,
    start: impl FnOnce() -> Result<(), CliError>,
) -> Result<Outcome, CliError> {
    match ask_older(endpoint, &handover::Ask::RestartIfIdle)? {
        Some(status) => Ok(Outcome::Busy(Box::new(status))),
        None => follow(endpoint, instance, start),
    }
}

/// Waits until the server `instance`, which agreed to restart, is gone, and starts the installed program unless
/// another answers by then: a server outside systemd would start the program it was started from, which the update
/// removed.
fn follow(
    endpoint: &Endpoint,
    instance: &str,
    start: impl FnOnce() -> Result<(), CliError>,
) -> Result<Outcome, CliError> {
    let until = Instant::now() + GOING;
    loop {
        match connect(endpoint) {
            Err(CliError::NoServer(ConnectError::Unreachable(_))) => break,
            Ok(client) if client.welcome().instance != instance => return Ok(Outcome::Restarted),
            _ if Instant::now() >= until => return Err(CliError::NotEnded),
            // One that takes connections and ends them is still going, so its place is not free yet.
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    started(endpoint, start)
}

/// Starts the installed program at `endpoint`, where none answers, and waits for it.
fn started(endpoint: &Endpoint, start: impl FnOnce() -> Result<(), CliError>) -> Result<Outcome, CliError> {
    start()?;
    wait_for_server(|| connect(endpoint)).map(|_| Outcome::Restarted)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ide_core::testing::Scratch;
    use ide_server::{Hub, Running};

    use super::*;
    use crate::tests::{not_started, said};

    /// Serves a hub in `dir` whose factory runs `orders`, `None` one that never answers; its end drops the endpoint's
    /// lock, as the process's end would.
    fn served(dir: &Scratch, orders: Option<Vec<String>>) -> (Endpoint, std::sync::mpsc::Receiver<ide_server::Ending>) {
        let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let (hub, end) = hub(orders);
        ide_server::serve(endpoint.listen().unwrap(), hub).unwrap();
        (endpoint, end)
    }

    /// The hub of [`served`], and what hears how it ends.
    fn hub(orders: Option<Vec<String>>) -> (Arc<Hub>, std::sync::mpsc::Receiver<ide_server::Ending>) {
        struct Orders(Option<Vec<String>>);
        impl ide_server::factory::Factory for Orders {
            fn call(&self, _: ide_leitstand::wire::Call, answer: ide_server::factory::Answer) {
                answer(None);
            }
            fn client_left(&self, _: u64) {}
            fn running(&self, answer: Box<dyn FnOnce(Vec<String>) + Send>) {
                if let Some(orders) = &self.0 {
                    answer(orders.clone());
                }
            }
        }
        let (ended, end) = std::sync::mpsc::channel();
        let hub = Hub::new("9.9.9", move |ending| {
            let _ = ended.send(ending);
        });
        hub.set_factory(Arc::new(Orders(orders)));
        (hub, end)
    }

    #[test]
    fn a_server_that_does_not_greet_at_first_is_not_ended() {
        let dir = Scratch::new("cli-restart-silent");
        let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let listening = endpoint.listen().unwrap();
        let (hub, end) = hub(Some(vec!["Build".into()]));
        let server = std::thread::spawn(move || {
            // The hello, and the look whether an older server ended the connection on it.
            for _ in 0..2 {
                drop(listening.listener.accept().unwrap());
            }
            ide_server::serve(listening, hub).unwrap();
        });
        let printed = said(if_idle_at(&endpoint, not_started)).unwrap();
        server.join().unwrap();
        assert!(
            printed.starts_with(r#"{"busy":"#) && printed.contains(r#""unsure":true"#),
            "{printed}"
        );
        assert!(connect(&endpoint).is_ok(), "it goes on");
        assert!(end.try_recv().is_err());
    }

    #[test]
    fn the_installed_program_starts_where_no_server_runs() {
        let dir = Scratch::new("cli-restart-none");
        let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let outcome = said(if_idle_at(&endpoint, || crate::tests::serve_in(dir.path(), &endpoint)));
        assert_eq!(outcome.as_deref(), Ok(r#""restarted""#));
    }

    #[test]
    fn a_server_with_work_or_one_that_cannot_tell_stays_and_says_so() {
        let dir = Scratch::new("cli-restart-busy");
        let (endpoint, end) = served(&dir, Some(vec!["Build".into()]));
        let printed = said(if_idle_at(&endpoint, not_started)).unwrap();
        assert!(printed.starts_with(r#"{"busy":"#), "{printed}");
        assert!(printed.contains(r#""work":["Build"]"#), "{printed}");
        assert!(end.try_recv().is_err());

        let dir = Scratch::new("cli-restart-unknown");
        let (endpoint, end) = served(&dir, None);
        let printed = said(if_idle_at(&endpoint, not_started)).unwrap();
        assert!(printed.contains(r#""unsure":true"#), "{printed}");
        assert!(end.try_recv().is_err(), "no answer is not idle (E454)");
        assert!(
            !Running {
                unknown: true,
                ..Running::default()
            }
            .is_idle()
        );
    }

    /// Serves a server of 1.0.48 in `dir` in which `running` runs, until it was asked to restart.
    fn older_at(dir: &Scratch, running: &[&str]) -> Endpoint {
        let endpoint = Endpoint::new(&dir.path().join("s"), &dir.path().join("f"));
        let listening = endpoint.listen().unwrap();
        let running: Vec<String> = running.iter().map(|name| (*name).to_owned()).collect();
        std::thread::spawn(move || {
            let accept = || listening.listener.accept().map(|(stream, _)| stream);
            for stream in ide_core::accept::connections("the older server of a test", || false, accept) {
                let heard = ide_wire::handover::testing::serve(stream, running.clone()).unwrap();
                if running.is_empty() && heard.iter().any(|call| call == "restart_if_idle") {
                    return;
                }
            }
        });
        endpoint
    }

    #[test]
    fn a_server_of_1_0_48_restarts_if_idle_and_stays_with_its_work() {
        let dir = Scratch::new("cli-older-busy");
        let endpoint = older_at(&dir, &["Build"]);
        let printed = said(if_idle_at(&endpoint, not_started)).unwrap();
        assert!(
            printed.starts_with(r#"{"busy":"#) && printed.contains(r#""work":["Build"]"#),
            "{printed}"
        );

        let dir = Scratch::new("cli-older-idle");
        let endpoint = older_at(&dir, &[]);
        let outcome = said(if_idle_at(&endpoint, || crate::tests::serve_in(dir.path(), &endpoint)));
        assert_eq!(outcome.as_deref(), Ok(r#""restarted""#));
    }

    #[test]
    fn a_server_that_agreed_is_followed_by_the_installed_program() {
        let dir = Scratch::new("cli-restart-follow");
        let (endpoint, _end) = served(&dir, Some(Vec::new()));
        let client = connect(&endpoint).unwrap();
        let other = follow(&endpoint, "an earlier one", not_started);
        assert!(matches!(other, Ok(Outcome::Restarted)), "another one answers already");
        drop(client);
        let nowhere = Scratch::new("cli-restart-gone");
        let gone = Endpoint::new(&nowhere.path().join("s"), &nowhere.path().join("f"));
        let started = follow(&gone, "i", || crate::tests::serve_in(nowhere.path(), &gone));
        assert!(matches!(started, Ok(Outcome::Restarted)));
    }
}
