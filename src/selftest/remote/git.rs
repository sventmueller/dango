//! The fourth part of the `remote` scenario (phase 16, stage 4): the Git panel waits for the user's yes to running
//! programs on the server (E209), then shows the repository there, the status after a file was made, stages, commits
//! and pushes to the repository's `origin` with the server's credentials (E212). It needs the folder there to be a Git
//! repository with a remote `origin`; afterwards it sets the branch, `origin`, the configuration it touched and the
//! working tree back to how it found them.

use std::cell::Cell;
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_core::LockIgnoringPoison;
use ide_ui_git::selftest::{self as panel, Control};
use ide_ui_remote::Remote;
use objc2::rc::Retained;

use super::{CONNECT, SCENARIO};
use crate::selftest::helpers::wait_within;
use crate::selftest::{check, give_up};
use crate::window::{self, Panel, WindowController};

/// The commit message of the scenario's commit.
const MESSAGE: &str = "Dango self-test commit";
/// How often the scenario asks the panel to read git again while it waits for a change.
const READ_AGAIN: Duration = Duration::from_secs(1);

/// What the repository there was before the scenario, which it sets back afterwards.
const SNAPSHOT: &str = r#"b=$(git symbolic-ref --short HEAD 2>/dev/null) || exit 3
printf 'head %s\n' "$(git rev-parse HEAD)"
printf 'branch %s\n' "$b"
printf 'origin %s\n' "$(git ls-remote origin "refs/heads/$b" 2>/dev/null | cut -f1)"
git config "branch.$b.remote" >/dev/null && echo upstream
git rev-parse -q --verify "refs/remotes/origin/$b" >/dev/null && echo tracking
if ! git config user.email >/dev/null; then
  git config user.name 'Dango self-test' && git config user.email selftest@invalid && echo identity
fi
printf 'status %s\n' "$(git status --porcelain | cksum)""#;

/// The repository there as `SNAPSHOT` found it.
#[derive(Debug, Default)]
struct Before {
    head: String,
    branch: String,
    origin: String,
    upstream: bool,
    tracking: bool,
    identity: bool,
    status: String,
}

impl Before {
    fn parse(text: &str) -> Option<Before> {
        let mut before = Before::default();
        for line in text.lines() {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "head" => before.head = value.to_string(),
                "branch" => before.branch = value.to_string(),
                "origin" => before.origin = value.to_string(),
                "upstream" => before.upstream = true,
                "tracking" => before.tracking = true,
                "identity" => before.identity = true,
                "status" => before.status = value.to_string(),
                _ => {}
            }
        }
        (!before.head.is_empty() && !before.branch.is_empty()).then_some(before)
    }

    /// The script that sets the repository there back to this.
    fn restore(&self) -> String {
        let quote = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
        let (head, branch) = (quote(&self.head), quote(&self.branch));
        let mut script = format!("git reset -q --hard {head}\n");
        if self.origin.is_empty() {
            script.push_str(&format!("git push -q origin :refs/heads/{branch}\n"));
        } else {
            script.push_str(&format!(
                "git push -q --force origin {}:refs/heads/{branch}\n",
                quote(&self.origin)
            ));
        }
        if !self.upstream {
            script.push_str("git branch --unset-upstream 2>/dev/null\n");
        }
        if !self.tracking {
            script.push_str(&format!("git update-ref -d refs/remotes/origin/{branch}\n"));
        }
        if self.identity {
            script.push_str("git config --unset user.name;git config --unset user.email\n");
        }
        script.push_str(&format!(
            "printf '%s %s %s' \"$(git rev-parse HEAD)\" \"$(git ls-remote origin refs/heads/{branch} | cut -f1)\" \"$(git status --porcelain | cksum)\""
        ));
        script
    }
}

/// The Git steps in `remote`'s workspace, which `controller` shows, then `then`.
pub(super) fn run(controller: Retained<WindowController>, remote: Rc<Remote>, then: impl FnOnce() + 'static) {
    let symbols = window::enabled_symbols(&controller);
    check(
        "the Git panel is offered in a remote workspace",
        symbols.contains(&Panel::Git),
        format!("{symbols:?}"),
    );
    controller.activate_panel(Panel::Git);
    panel::open_panel(&*controller);
    let probe = controller.clone();
    wait_within(
        CONNECT,
        move || phase(&probe).is_some_and(|phase| phase != "Loading"),
        move |_| {
            let waits = phase(&controller);
            check(
                "before the user's yes no git runs there and the panel asks to run on the server",
                waits.as_deref() == Some("WaitsForServer"),
                format!("{waits:?}"),
            );
            remote.mirror().allow_running();
            let probe = controller.clone();
            wait_within(
                CONNECT,
                move || phase(&probe).is_some_and(|phase| phase == "Ready" || phase == "NotRepository"),
                move |_| {
                    let ready = phase(&controller);
                    check(
                        "after the yes the panel reads the repository there",
                        ready.as_deref() == Some("Ready"),
                        format!("{ready:?}, runs there {:?}", remote.mirror().runs_there()),
                    );
                    if ready.as_deref() != Some("Ready") {
                        return then();
                    }
                    script(&remote.clone(), SNAPSHOT.to_string(), move |found| {
                        let Some(before) = found.as_deref().and_then(Before::parse) else {
                            check("the repository there has a branch", false, format!("{found:?}"));
                            return then();
                        };
                        edited(controller, remote, Rc::new(before), then);
                    });
                },
            );
        },
    );
}

/// The panel's phase, by its name in the code.
fn phase(controller: &WindowController) -> Option<String> {
    panel::seen(controller).map(|seen| seen.phase)
}

/// Waits until `wanted` holds for what the panel shows, reading git again now and then, as no watcher of this Mac
/// sees a server's `.git`.
fn wait_for_panel(
    controller: Retained<WindowController>,
    wanted: impl Fn(&panel::Seen) -> bool + 'static,
    then: impl FnOnce(bool) + 'static,
) {
    let probe = controller;
    let last = Cell::new(Instant::now());
    wait_within(
        CONNECT,
        move || {
            if last.get().elapsed() > READ_AGAIN {
                last.set(Instant::now());
                ide_ui_git::refresh(&*probe);
            }
            panel::seen(&*probe).is_some_and(|seen| !seen.busy && wanted(&seen))
        },
        then,
    );
}

/// A new file there shows in the status, and is staged.
fn edited(
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    before: Rc<Before>,
    then: impl FnOnce() + 'static,
) {
    let name = format!("ide-selftest-{}-git.txt", std::process::id());
    let file = remote.base.join(&name);
    let mirror = remote.mirror();
    let made = file.clone();
    let queued = remote.store().lane().ask(
        move || mirror.create(&made, Some(b"committed by the remote self-test\n")),
        |_| {},
    );
    if queued.is_err() {
        return give_up(SCENARIO, "the workspace's queue takes a new file for the server");
    }
    let relative = PathBuf::from(&name);
    let wanted = relative.clone();
    wait_for_panel(
        controller.clone(),
        move |seen| seen.changes.contains(&wanted),
        move |shown| {
            check(
                "the status after editing shows the new file there",
                shown,
                format!("{:?}", panel::seen(&*controller).map(|seen| seen.changes)),
            );
            panel::stage(&*controller, &relative);
            let wanted = relative.clone();
            wait_for_panel(
                controller.clone(),
                move |seen| seen.staged.contains(&wanted),
                move |staged| {
                    check(
                        "staging runs there",
                        staged,
                        format!("{:?}", panel::seen(&*controller).map(|seen| seen.staged)),
                    );
                    committed(controller, remote, before, then);
                },
            );
        },
    );
}

/// The panel commits there and pushes to `origin`.
fn committed(
    controller: Retained<WindowController>,
    remote: Rc<Remote>,
    before: Rc<Before>,
    then: impl FnOnce() + 'static,
) {
    panel::commit(&*controller, MESSAGE);
    wait_for_panel(
        controller.clone(),
        |seen| seen.top.as_ref().is_some_and(|(subject, _)| subject == MESSAGE),
        move |done| {
            let seen = panel::seen(&*controller);
            check(
                "the commit runs there",
                done,
                format!("{:?}", seen.as_ref().map(|seen| (&seen.top, &seen.problem))),
            );
            panel::click(&*controller, Control::Push);
            wait_for_panel(
                controller.clone(),
                |seen| (seen.upstream.is_some() && seen.ahead_behind == Some((0, 0))) || seen.problem.is_some(),
                move |_| {
                    let seen = panel::seen(&*controller);
                    let pushed = format!(
                        "printf '%s %s' \"$(git rev-parse HEAD)\" \"$(git ls-remote origin refs/heads/{} | cut -f1)\"",
                        before.branch
                    );
                    script(&remote.clone(), pushed, move |found| {
                        let found = found.unwrap_or_default();
                        let mut heads = found.split(' ');
                        let (head, origin) = (heads.next().unwrap_or(""), heads.next().unwrap_or(""));
                        check(
                            "the push brings the commit to origin with the server's credentials",
                            !head.is_empty() && head != before.head && head == origin,
                            format!("{found:?}, {:?}", seen.map(|seen| (seen.upstream, seen.problem))),
                        );
                        restored(remote, &before, then);
                    });
                },
            );
        },
    );
}

/// Sets the repository there and its `origin` back.
fn restored(remote: Rc<Remote>, before: &Before, then: impl FnOnce() + 'static) {
    let expected = format!("{} {} {}", before.head, before.origin, before.status);
    script(&remote, before.restore(), move |found| {
        check(
            "the repository there and its origin are as before",
            found.as_deref() == Some(expected.as_str()),
            format!("{found:?}, wanted {expected:?}"),
        );
        then();
    });
}

/// Runs `body` in `/bin/sh` in the folder there on the workspace's queue; `answered` hears its standard output on the
/// main thread, `None` where it failed.
pub(super) fn script(remote: &Rc<Remote>, body: String, answered: impl FnOnce(Option<String>) + 'static) {
    let server = remote.mirror().git_server();
    let Some(dir) = server.there(&remote.base) else {
        return give_up(SCENARIO, "the copy knows its folder there");
    };
    let slot: Arc<Mutex<Option<Option<String>>>> = Arc::default();
    let put = slot.clone();
    let queued = remote.store().lane().ask(
        move || {
            let args = [OsString::from("-c"), OsString::from(body)];
            server.run(&ide_git::Job {
                dir: &dir,
                program: "/bin/sh",
                args: &args,
                env: &[],
                input: None,
                limit: Some(CONNECT),
                cancel: None,
                long: true,
                trace: false,
                forward_agent: false,
            })
        },
        move |result| {
            let out = match result {
                Some(Ok(ran)) if ran.code == 0 => Some(String::from_utf8_lossy(&ran.stdout).trim().to_string()),
                _ => None,
            };
            *put.lock_ignoring_poison() = Some(out);
        },
    );
    if queued.is_err() {
        return give_up(SCENARIO, "the workspace's queue takes a script for the server");
    }
    let probe = slot.clone();
    wait_within(
        CONNECT,
        move || probe.lock_ignoring_poison().is_some(),
        move |_| answered(slot.lock_ignoring_poison().take().flatten()),
    );
}
