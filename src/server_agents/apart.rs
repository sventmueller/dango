//! Terminals that run in the app's server without a tab of its list: a restored view joins the one it showed while that
//! runs, any other opens its own under a key made before. Asked off the main thread, as [`super::tabbed`] does.

use std::sync::Arc;

use ide_core::lane::Step;
use ide_server::{AskError, Client};
use ide_ui_agent::Unreached;
use ide_wire::{Call, Reply, TerminalSpec};

use super::calls::{self, COMMAND, READ};

/// The server's terminal and its shell's process number, or why there is none.
pub(crate) type Joined = Result<Option<(u64, u32)>, Unreached>;

/// Joins the terminal `known` of `client`'s server while it runs, else opens one of `spec` under `key`, or none
/// without a spec, on a lane of its own; `done` hears it. Whether a lane took it.
pub(crate) fn terminal(
    client: Arc<Client>,
    known: Option<u64>,
    spec: Option<TerminalSpec>,
    key: String,
    done: impl FnOnce(Joined) + Send + 'static,
) -> bool {
    super::lane::alone(Box::new(move || asking(client, known, spec, key, done))).is_ok()
}

fn asking(
    client: Arc<Client>,
    known: Option<u64>,
    spec: Option<TerminalSpec>,
    key: String,
    done: impl FnOnce(Joined) + Send + 'static,
) -> Step {
    let mut known = known;
    let ask = move || {
        if let Some(id) = known {
            match running(client.ask(Call::Terminals, READ), id) {
                Ok(Some(pid)) => return Some(Ok(Some((id, pid)))),
                Ok(None) => known = None,
                Err(settled) => return settled.map(Err),
            }
        }
        let Some(spec) = spec.clone() else {
            return Some(Ok(None));
        };
        let opened = calls::settled(client.open_terminal(&key, spec, COMMAND));
        opened.map(|opened| opened.map(|opened| Some((opened.id, opened.pid))))
    };
    calls::asking(ask, done, calls::ASKS)
}

/// The shell of terminal `id` where `listed` shows it running, `None` where the server has it no more. Without a list
/// nobody knows, so nothing opens in its place: `Err(None)` while asking again may tell.
fn running(listed: Result<Reply, AskError>, id: u64) -> Result<Option<u32>, Option<Unreached>> {
    match listed {
        Ok(Reply::Terminals(list)) => Ok((list.terminals.iter())
            .find(|terminal| terminal.id == id && terminal.running)
            .map(|terminal| terminal.pid)),
        Err(AskError::Expired) => Err(None),
        Err(AskError::Refused(why)) if why.passing => Err(None),
        Err(AskError::NotSent | AskError::Closed) => Err(Some(Unreached::Unanswered)),
        _ => Err(Some(Unreached::Mismatch)),
    }
}

#[cfg(test)]
mod tests {
    use ide_wire::{TerminalList, TerminalProgram};

    use super::*;

    fn asked(client: &Arc<Client>, known: Option<u64>, spec: Option<&TerminalSpec>, key: &str) -> Joined {
        let (tell, heard) = std::sync::mpsc::channel();
        let step = asking(
            Arc::clone(client),
            known,
            spec.cloned(),
            key.to_owned(),
            move |joined| {
                let _ = tell.send(joined);
            },
        );
        super::super::calls::tests::through(step);
        heard.try_recv().expect("the ask settles")
    }

    #[test]
    fn a_restored_terminal_is_joined_while_it_runs_and_a_key_opens_one_once() {
        let (dir, hub, client) = super::super::tests::served("apart-terminal");
        let spec = TerminalSpec {
            program: TerminalProgram::Command {
                program: "/bin/cat".into(),
                args: Vec::new(),
            },
            cwd: dir.path().to_path_buf(),
            columns: 80,
            rows: 24,
            env: Vec::new(),
            shell_integration: false,
            ssh_integration: false,
            scrollback: 1000,
            name: None,
        };
        let (first, pid) = asked(&client, None, Some(&spec), "k1")
            .expect("answered")
            .expect("opened");
        assert_eq!(
            asked(&client, None, Some(&spec), "k1"),
            Ok(Some((first, pid))),
            "the same key"
        );
        assert_eq!(
            asked(&client, Some(first), None, "k2"),
            Ok(Some((first, pid))),
            "joined"
        );
        assert_eq!(
            asked(&client, Some(first + 1), None, "k3"),
            Ok(None),
            "gone, and none opened for it"
        );
        let (other, _) = asked(&client, Some(first + 1), Some(&spec), "k3")
            .expect("answered")
            .expect("opened");
        assert_ne!(other, first, "one the server has no more gives way to a new one");
        for id in [first, other] {
            client.call(Call::CloseTerminal { id }, READ).expect("closed");
        }
        drop(hub);
    }

    #[test]
    fn a_list_that_does_not_come_says_nothing_of_the_terminal() {
        let none = TerminalList {
            revision: 1,
            terminals: Vec::new(),
        };
        assert_eq!(running(Ok(Reply::Terminals(none)), 7), Ok(None));
        assert_eq!(running(Err(AskError::Expired), 7), Err(None), "asked again");
        for lost in [AskError::Closed, AskError::NotSent] {
            assert_eq!(running(Err(lost), 7), Err(Some(Unreached::Unanswered)));
        }
    }
}
