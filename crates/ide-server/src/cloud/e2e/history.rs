//! A resumed tab's history over a server restart: the stand-in keeps Claude's transcript where the server reads it,
//! and a tab the server starts again shows the lines from before the restart once, also where the CLI sends its
//! prompts back, with the new lines after them. What reached the agents is read from the stand-in's own log, as a
//! resumed thread shows lines that went out in an earlier run.

use std::collections::HashMap;
use std::path::Path;

use base64::Engine;
use serde_json::Value;

use super::World;

/// What the stand-in in `agent` received, if it ran: how often each line went out, by the text the iPhone shows, and
/// the images of each prompt by its text.
pub(super) type Received = (HashMap<String, usize>, HashMap<String, Vec<Vec<u8>>>);

/// The login environment of a server whose Claude keeps its transcripts below `config`, the programs in `bin` beside
/// it before all others.
pub(super) fn login(config: &Path) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = std::env::vars().filter(|(key, _)| key != "CLAUDE_CONFIG_DIR").collect();
    if let Some((_, path)) = env.iter_mut().find(|(key, _)| key == "PATH") {
        *path = format!("{}:{path}", config.with_file_name("bin").display());
    }
    env.push(("CLAUDE_CONFIG_DIR".into(), config.display().to_string()));
    env
}

/// Has the transcripts the stand-in in `agent` writes appear where Claude keeps those of `folder` below `config`.
pub(super) fn link_transcripts(config: &Path, folder: &Path, agent: &Path) {
    let project: String = (folder.to_string_lossy().chars())
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let projects = config.join("projects");
    std::fs::create_dir_all(&projects).expect("a folder for the projects");
    std::fs::create_dir_all(agent.join("transcripts")).expect("a folder for the transcripts");
    let link = projects.join(project);
    if !link.exists() {
        std::os::unix::fs::symlink(agent.join("transcripts"), link).expect("linked");
    }
}

/// What the stand-in in `agent` received over all runs; `None` where the world has no tabs of the stand-in.
pub(super) fn received(agent: &Path) -> Option<Received> {
    let log = std::fs::read_to_string(agent.join("received.log")).ok()?;
    let (mut sent, mut images): Received = Default::default();
    for line in log.lines() {
        let Ok(frame) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let blocks = frame
            .pointer("/message/content")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let kind = |block: &Value, of: &str| block.get("type").and_then(Value::as_str) == Some(of);
        let text = (blocks.iter())
            .find(|block| kind(block, "text"))
            .and_then(|block| block.get("text").and_then(Value::as_str))
            .unwrap_or_default()
            .trim()
            .to_owned();
        let photos: Vec<Vec<u8>> = (blocks.iter())
            .filter(|block| kind(block, "image"))
            .filter_map(|block| block.pointer("/source/data").and_then(Value::as_str))
            .filter_map(|data| base64::engine::general_purpose::STANDARD.decode(data).ok())
            .collect();
        let shown = super::super::view::shown_user_text(&text, photos.len());
        *sent.entry(shown).or_insert(0) += 1;
        images.entry(text).or_default().extend(photos);
    }
    Some((sent, images))
}

/// How long the stand-in may take to read what went to it.
const READING: std::time::Duration = std::time::Duration::from_secs(20);

/// The prompts the stand-in read, each a byte it writes into its pipe `read.fifo`, which a thread of the test holds
/// open for reading and writing, so the stand-in's writes never wait for a reader.
pub(super) struct Reads {
    heard: std::sync::mpsc::Receiver<()>,
    count: std::cell::Cell<usize>,
}

/// A new named pipe at `path`, held open for reading and writing, so a script that opens it never waits for that.
pub(super) fn fifo(path: &Path) -> std::fs::File {
    let made = std::process::Command::new("/usr/bin/mkfifo").arg(path).status();
    assert!(made.is_ok_and(|status| status.success()), "the pipe was made");
    let pipe = std::fs::OpenOptions::new().read(true).write(true).open(path);
    pipe.expect("the pipe")
}

impl Reads {
    /// Hears the reads of the stand-in in `agent`, making its pipe before it first starts.
    pub(super) fn of(agent: &Path) -> Reads {
        let pipe = fifo(&agent.join("read.fifo"));
        let (tell, heard) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("stand-in-reads".into())
            .spawn(move || {
                use std::io::Read;
                for byte in std::io::BufReader::new(pipe).bytes() {
                    if byte.is_err() || tell.send(()).is_err() {
                        return;
                    }
                }
            });
        spawned.expect("a thread for the stand-in's reads");
        Reads {
            heard,
            count: std::cell::Cell::new(0),
        }
    }
}

impl World {
    /// The folder the stand-in lives in.
    pub(super) fn agent_dir(&self) -> std::path::PathBuf {
        self.dir.path().join("agent")
    }

    /// Waits until the stand-in read one more prompt, which it then kept in its transcript.
    pub(super) fn stand_in_reads_next(&self) {
        let reads = self.reads.as_ref().expect("the world has tabs of the stand-in");
        (reads.heard.recv_timeout(READING)).expect("the stand-in read the prompt");
        reads.count.set(reads.count.get() + 1);
    }

    /// Waits until the stand-in read every prompt its sessions sent it, as a prompt counts as sent once it is in the
    /// pipe to the agent's process, which reads it a moment later; a crash before that would take it with the process.
    pub(super) fn stand_in_caught_up(&self) {
        let Some(reads) = &self.reads else {
            return;
        };
        let sent = self.executed.taken + self.server.as_ref().map_or(0, |server| server.executed(true).taken);
        while reads.count.get() < sent {
            let heard = reads.heard.recv_timeout(READING);
            assert!(
                heard.is_ok(),
                "the stand-in read {} of {sent} prompts",
                reads.count.get()
            );
            reads.count.set(reads.count.get() + 1);
        }
    }
}

#[test]
fn a_resumed_tab_shows_its_earlier_lines_once_and_the_new_ones_after_them() {
    for replay in [false, true] {
        let (mut world, _, tab) = World::with_tab(&format!("e2e-history-{replay}"));
        if replay {
            std::fs::write(world.agent_dir().join("replay"), b"").expect("the CLI sends prompts back");
        }
        let first = world.send("first before the restart");
        // A prompt the agent has not taken yet starts the tab again after the restart.
        world.line_names(&first);
        world.read_direct();
        assert_eq!(world.phone.lines_with("first before the restart"), 1, "replay {replay}");
        world.crash();
        assert!(
            world.session_of(&tab.id).is_none(),
            "nothing runs in the tab after the restart"
        );
        let after = world.send_with("after the restart", 1);
        assert!(
            world.phone.outbox.get(&after).is_none(),
            "the tab started again and took it"
        );
        world.line_names(&after);
        world.read_direct();
        let lines = world.user_lines();
        let shown_after = super::super::view::shown_user_text("after the restart", 1);
        assert_eq!(
            lines,
            ["first before the restart", shown_after.as_str()],
            "replay {replay}: the earlier line once, then the new one"
        );
        assert_eq!(
            world.phone.shown.as_ref().map(|view| view.title.as_str()),
            Some("first before the restart"),
            "replay {replay}: the thread keeps its name"
        );
        assert!(
            world.phone.rows(world.now()).is_empty(),
            "replay {replay}: the arrived prompt's row went"
        );
        let started = world.starts().last().cloned().unwrap_or_default();
        assert!(started.contains("--resume="), "it resumed the conversation: {started}");
        world.verdict();
    }
}
