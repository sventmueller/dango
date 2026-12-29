//! The first prompt of a thread the iPhone opens over a server restart at each point after its tab started (E455):
//! while it waits for its checkpoint, with and without its note on the disk, and once its agent took it. It runs once.

use std::io::Write;
use std::path::PathBuf;

use ide_companion::{Action, Command, Outcome};
use ide_core::clock::now_ms_f64 as now_ms;

use super::super::commands::Handled;
use super::super::open::{NewThread, agent_with};
use super::World;
use super::tabs::new_thread;

/// A `git` that stands still, so each prompt waits for the checkpoint before it.
struct HeldGit {
    hold: PathBuf,
    pipe: std::fs::File,
}

impl HeldGit {
    /// The checkpoints that stand still fail, as do the ones after them, and their prompts go out.
    fn let_go(&mut self) {
        std::fs::remove_file(&self.hold).expect("held until now");
        self.pipe.write_all(&[b'\n'; 64]).expect("lets each go");
    }
}

impl World {
    /// Has the threads opened from now on take checkpoints with a git that stands still, also after a restart.
    fn hold_checkpoints(&mut self) -> HeldGit {
        let bin = self.dir.path().join("bin");
        std::fs::create_dir_all(&bin).expect("a folder for git");
        let (hold, gate, git) = (bin.join("hold"), bin.join("gate.fifo"), bin.join("git"));
        std::fs::write(&hold, b"").expect("held");
        let pipe = super::history::fifo(&gate);
        let script = format!(
            "#!/bin/sh\n[ -e '{}' ] && read -r _ < '{}'\nexit 0\n",
            hold.display(),
            gate.display()
        );
        std::fs::write(&git, script).expect("a git");
        std::fs::set_permissions(&git, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
        self.launch.checkpoints = true;
        self.launch.env = vec![("PATH".into(), format!("{}:/usr/bin:/bin", bin.display()))];
        self.server().hub.work().use_stand_in(self.launch.clone());
        HeldGit { hold, pipe }
    }

    fn opening(&self, workspace: &str, id: &str, prompt: &str) -> Command {
        let (shown, _) = self.folder_of(workspace);
        Command {
            id: id.to_owned(),
            sent: self.now(),
            action: new_thread(&shown, prompt),
            spoken: false,
        }
    }

    /// The server carries out `command`, whose id it noted, and stops before it noted how it ended.
    fn opens_unended(&self, command: &Command) {
        let Action::NewThread {
            workspace,
            agent,
            prompt,
            ..
        } = &command.action
        else {
            panic!("no new thread");
        };
        let hub = &self.server().hub;
        let identity = hub.companion().identity();
        let agents = crate::sessions::running(hub.agents()).expect("the agents answer");
        let new = NewThread {
            workspace,
            agent,
            prompt: prompt.as_deref(),
            attachments: Vec::new(),
            by: &super::super::commands::By {
                key: Some(&command.id),
                actor: ide_thread::actor::Actor::of(ide_thread::actor::PHONE),
                sent: Some(command.sent),
                spoken: false,
            },
        };
        assert_eq!(agent_with(hub, &identity, &agents, new), Handled::Done);
        hub.companion().once().flush();
    }

    /// The server takes `command`: its id goes on the disk.
    fn notes_id(&self, command: &Command) {
        let once = self.server().hub.companion().once();
        let begun = once.begin(
            &command.id,
            (command.sent, now_ms()),
            crate::cloud::run_once::Sort::Lasting,
        );
        assert_eq!(begun, super::super::run_once::Begun::New);
        once.flush();
    }

    fn opened_session(&self, id: &str) -> u64 {
        let tab = self.server().hub.tabs().by_key(id).expect("it opened a tab");
        self.session_of(&tab).expect("the server started it itself")
    }

    /// Lets the kept prompt of `command` go out, after which a repeat hears done and starts nothing.
    fn runs_once(&self, git: &mut HeldGit, command: &Command, text: &str) {
        let session = self.opened_session(&command.id);
        assert!(!self.sent_lines().contains_key(text), "it still waits");
        git.let_go();
        self.stand_in_reads_next();
        self.agent_takes(&command.id, session);
        assert_eq!(self.server().direct(command).outcome, Outcome::Done);
        assert_eq!(self.sent_lines().get(text), Some(&1));
    }
}

#[test]
fn a_first_prompt_answered_done_while_it_waited_for_its_checkpoint_survives_the_restart() {
    let (mut world, workspace, _) = World::with_tab("e2e-first-checkpoint");
    let mut git = world.hold_checkpoints();
    let command = world.opening(&workspace, "f-waits", "waits for its checkpoint");
    assert_eq!(world.server().direct(&command).outcome, Outcome::Done);
    let hub = &world.server().hub;
    assert!(
        hub.agents().holds_prompt(&command.id),
        "on the disk before the iPhone heard done (E455)"
    );
    let running = hub.running_work();
    assert_eq!(
        (running.names.len(), running.unknown),
        (1, false),
        "a waiting prompt is work (E454)"
    );
    assert!(hub.reserve_restart().is_err());
    hub.companion().once().flush();
    world.crash();
    world.runs_once(&mut git, &command, "waits for its checkpoint");
    assert_eq!(world.tabs_of(&workspace).len(), 2, "one tab for it");
}

#[test]
fn a_first_prompt_that_waits_without_a_noted_end_stays_unclear_until_it_went() {
    let (mut world, workspace, _) = World::with_tab("e2e-first-unended");
    let mut git = world.hold_checkpoints();
    let command = world.opening(&workspace, "f-unended", "no end was noted");
    world.notes_id(&command);
    world.opens_unended(&command);
    world.crash();
    assert!(
        world.server().direct(&command).unclear,
        "it still goes out, so it does not run again"
    );
    world.runs_once(&mut git, &command, "no end was noted");
}

#[test]
fn a_first_prompt_kept_before_its_note_does_not_run_beside_itself() {
    let (mut world, workspace, _) = World::with_tab("e2e-first-unnoted");
    let mut git = world.hold_checkpoints();
    let command = world.opening(&workspace, "f-unnoted", "kept without a note");
    world.notes_id(&command);
    let journal = "server-commands.json";
    let before = std::fs::read(world.server_dir().join(journal)).expect("the iPhone's commands");
    world.opens_unended(&command);
    world.crash_with(|dir| {
        std::fs::write(dir.join(journal), before).expect("as before the note");
        super::tabbed::forget_logs(&dir.join(journal));
    });
    world.runs_once(&mut git, &command, "kept without a note");
}

#[test]
fn a_first_prompt_its_agent_took_before_the_crash_does_not_run_again() {
    let (mut world, workspace, _) = World::with_tab("e2e-first-taken");
    let command = world.opening(&workspace, "f-taken", "its agent had it");
    world.notes_id(&command);
    world.opens_unended(&command);
    world.stand_in_reads_next();
    world.agent_takes(&command.id, world.opened_session(&command.id));
    world.crash();
    assert_eq!(world.server().direct(&command).outcome, Outcome::Done);
    assert_eq!(world.sent_lines().get("its agent had it"), Some(&1));
    assert_eq!(world.tabs_of(&workspace).len(), 2);
}
