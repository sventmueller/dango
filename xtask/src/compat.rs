//! `cargo xtask compat` (docs/development.md): a server and a client of different builds work together (E486). It
//! builds the program `crates/ide-server/examples/compat` from this checkout and, as it was released, from that of the
//! newest release and of the oldest one of the last 12 months, and runs the client of each against the server of the
//! other: as they are, with one optional name after the other taken away from either side, with one method after the
//! other the server does not know, and with either side saying what a later release may add. With the last release before protocol 6 it checks only the handover (E487).
//!
//! Everything a run touches lies in a scratch folder of its own, and the programs get an environment of their own.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::*;

/// The program of a release before protocol 6.
const HANDOVER: &str = include_str!("../compat/handover.rs");

/// What only a checkout that speaks protocol 6 or later has.
const PROTOCOL_DIR: &str = "crates/ide-server/tests/protocol/";

/// How old a release may be that still works with this build.
const KEPT_FOR: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// Tells the client that the server may know less than it does.
const OLDER: &str = "--server-is-older";

/// How many pairs of programs run at once.
const AT_ONCE: usize = 4;

/// How long a server may take to end once it agreed to.
const ENDING: Duration = Duration::from_secs(20);

/// How long a server may take to serve.
const STARTING: Duration = Duration::from_secs(60);

/// How long one client may take for all its steps, each of which has a limit of its own.
const SCRIPT: Duration = Duration::from_secs(5 * 60);

/// What a run checks, by revision.
#[derive(Debug, PartialEq)]
struct Plan {
    /// The releases that take the other side one after the other; none where this build takes both.
    releases: Vec<String>,
    /// The release before protocol 6 whose server is handed over.
    older: Option<String>,
    /// Whether this build and the other side, or this build alone, go through the script.
    pairs: bool,
}

pub(crate) fn compat(args: &[String]) -> Result<(), String> {
    let wanted = match args {
        [] => None,
        [rev] if !rev.starts_with('-') => Some(rev.as_str()),
        _ => return Err(USAGE.into()),
    };
    let sh = &mut System;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let plan = plan(sh, &root(), wanted, now)?;
    let place = target_dir().join("compat");
    let ours = build_ours(sh, &place)?;
    let scratch = Scratch::new()?;
    if let Some(older) = &plan.older {
        let theirs = build_at(sh, &place, older, false)?;
        println!("\nhandover with {older}");
        hand_over(&scratch, &ours, &theirs)?;
    }
    if !plan.pairs {
        return Ok(());
    }
    if plan.releases.is_empty() {
        println!("\nno release speaks protocol 6 yet, so this build is both sides");
        return check_pair(&scratch, &ours, &ours, None).map(drop);
    }
    for release in &plan.releases {
        let theirs = build_at(sh, &place, release, true)?;
        println!("\na client of {release} with a server of this build");
        let known = check_pair(&scratch, &theirs, &ours, None)?.steps("ok");
        println!("\na client of this build with a server of {release}");
        let ran = check_pair(&scratch, &ours, &theirs, Some(&known))?;
        for step in ran.steps("ok").difference(&known) {
            println!("  left  {step}: the client of {release} does not do this");
        }
    }
    Ok(())
}

/// What to check in the checkout in `dir` at `now`, the time since 1970: the revision `wanted`, else its newest release,
/// the oldest one that still has to work with this build, and the newest one from before protocol 6.
fn plan(sh: &mut dyn Shell, dir: &Path, wanted: Option<&str>, now: Duration) -> Result<Plan, String> {
    let speaks = |sh: &mut dyn Shell, rev: &str| -> Result<bool, String> {
        let listed = sh.stdout(git(dir).args(["ls-tree", "--name-only", rev, PROTOCOL_DIR]))?;
        Ok(!listed.trim().is_empty())
    };
    if let Some(rev) = wanted {
        let pairs = speaks(sh, rev)?;
        let rev = rev.to_owned();
        let (releases, older) = if pairs {
            (vec![rev], None)
        } else {
            (Vec::new(), Some(rev))
        };
        return Ok(Plan { releases, older, pairs });
    }
    let listed = sh.stdout(git(dir).args([
        "for-each-ref",
        "--sort=-v:refname",
        "--format=%(refname:strip=2) %(creatordate:unix)",
        "refs/tags/v*",
    ]))?;
    if listed.trim().is_empty() {
        return Err("no release has a tag here to run this build against: run git fetch --tags origin".into());
    }
    let mut plan = Plan {
        releases: Vec::new(),
        older: None,
        pairs: true,
    };
    let mut oldest = None;
    for line in listed.lines() {
        let (tag, made) = line
            .split_once(' ')
            .ok_or_else(|| format!("git lists the tag {line:?}"))?;
        if !speaks(sh, tag)? {
            plan.older = Some(tag.to_owned());
            break;
        }
        let made = made.parse().map_err(|_| format!("git gives {tag} the time {made:?}"))?;
        if plan.releases.is_empty() {
            plan.releases.push(tag.to_owned());
        } else if now.saturating_sub(Duration::from_secs(made)) <= KEPT_FOR {
            oldest = Some(tag.to_owned());
        }
    }
    plan.releases.extend(oldest);
    Ok(plan)
}

fn git(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir).args(["-c", "core.hooksPath=/dev/null"]);
    cmd
}

/// Builds this checkout's program and gives a copy of it in `place`.
fn build_ours(sh: &mut dyn Shell, place: &Path) -> Result<PathBuf, String> {
    build(sh, &root(), &target_dir(), "compat")?;
    kept(place, &target_dir(), "compat", "this")
}

fn build(sh: &mut dyn Shell, dir: &Path, target: &Path, example: &str) -> Result<(), String> {
    let mut cmd = Command::new("cargo");
    cmd.args(["build", "--package", "ide-server", "--example", example, "--target-dir"])
        .arg(target)
        .current_dir(dir);
    sh.run(&mut cmd)
}

/// A copy in `place` of the built `example`, named after `build`, as the next build writes to the same file.
fn kept(place: &Path, target: &Path, example: &str, build: &str) -> Result<PathBuf, String> {
    let programs = place.join("programs");
    files::create_dir_all(&programs)?;
    let program = programs.join(build.replace('/', "-"));
    // A new file, as macOS refuses to run a signed program whose file was written over.
    if program.exists() {
        files::remove_file(&program)?;
    }
    files::copy(target.join("debug/examples").join(example), &program)?;
    Ok(program)
}

/// Checks `rev` out below `place` and builds its own program, or the one for the handover where it does not `speak`
/// protocol 6.
fn build_at(sh: &mut dyn Shell, place: &Path, rev: &str, speaks: bool) -> Result<PathBuf, String> {
    let dir = checkout(sh, place, rev)?;
    let target = place.join("build");
    if !speaks {
        let examples = dir.join("crates/ide-server/examples");
        files::create_dir_all(&examples)?;
        files::write(examples.join("handover.rs"), HANDOVER)?;
        build(sh, &dir, &target, "handover")?;
        return kept(place, &target, "handover", rev);
    }
    build(sh, &dir, &target, "compat")?;
    kept(place, &target, "compat", rev)
}

/// The checkout of `rev` below `place`, beside links to the siblings its crates come from by path (E14).
fn checkout(sh: &mut dyn Shell, place: &Path, rev: &str) -> Result<PathBuf, String> {
    files::create_dir_all(place)?;
    for name in seal::SIBLINGS {
        let link = place.join(name);
        if !link.exists() {
            let there = std::fs::canonicalize(root().join("..").join(name)).map_err(|e| format!("../{name}: {e}"))?;
            std::os::unix::fs::symlink(there, &link).map_err(|e| format!("{}: {e}", link.display()))?;
        }
    }
    let name = format!("{rev}^{{commit}}");
    let commit = sh.stdout(git(&root()).args(["rev-parse", "--verify", &name]))?;
    let dir = place.join(rev.replace('/', "-"));
    let mut cmd = if dir.join(".git").exists() {
        let mut cmd = git(&dir);
        cmd.args(["checkout", "--quiet", "--force", "--detach"]);
        cmd
    } else {
        let mut cmd = git(&root());
        cmd.args(["worktree", "add", "--quiet", "--force", "--detach"])
            .arg(&dir);
        cmd
    };
    sh.run(cmd.arg(commit.trim()))?;
    Ok(dir)
}

/// A folder for the runs, gone with this.
struct Scratch {
    dir: PathBuf,
    runs: AtomicUsize,
}

impl Scratch {
    fn new() -> Result<Scratch, String> {
        let dir = std::env::temp_dir().join(format!("compat-{}", std::process::id()));
        files::create_private_dir(&dir)?;
        let runs = AtomicUsize::new(0);
        Ok(Scratch { dir, runs })
    }

    /// A new folder for one server and its clients.
    fn run(&self) -> Result<PathBuf, String> {
        let dir = self.dir.join(self.runs.fetch_add(1, Ordering::Relaxed).to_string());
        files::create_dir_all(dir.join("home"))?;
        Ok(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// `program` doing `what` in `dir` with nothing of the user's: no environment, home, shell or temporary folder.
fn program(program: &Path, what: &str, dir: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.arg(what)
        .arg(dir)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("SHELL", "/bin/sh")
        .env("HOME", dir.join("home"))
        .env("TMPDIR", dir)
        .current_dir(dir)
        .stdin(Stdio::null());
    cmd
}

/// A server in a process of its own, ended with this.
struct Server {
    child: Child,
    dir: PathBuf,
}

impl Server {
    /// Starts `build`'s server in `dir` and waits until it serves.
    fn start(build: &Path, dir: &Path) -> Result<Server, String> {
        Server::start_within(build, dir, STARTING)
    }

    fn start_within(build: &Path, dir: &Path, limit: Duration) -> Result<Server, String> {
        let log = std::fs::File::options()
            .create(true)
            .append(true)
            .open(dir.join("server.log"))
            .map_err(|e| e.to_string())?;
        let said = dir.join("server.out");
        let child = program(build, "serve", dir)
            .stdout(output_file(&said)?)
            .stderr(log)
            .spawn()
            .map_err(|e| format!("{}: {e}", build.display()))?;
        let mut server = Server {
            child,
            dir: dir.to_path_buf(),
        };
        let deadline = Instant::now() + limit;
        loop {
            // Asked before the file is read, so nothing an ended server wrote is missed.
            let ended = server.child.try_wait().map_err(|e| e.to_string())?.is_some();
            let line = files::read_to_string(&said)?;
            if line.starts_with("serves ") && line.contains('\n') {
                return Ok(server);
            }
            if ended || line.contains('\n') {
                return Err(format!("the server does not serve: {line}{}", server.log()));
            }
            if Instant::now() > deadline {
                return Err(format!(
                    "the server does not serve after {limit:?}: {line}{}",
                    server.log()
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// What the server printed after it said that it serves.
    fn said(&self) -> String {
        let said = std::fs::read_to_string(self.dir.join("server.out")).unwrap_or_default();
        said.lines().skip(1).map(|line| format!("{line}\n")).collect()
    }

    fn log(&self) -> String {
        let log = std::fs::read_to_string(self.dir.join("server.log")).unwrap_or_default();
        // A debug build notes every flush to the disk there.
        let lines = log.lines().filter(|line| !line.starts_with("main thread blocks"));
        lines.map(|line| format!("{line}\n")).collect()
    }

    /// Waits until the server ended by itself.
    fn ended(mut self) -> Result<(), String> {
        match wait(&mut self.child, ENDING)? {
            Some(_) => Ok(()),
            None => Err("the server agreed to end and still runs".into()),
        }
    }
}

/// Waits until `child` ended; `None` once `limit` passed.
fn wait(child: &mut Child, limit: Duration) -> Result<Option<ExitStatus>, String> {
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            None if Instant::now() <= deadline => std::thread::sleep(Duration::from_millis(20)),
            status => return Ok(status),
        }
    }
}

/// A new file at `path` for a program's output: what it started may hold its output open after its end, which a reader
/// of a pipe would wait for.
fn output_file(path: &Path) -> Result<std::fs::File, String> {
    std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What a client printed, and whether it did all it should.
struct Ran {
    good: bool,
    said: String,
}

impl Ran {
    /// The rest of each line that begins with `word`.
    fn lines<'a>(&'a self, word: &str) -> impl Iterator<Item = &'a str> {
        let word = format!("{word} ");
        (self.said.lines()).filter_map(move |line| line.strip_prefix(&word))
    }

    /// The steps that went as `word` says, without what each tells behind its name.
    fn steps(&self, word: &str) -> BTreeSet<String> {
        self.lines(word).map(|line| step_of(line).to_owned()).collect()
    }

    /// The words behind the line that begins with `word`.
    fn words(&self, word: &str) -> Vec<String> {
        let words = self.lines(word).flat_map(str::split_whitespace);
        words.map(str::to_owned).collect()
    }
}

/// The step that `line` tells of.
fn step_of(line: &str) -> &str {
    line.split(": ").next().unwrap_or(line)
}

/// Runs `build`'s client doing `what` in `dir` with the options `lacks`.
fn ran(build: &Path, what: &str, dir: &Path, lacks: &[&str]) -> Result<Ran, String> {
    ran_within(program(build, what, dir).args(lacks), dir, SCRIPT)
}

/// Runs `cmd` with its output in `dir` and ends it once `limit` passed.
fn ran_within(cmd: &mut Command, dir: &Path, limit: Duration) -> Result<Ran, String> {
    let files = ["client.out", "client.err"].map(|name| dir.join(name));
    let mut child = cmd
        .stdout(output_file(&files[0])?)
        .stderr(output_file(&files[1])?)
        .spawn()
        .map_err(|e| format!("{cmd:?}: {e}"))?;
    let ended = wait(&mut child, limit);
    if !matches!(ended, Ok(Some(_))) {
        let _ = child.kill();
        let _ = child.wait();
    }
    let mut said = String::new();
    for file in &files {
        said.push_str(&String::from_utf8_lossy(&files::read(file)?));
    }
    let status = ended?;
    if status.is_none() {
        said.push_str(&format!("\nthe client still ran after {limit:?} and was ended\n"));
    }
    Ok(Ran {
        good: status.is_some_and(|status| status.success()),
        said,
    })
}

/// What the restarted server of 1.0.50 says when it gives up at once, as the lock of the process it replaced may
/// still be held a moment; later servers wait for it.
const RESTART_TOO_SOON: &str = "failed listening: another server runs";

/// One run of `client`'s script against a fresh server of `server`, with the options `lacks`; a run that failed only
/// because the restarted server gave up too soon runs once more.
fn script(scratch: &Scratch, client: &Path, server: &Path, lacks: &[&str]) -> Result<Ran, String> {
    match script_once(scratch, client, server, lacks) {
        Err(why) if why.contains(RESTART_TOO_SOON) => script_once(scratch, client, server, lacks),
        ran => ran,
    }
}

fn script_once(scratch: &Scratch, client: &Path, server: &Path, lacks: &[&str]) -> Result<Ran, String> {
    let dir = scratch.run()?;
    let serving = Server::start(server, &dir)?;
    let ran = ran(client, "connect", &dir, lacks)?;
    if ran.good {
        return Ok(ran);
    }
    let what = if lacks.is_empty() {
        "as they are"
    } else {
        &lacks.join(" ")
    };
    Err(format!("{what}:\n{}{}{}", ran.said, serving.said(), serving.log()))
}

/// Runs the script of `client` against `server` as they are, which it returns, then once for everything that may be
/// missing and once with either side newer than it is. An older server comes with the steps its own client takes with this build, `known`; only others may need
/// what it does not know.
fn check_pair(
    scratch: &Scratch,
    client: &Path,
    server: &Path,
    known: Option<&BTreeSet<String>>,
) -> Result<Ran, String> {
    let older = known.map(|_| OLDER);
    let plain = script(scratch, client, server, &older.into_iter().collect::<Vec<_>>())?;
    for step in plain.lines("ok") {
        println!("  ok    {step}");
    }
    for step in plain.lines("left") {
        println!("  left  {step}");
    }
    if plain.steps("ok").is_empty() {
        return Err(format!("the client names no step it took:\n{}", plain.said));
    }
    let lost = lost(&plain, known);
    if !lost.is_empty() {
        return Err(format!(
            "the older server's own client does this and this build's cannot: {}",
            lost.join(", ")
        ));
    }
    let runs = Mutex::new(missing(&plain));
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|threads| {
        for _ in 0..AT_ONCE {
            threads.spawn(|| {
                while let Some((option, name)) = next(&runs) {
                    let lacks: Vec<&str> = older.into_iter().chain([option, name.as_str()]).collect();
                    match script(scratch, client, server, &lacks) {
                        Ok(ran) => println!("{}", line(option, &name, &ran)),
                        Err(why) => failed.lock().unwrap_or_else(PoisonError::into_inner).push(why),
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap_or_else(PoisonError::into_inner);
    if failed.is_empty() {
        Ok(plain)
    } else {
        Err(failed.join("\n\n"))
    }
}

/// The `known` steps `plain` did not take, whether it left them out or no longer has them.
fn lost(plain: &Ran, known: Option<&BTreeSet<String>>) -> Vec<String> {
    let taken = plain.steps("ok");
    known.map_or_else(Vec::new, |known| known.difference(&taken).cloned().collect())
}

fn next(runs: &Mutex<VecDeque<(&'static str, String)>>) -> Option<(&'static str, String)> {
    runs.lock().unwrap_or_else(PoisonError::into_inner).pop_front()
}

/// Every other way to run the script that `plain` ran: without each name a side gave, without each method the client
/// called but the handshake, without which there is no connection, and with either side of a later release.
fn missing(plain: &Ran) -> VecDeque<(&'static str, String)> {
    let of = |option, names: Vec<String>| names.into_iter().map(move |name| (option, name));
    of("--client-lacks", plain.words("client names"))
        .chain(of("--server-lacks", plain.words("server names")))
        .chain(of("--server-refuses", plain.words("asked")))
        .filter(|(_, name)| name != "connection/hello")
        .chain(["client", "server"].map(|side| ("--newer", side.to_owned())))
        .collect()
}

/// What a run that went well with something missing shows.
fn line(option: &str, name: &str, ran: &Ran) -> String {
    let left: Vec<&str> = ran.lines("left").map(step_of).collect();
    let without = if left.is_empty() {
        "all of them".to_owned()
    } else {
        format!("without: {}", left.join(", "))
    };
    let what = option.trim_start_matches("--").replace('-', " ");
    format!("  ok    {what} {name}: {} steps, {without}", ran.lines("ok").count())
}

/// Has the new build `ours` take over from a server of `theirs`, a release before protocol 6, and the new server refuse
/// that release's client.
fn hand_over(scratch: &Scratch, ours: &Path, theirs: &Path) -> Result<(), String> {
    let dir = scratch.run()?;
    let older = Server::start(theirs, &dir)?;
    let asked = ran(ours, "handover", &dir, &[])?;
    if !asked.good {
        return Err(format!("{}{}", asked.said, older.log()));
    }
    older.ended()?;
    for step in asked.lines("ok") {
        println!("  ok    {step}");
    }
    let newer = Server::start(ours, &dir)?;
    let refused = ran(theirs, "status", &dir, &[])?;
    if refused.good || !refused.said.contains("refused") {
        return Err(format!("the older client is not refused in words: {}", refused.said));
    }
    println!("  ok    the older client reads: {}", refused.said.trim());
    let after = ran(ours, "connect", &dir, &[])?;
    if !after.good {
        return Err(format!("after the handover:\n{}{}", after.said, newer.log()));
    }
    println!("  ok    this build's server goes on in the same folder");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::fake::Fake;

    const DAY: u64 = 24 * 60 * 60;

    /// The day on which the tests run.
    const TODAY: u64 = 1000;

    /// A repository with the releases `tags`, each with the day it was made, the newest first, of which those in
    /// `speaking` speak protocol 6.
    fn repository(tags: &'static [(&'static str, u64)], speaking: &'static [&'static str]) -> impl Shell {
        Fake::new(move |_: &Command, line: &str| {
            if line.contains(" refs/tags/v*") {
                let listed = tags.iter().map(|(tag, day)| format!("{tag} {}\n", day * DAY));
                return (0, listed.collect());
            }
            let speaks = speaking.iter().any(|rev| line.contains(&format!(" {rev} ")));
            (0, if speaks { "crates/6\n".into() } else { String::new() })
        })
    }

    #[test]
    fn the_newest_release_and_the_oldest_of_a_year_take_the_other_side_and_the_last_before_protocol_6_is_handed_over() {
        let of = |tags, speaking, wanted| {
            let now = Duration::from_secs(TODAY * DAY);
            plan(&mut repository(tags, speaking), Path::new("/repo"), wanted, now).unwrap()
        };
        let expected = |releases: &[&str], older: Option<&str>, pairs| Plan {
            releases: releases.iter().map(|tag| (*tag).to_owned()).collect(),
            older: older.map(str::to_owned),
            pairs,
        };
        assert_eq!(
            of(&[("v1.0.48", 990), ("v1.0.47", 980)], &[], None),
            expected(&[], Some("v1.0.48"), true),
            "before the first release of protocol 6 this build stands in for it"
        );
        const SPEAKING: &[&str] = &["v1.0.52", "v1.0.51", "v1.0.50", "v1.0.49"];
        assert_eq!(
            of(
                &[
                    ("v1.0.52", 990),
                    ("v1.0.51", 980),
                    ("v1.0.50", 640),
                    ("v1.0.49", 630),
                    ("v1.0.48", 620)
                ],
                SPEAKING,
                None
            ),
            expected(&["v1.0.52", "v1.0.50"], Some("v1.0.48"), true),
            "v1.0.49 is older than a year"
        );
        assert_eq!(
            of(&[("v1.0.50", 500), ("v1.0.49", 490), ("v1.0.48", 480)], SPEAKING, None),
            expected(&["v1.0.50"], Some("v1.0.48"), true),
            "the newest one counts however old it is"
        );
        let now = Duration::from_secs(TODAY * DAY);
        let untagged = plan(&mut repository(&[], &[]), Path::new("/repo"), None, now);
        assert!(untagged.unwrap_err().contains("git fetch --tags"));
        assert_eq!(of(&[], SPEAKING, Some("v1.0.49")), expected(&["v1.0.49"], None, true));
        assert_eq!(of(&[], &[], Some("v1.0.48")), expected(&[], Some("v1.0.48"), false));
    }

    #[test]
    fn a_step_an_older_server_cannot_take_must_be_new() {
        let ran = Ran {
            good: true,
            said: "ok shakes hands: 1.0.52 in protocol 6\nleft draws a hologram: no `hologram`\n".into(),
        };
        assert_eq!(ran.steps("ok"), BTreeSet::from(["shakes hands".to_owned()]));
        let known = |steps: &[&str]| steps.iter().map(|step| (*step).to_owned()).collect::<BTreeSet<_>>();
        assert_eq!(lost(&ran, Some(&known(&["shakes hands"]))), [""; 0]);
        assert_eq!(
            lost(&ran, Some(&known(&["shakes hands", "draws a hologram"]))),
            ["draws a hologram"]
        );
        assert_eq!(
            lost(&ran, Some(&known(&["shakes hands", "sings"]))),
            ["sings"],
            "the script no longer has it"
        );
        assert_eq!(lost(&ran, None), [""; 0]);
    }

    #[test]
    fn a_server_that_never_serves_and_a_client_that_never_ends_are_ended() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = crate::shell::fake::scratch("compat-hangs");
        let hangs = scratch.join("hangs");
        std::fs::write(&hangs, "#!/bin/sh\necho started >&2\nexec /bin/sleep 600\n").unwrap();
        std::fs::set_permissions(&hangs, std::fs::Permissions::from_mode(0o755)).unwrap();
        let soon = Duration::from_millis(300);
        let began = Instant::now();
        let error = Server::start_within(&hangs, &scratch, soon).err().unwrap();
        assert!(error.contains("does not serve after"), "{error}");
        let ran = ran_within(&mut program(&hangs, "connect", &scratch), &scratch, soon).unwrap();
        assert!(!ran.good && ran.said.contains("was ended"), "{}", ran.said);
        assert!(began.elapsed() < Duration::from_secs(60));
        std::fs::remove_dir_all(scratch).unwrap();
    }

    #[test]
    fn every_name_and_every_method_but_the_handshake_is_taken_away_once_and_each_side_is_newer_once() {
        let plain = Ran {
            good: true,
            said: "ok shakes hands\nclient names tab events\nserver names tab cloud\nasked connection/hello\n\
                   asked tab/list\n"
                .into(),
        };
        let missing: Vec<_> = missing(&plain).into_iter().collect();
        let expected = [
            ("--client-lacks", "tab"),
            ("--client-lacks", "events"),
            ("--server-lacks", "tab"),
            ("--server-lacks", "cloud"),
            ("--server-refuses", "tab/list"),
            ("--newer", "client"),
            ("--newer", "server"),
        ];
        assert_eq!(missing, expected.map(|(option, name)| (option, name.to_owned())));
        let ran = Ran {
            good: true,
            said: "ok one\nok two\nleft lists the tabs: the server does not know `tab/list`\n".into(),
        };
        assert_eq!(
            line("--server-refuses", "tab/list", &ran),
            "  ok    server refuses tab/list: 2 steps, without: lists the tabs"
        );
    }

    /// A program that serves and takes the steps a compat example does: it refuses the option `refuses`, and a newer
    /// build ends the server in its folder at the handover.
    fn build_in(dir: &Path, name: &str, refuses: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        let script = format!(
            r#"#!/bin/sh
what=$1; dir=$2; shift 2
case "$what $*" in
    *"{refuses}"*) echo "cannot $*"; exit 1 ;;
    serve*) echo "main thread blocks" >&2; echo "log of {name}" >&2; echo $$ > "$dir/pid"
        echo "serves 1"; exec /bin/sleep 600 ;;
    connect*) printf 'ok shakes hands: 6\nok lists\nleft sings: later\nclient names tab\nserver names cloud\n'
        echo "asked connection/hello tab/list" ;;
    handover*) kill "$(cat "$dir/pid")"; echo "ok hands over" ;;
    status*) echo "refused: too old"; exit 1 ;;
esac
"#
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn a_pair_runs_as_it_is_and_with_everything_missing_once_and_names_what_fails() {
        let dir = crate::shell::fake::scratch("compat-pairs");
        let scratch = Scratch {
            dir: dir.join("runs"),
            runs: AtomicUsize::new(0),
        };
        let good = build_in(&dir, "good", "nothing");
        let ran = check_pair(&scratch, &good, &good, None).unwrap();
        assert_eq!(
            ran.steps("ok"),
            BTreeSet::from(["lists", "shakes hands"].map(str::to_owned))
        );
        assert_eq!(
            scratch.runs.load(Ordering::Relaxed),
            6,
            "as they are, three names and either side newer"
        );
        let known = BTreeSet::from(["dances".to_owned()]);
        let lost = check_pair(&scratch, &good, &good, Some(&known)).err().unwrap();
        assert!(lost.contains("cannot: dances"), "{lost}");
        let picky = build_in(&dir, "picky", "--server-lacks cloud");
        let failed = check_pair(&scratch, &picky, &good, None).err().unwrap();
        assert!(failed.contains("--server-lacks cloud:\ncannot"), "{failed}");
        assert!(
            failed.contains("log of good") && !failed.contains("main thread blocks"),
            "{failed}"
        );
        let mute = build_in(&dir, "mute", "connect");
        let silent = check_pair(&scratch, &mute, &good, None).err().unwrap();
        assert!(silent.starts_with("as they are:"), "{silent}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_handover_ends_the_older_server_and_refuses_its_client() {
        let dir = crate::shell::fake::scratch("compat-handover");
        let scratch = Scratch {
            dir: dir.join("runs"),
            runs: AtomicUsize::new(0),
        };
        let (ours, theirs) = (build_in(&dir, "ours", "nothing"), build_in(&dir, "theirs", "nothing"));
        hand_over(&scratch, &ours, &theirs).unwrap();
        let stays = build_in(&dir, "stays", "handover");
        let refused = hand_over(&scratch, &stays, &theirs).err().unwrap();
        assert!(
            refused.contains("cannot") && refused.contains("log of theirs"),
            "{refused}"
        );
        let alone = build_in(&dir, "alone", "connect");
        let after = hand_over(&scratch, &alone, &theirs).err().unwrap();
        assert!(after.starts_with("after the handover:"), "{after}");
        let gone = build_in(&dir, "gone", "serve");
        let error = Server::start(&gone, &scratch.run().unwrap()).err().unwrap();
        assert!(error.contains("does not serve: cannot"), "{error}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_release_is_checked_out_beside_its_siblings_and_its_program_kept_under_its_name() {
        let dir = crate::shell::fake::scratch("compat-build");
        let place = dir.join("compat");
        let built = place.join("build/debug/examples");
        std::fs::create_dir_all(&built).unwrap();
        for example in ["compat", "handover"] {
            std::fs::write(built.join(example), example).unwrap();
        }
        let ran = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let lines = std::rc::Rc::clone(&ran);
        let mut sh = Fake::new(move |_: &Command, line: &str| {
            lines.borrow_mut().push(line.to_owned());
            (0, "abc123\n".into())
        });
        let older = build_at(&mut sh, &place, "v1.0.48", false).unwrap();
        assert_eq!(std::fs::read_to_string(older).unwrap(), "handover");
        assert!(
            place.join("v1.0.48/crates/ide-server/examples/handover.rs").exists(),
            "a release before protocol 6 gets the program for the handover"
        );
        std::fs::create_dir_all(place.join("v1.0.50/.git")).unwrap();
        for _ in 0..2 {
            let program = build_at(&mut sh, &place, "v1.0.50", true).unwrap();
            assert_eq!(std::fs::read_to_string(program).unwrap(), "compat");
        }
        let ran = ran.borrow();
        assert!(ran.iter().any(|line| line.contains("worktree add")), "{ran:?}");
        assert!(
            ran.iter()
                .any(|line| line.contains("checkout --quiet --force --detach abc123")),
            "{ran:?}"
        );
        assert!(seal::SIBLINGS.iter().all(|name| place.join(name).exists()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
