//! Which processes below a resting agent are only its git's file watcher (E452): Claude Code keeps a
//! `git … fsmonitor--daemon run` behind two shells for as long as it runs, which says nothing about work.

use std::collections::HashSet;

/// A process below an agent.
#[derive(Debug, Clone)]
pub(crate) struct Member {
    pub(crate) pid: u32,
    pub(crate) parent: u32,
    pub(crate) group: u32,
    /// Its short name, empty where the system did not tell.
    pub(crate) name: String,
}

/// The shells that may carry the watcher.
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "fish"];

/// git's global options that take their value as an argument of its own.
const WITH_VALUE: &[&str] = &[
    "-C",
    "-c",
    "--git-dir",
    "--work-tree",
    "--namespace",
    "--super-prefix",
    "--config-env",
    "--attr-source",
];

/// git's global options without a value, or with it after `=`.
const FLAGS: &[&str] = &[
    "-p",
    "--paginate",
    "-P",
    "--no-pager",
    "--no-replace-objects",
    "--no-lazy-fetch",
    "--no-optional-locks",
    "--no-advice",
    "--bare",
    "--literal-pathspecs",
    "--glob-pathspecs",
    "--noglob-pathspecs",
    "--icase-pathspecs",
];

impl Member {
    fn is_git(&self) -> bool {
        self.name == "git"
    }

    fn is_shell(&self) -> bool {
        SHELLS.contains(&self.name.trim_start_matches('-'))
    }
}

/// Whether `args` run git's file watcher: its subcommand past the global options is `fsmonitor--daemon`, told to
/// `run`. A global option this does not know makes it something else.
fn watches_files(args: &[String]) -> bool {
    let mut rest = args.iter().skip(1).map(String::as_str);
    while let Some(arg) = rest.next() {
        if WITH_VALUE.contains(&arg) {
            rest.next();
        } else if !arg.starts_with('-') {
            return arg == "fsmonitor--daemon" && rest.next() == Some("run");
        } else {
            let known = match arg.split_once('=') {
                Some((name, _)) => name == "--exec-path" || WITH_VALUE.contains(&name),
                None => FLAGS.contains(&arg),
            };
            if !known {
                return false;
            }
        }
    }
    false
}

/// Whether one of `members`, the processes below the agent `root`, works: it runs an agent's commands or leads a group
/// of its own, and is neither git's file watcher nor a shell that carries only that. `arguments` gives what a process
/// was started with, asked only where that decides; a process it does not tell of works.
pub(crate) fn works(root: u32, members: &[Member], arguments: impl FnMut(u32) -> Option<Vec<String>>) -> bool {
    let busy: Vec<&Member> = (members.iter())
        .filter(|member| member.group != root || crate::priority::runs_commands(&member.name))
        .collect();
    if busy.iter().any(|member| !member.is_git() && !member.is_shell()) {
        return true;
    }
    if busy.is_empty() {
        return false;
    }
    let watching = watching(members, arguments);
    busy.iter().any(|member| !watching.contains(&member.pid))
}

/// The file watchers among `members` and the shells that carry nothing else: one with a watcher below it and
/// nothing beside it but its own subshell, which waits without running anything.
fn watching(members: &[Member], mut arguments: impl FnMut(u32) -> Option<Vec<String>>) -> HashSet<u32> {
    let mut watching: HashSet<u32> = (members.iter())
        .filter(|member| member.is_git() && arguments(member.pid).is_some_and(|args| watches_files(&args)))
        .map(|member| member.pid)
        .collect();
    let below = |pid: u32| members.iter().filter(move |member| member.parent == pid);
    let carriers: Vec<&Member> = (members.iter())
        .filter(|member| member.is_shell() && below(member.pid).any(|child| watching.contains(&child.pid)))
        .collect();
    for carrier in carriers {
        let mut waiting = Vec::new();
        let only_that = below(carrier.pid).all(|child| {
            let mut waits = || {
                child.is_shell() && below(child.pid).next().is_none() && {
                    let args = arguments(child.pid);
                    args.is_some() && args == arguments(carrier.pid)
                }
            };
            watching.contains(&child.pid) || {
                let waits = waits();
                waiting.extend(waits.then_some(child.pid));
                waits
            }
        });
        if only_that {
            watching.insert(carrier.pid);
            watching.extend(waiting);
        }
    }
    watching
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGENT: u32 = 10;

    fn args(line: &[&str]) -> Vec<String> {
        line.iter().map(ToString::to_string).collect()
    }

    const WATCHER: &[&str] = &[
        "/opt/homebrew/bin/git",
        "-c",
        "core.alternateRefsCommand=f() { git --git-dir=\"$1\" for-each-ref; }; f",
        "--literal-pathspecs",
        "-c",
        "core.fsmonitor=",
        "fsmonitor--daemon",
        "run",
    ];
    const SHELL: &[&str] = &["/bin/sh", "-c", "\"$@\" & (read -r _) & wait", "sh", "git"];

    /// A process of the table: its number, parent, group and name, with its arguments.
    type Row<'a> = (u32, u32, u32, &'a str, Option<&'a [&'a str]>);

    fn works_with(rows: &[Row<'_>]) -> bool {
        let members: Vec<Member> = (rows.iter())
            .map(|&(pid, parent, group, name, _)| Member {
                pid,
                parent,
                group,
                name: name.to_owned(),
            })
            .collect();
        works(AGENT, &members, |pid| {
            let row = rows.iter().find(|row| row.0 == pid)?;
            row.4.map(args)
        })
    }

    /// Claude's watcher as it runs: a shell that leads a group, git, and the shell's own subshell.
    fn watcher() -> Vec<Row<'static>> {
        vec![
            (20, AGENT, 20, "bash", Some(SHELL)),
            (21, 20, 20, "git", Some(WATCHER)),
            (22, 20, 20, "bash", Some(SHELL)),
        ]
    }

    #[test]
    fn the_file_watcher_with_its_shells_and_the_agents_own_helpers_are_no_work() {
        let mut rows = watcher();
        rows.push((11, AGENT, AGENT, "node", None));
        assert!(!works_with(&rows));
        assert!(!works_with(&[(21, 1, 20, "git", Some(WATCHER))]), "its shells ended");
        assert!(!works_with(&[]));
    }

    #[test]
    fn whatever_else_a_shell_of_the_watcher_runs_is_work() {
        for more in [
            (23, 20, 20, "sleep", None),
            (23, 20, 20, "cargo", None),
            (23, 22, 20, "sleep", None),
            (23, 20, 20, "bash", Some(&["bash", "-c", "while :; do :; done"][..])),
            (23, 20, 20, "git", Some(&["git", "fetch"][..])),
            (23, AGENT, 23, "python3", None),
            (23, AGENT, AGENT, "zsh", Some(SHELL)),
        ] {
            let mut rows = watcher();
            rows.push(more);
            assert!(works_with(&rows), "{more:?}");
        }
    }

    #[test]
    fn a_shell_without_a_live_watcher_below_it_is_work() {
        let without_git: Vec<Row<'_>> = watcher().into_iter().filter(|row| row.0 != 21).collect();
        assert!(works_with(&without_git));
    }

    #[test]
    fn a_process_that_tells_no_arguments_is_work() {
        for hidden in [21, 22] {
            let mut rows = watcher();
            for row in rows.iter_mut().filter(|row| row.0 == hidden) {
                row.4 = None;
            }
            assert!(works_with(&rows), "{hidden}");
        }
    }

    #[test]
    fn arguments_are_read_only_where_they_decide() {
        let members = [
            Member {
                pid: 11,
                parent: AGENT,
                group: AGENT,
                name: "git".into(),
            },
            Member {
                pid: 12,
                parent: AGENT,
                group: 12,
                name: "cargo".into(),
            },
        ];
        let never = |pid: u32| -> Option<Vec<String>> { panic!("{pid} was asked") };
        assert!(!works(AGENT, &members[..1], never));
        assert!(works(AGENT, &members, never));
    }

    #[test]
    fn only_gits_own_subcommand_makes_a_watcher() {
        assert!(watches_files(&args(WATCHER)));
        assert!(watches_files(&args(&[
            "git",
            "-C",
            "/work",
            "--git-dir=/work/.git",
            "--no-pager",
            "fsmonitor--daemon",
            "run",
            "--ipc-threads=4",
        ])));
        for other in [
            &["git", "fsmonitor--daemon", "start"][..],
            &["git", "fsmonitor--daemon"],
            &["git", "-c", "fsmonitor--daemon", "run"],
            &["git", "grep", "fsmonitor--daemon", "run"],
            &["git", "commit", "-m", "fsmonitor--daemon run"],
            &["git", "--unknown", "fsmonitor--daemon", "run"],
            &["git"],
            &[],
        ] {
            assert!(!watches_files(&args(other)), "{other:?}");
        }
    }
}
