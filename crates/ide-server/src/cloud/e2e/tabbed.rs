//! What the restart scenarios add to the harness: a `claude` stand-in that answers the control requests a mode
//! switch sends and notes the arguments of each start, workspaces and tabs the server keeps, photos on prompts, and a
//! crash that leaves the next run only what was on the disk at that moment.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine;
use ide_companion::{Action, Command};
use ide_session::{Command as SessionCommand, Reply as SessionReply};
use ide_thread::{Attachment, EntryKind, Lane};
use ide_wire::{NewTab, Opening, Reply, TabEntry};

use super::World;
use crate::hub::Hub;
use crate::tabs::workspace_list::{Remembered, Trust};

/// The answer to `initialize` that lets a session start, under the id `ID` stands for.
const INIT: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"ID","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}"#;

/// Takes from the kept file `file` what its logs changed since it was written.
pub(super) fn forget_logs(file: &Path) {
    for log in crate::journal::logs_of(file) {
        ide_core::atomic_write::remove(&log).expect("forgotten");
    }
}

/// A `claude` stand-in in `dir`: it takes every prompt and never ends a turn, so the first prompt of a session goes
/// out and the iPhone's after it join its turn; it confirms every control request unless a file `mute` lies beside it, and adds the
/// arguments of each start as a line to `args.log`. Each prompt it takes goes to `received.log` and, as the CLI keeps
/// it, to the transcript of its conversation in `transcripts`, and it says that the prompt began; while a file
/// `replay` lies beside it, it sends each prompt back as the CLI's `--replay-user-messages` does, and a resume first
/// sends the transcript's prompts back.
pub(super) fn stand_in(dir: &Path) -> ide_session::PortableLaunch {
    std::fs::create_dir_all(dir).expect("a folder for the stand-in");
    let at = dir.display();
    let script = dir.join("claude");
    let body = format!(
        r#"#!/bin/sh
printf '%s\n' "$*" >> "{at}/args.log"
mkdir -p "{at}/transcripts"
conv=
resumed=
for arg in "$@"; do
  case "$arg" in
    --session-id=*) conv=${{arg#--session-id=}} ;;
    --resume=*) conv=${{arg#--resume=}}; resumed=1 ;;
  esac
done
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      printf '%s\n' "$line" >> "{at}/received.log"
      [ -n "$conv" ] && printf '%s\n' "$line" >> "{at}/transcripts/$conv.jsonl"
      id=${{line##*'"uuid":"'}}
      printf '{{"type":"command_lifecycle","command_uuid":"%s","state":"started"}}\n' "${{id%%'"'*}}"
      printf 'r' > "{at}/read.fifo"
      [ -e "{at}/replay" ] && printf '%s\n' "$line" | /usr/bin/sed 's/^{{/{{"isReplay":true,/' ;;
    *'"control_request"'*)
      id=$(printf '%s' "$line" | /usr/bin/sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
      case "$line" in
        *'"initialize"'*)
          printf '%s\n' '{init}' | /usr/bin/sed "s/\"ID\"/\"$id\"/"
          if [ -n "$resumed" ] && [ -e "{at}/replay" ] && [ -f "{at}/transcripts/$conv.jsonl" ]; then
            /usr/bin/sed 's/^{{/{{"isReplay":true,/' "{at}/transcripts/$conv.jsonl"
          fi ;;
        *) [ -e "{at}/mute" ] || printf '{{"type":"control_response","response":{{"subtype":"success","request_id":"%s","response":{{}}}}}}\n' "$id" ;;
      esac ;;
  esac
done
"#,
        init = INIT
    );
    std::fs::write(&script, body).expect("writes");
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
    let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
    let mut launch = ide_session::Launch::new(
        ide_session::AgentPath::claude(script),
        dir,
        env,
        ide_session::UserChoices::default(),
    );
    launch.trusted = true;
    launch.portable().expect("crosses")
}

/// A trust in memory of `folders`.
pub(super) fn trust(folders: &[PathBuf]) -> Arc<Remembered> {
    let trust = Arc::new(Remembered::default());
    for folder in folders {
        trust.trust(folder).expect("trusted");
    }
    trust
}

/// `count` photos of prompt `id` in `dir`, each of bytes of its own.
pub(super) fn photos(dir: &Path, id: &str, count: usize) -> Vec<PathBuf> {
    (0..count)
        .map(|at| {
            let path = dir.join(format!("{id}-{at}.png"));
            std::fs::write(&path, photo(id, at)).expect("a photo");
            path
        })
        .collect()
}

/// The bytes of photo `at` of prompt `id`.
pub(super) fn photo(id: &str, at: usize) -> Vec<u8> {
    format!("png of {id} #{at}").into_bytes()
}

/// `command` with the bytes of the files `assets` in its images, as the direct way carries them.
pub(super) fn carried(command: &Command, assets: &[(String, PathBuf)]) -> Command {
    let mut carried = command.clone();
    if let Action::Prompt { images, .. } = &mut carried.action {
        for image in images.iter_mut() {
            if let Some((_, path)) = assets.iter().find(|(field, _)| *field == image.field) {
                let bytes = std::fs::read(path).expect("the photo is there");
                image.data = Some(base64::engine::general_purpose::STANDARD.encode(bytes));
            }
        }
    }
    carried
}

/// Adds the images of the user messages of agent session `id` to `images`, under each message's text.
pub(super) fn images_of(hub: &Hub, id: u64, images: &mut HashMap<String, Vec<Vec<u8>>>) {
    let Some(SessionReply::Thread(thread)) = crate::sessions::command(hub.agents(), id, SessionCommand::Thread) else {
        return;
    };
    for entry in thread.entries(&Lane::Main) {
        let EntryKind::UserMessage(message) = &entry.kind else {
            continue;
        };
        let data = (message.attachments.iter()).filter_map(|attachment| match attachment {
            Attachment::Image { data, .. } => Some(data.to_vec()),
            _ => None,
        });
        images.entry(message.text.trim().to_owned()).or_default().extend(data);
    }
}

/// Copies the files of `from` into `to`, folders and all.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder");
    for entry in std::fs::read_dir(from).expect("the server's folder") {
        let path = entry.expect("a file").path();
        let into = to.join(path.file_name().expect("a name"));
        if path.is_dir() {
            copy_dir(&path, &into);
        } else if let Err(error) = std::fs::copy(&path, &into) {
            // A file the server replaced or removed meanwhile is as the crash found it.
            assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "copied");
        }
    }
}

impl World {
    /// A world whose iPhone shows a tab the server keeps in the trusted workspace `app`, by the tab's id; the
    /// workspace's id and the tab.
    pub(super) fn with_tab(name: &str) -> (World, String, TabEntry) {
        let mut world = World::bare(name);
        // What the stand-in reads counts from here on (`history::received`).
        std::fs::write(world.agent_dir().join("received.log"), b"").expect("the stand-in's log");
        world.reads = Some(super::history::Reads::of(&world.agent_dir()));
        let workspace = world.workspace("app", true);
        let tab = world.open_tab(&workspace, "k-first");
        let shown = world.tab_id(&tab.id);
        world.phone.rebind(&shown);
        (world, workspace, tab)
    }

    /// The id the iPhone knows the server's tab `tab` by.
    pub(super) fn tab_id(&self, tab: &str) -> String {
        super::identity(ide_companion::Device::Mac).ids().tab(tab)
    }

    /// Puts folder `name` on the server's list as a workspace, `trusted` or not; its id.
    pub(super) fn workspace(&mut self, name: &str, trusted: bool) -> String {
        let folder = self.dir.path().join(name);
        std::fs::create_dir_all(&folder).expect("a folder");
        if trusted {
            self.trusted.push(folder.clone());
        }
        let config = self.launch.folder.with_file_name("claude-config");
        super::history::link_transcripts(&config, &folder, &self.agent_dir());
        let hub = &self.server().hub;
        let id = hub.tabs().list_for_test(&folder, trusted);
        hub.tabs().use_trust(trust(&self.trusted));
        id
    }

    /// Opens an agent tab running the stand-in in workspace `workspace` under the client's key `key`.
    pub(super) fn open_tab(&self, workspace: &str, key: &str) -> TabEntry {
        let (_, folder) = self.folder_of(workspace);
        let mut launch = self.launch.clone();
        launch.folder = folder;
        launch.session_id = Some(format!("conversation-{key}"));
        let new = NewTab {
            once: key.into(),
            workspace: workspace.into(),
            opening: Opening::Agent {
                agent: "claude".into(),
                launch: Some(ide_wire::Content::of(&launch).expect("serializes")),
            },
            title: None,
            at: None,
        };
        match crate::tab_calls::answer(
            self.server().hub.work(),
            crate::calls::TabCall::Open(new),
            &crate::origin::local(),
        ) {
            Reply::Tab(tab) => tab,
            other => panic!("no tab: {other:?}"),
        }
    }

    /// The iPhone's id and the folder of the server's workspace `workspace`.
    pub(super) fn folder_of(&self, workspace: &str) -> (String, PathBuf) {
        let found = self
            .server()
            .hub
            .tabs()
            .find(workspace)
            .expect("the workspace is listed");
        let ids = super::identity(ide_companion::Device::Mac).ids();
        (ids.workspace(&found.folder), found.folder)
    }

    /// The server's tab `id` as it stands, with whether something runs in it.
    pub(super) fn tab(&self, id: &str) -> Option<crate::tabs::Tab> {
        self.server().hub.tabs().tab(id).map(|(_, tab)| tab)
    }

    /// The tabs of the server's workspace `workspace`, by id.
    pub(super) fn tabs_of(&self, workspace: &str) -> Vec<String> {
        let lists = self.server().hub.tabs().tab_lists(Some(workspace)).expect("listed");
        lists.into_iter().flat_map(|list| list.tabs).map(|tab| tab.id).collect()
    }

    /// The server dies at once: the next run finds only what was on the disk now, in a folder of its own, and the
    /// agents' processes go with it.
    pub(super) fn crash(&mut self) {
        self.crash_with(|_| {});
    }

    /// [`Self::crash`], the next run finding the files as `damage` leaves them in its folder.
    pub(super) fn crash_with(&mut self, damage: impl FnOnce(&Path)) {
        self.stand_in_caught_up();
        let from = self.server_dir();
        self.run += 1;
        copy_dir(&from, &self.server_dir());
        damage(&self.server_dir());
        let killed = std::sync::Arc::clone(&self.server().hub);
        self.stop_server();
        // The agents' thread outlives its hub within one process, so its sessions would still send what waits.
        for agent in crate::sessions::agents(killed.agents()) {
            let (tell, ended) = std::sync::mpsc::channel();
            let answer = move |reply| {
                let _ = tell.send(reply);
            };
            killed.agents().end(agent.id, Box::new(answer));
            assert_eq!(ended.recv(), Ok(Ok(())), "the agent goes with its server");
        }
        drop(killed);
        self.start_server();
    }

    /// How often each text went out to an agent, over all runs so far and the one running.
    pub(super) fn sent_lines(&self) -> HashMap<String, usize> {
        self.stand_in_caught_up();
        if let Some((sent, _)) = super::history::received(&self.agent_dir()) {
            return sent;
        }
        let mut sent = self.executed.sent.clone();
        if let Some(server) = &self.server {
            for (text, count) in server.executed(false).sent {
                *sent.entry(text).or_insert(0) += count;
            }
        }
        sent
    }

    /// The images that reached the agents with the user message `text`, over all runs so far and the one running.
    pub(super) fn images_with(&self, text: &str) -> Vec<Vec<u8>> {
        self.stand_in_caught_up();
        if let Some((_, mut images)) = super::history::received(&self.agent_dir()) {
            return images.remove(text).unwrap_or_default();
        }
        let mut images = self.executed.images.get(text).cloned().unwrap_or_default();
        if let Some(server) = &self.server {
            images.extend(server.executed(false).images.remove(text).unwrap_or_default());
        }
        images
    }

    /// The arguments the stand-in was started with, one start per line.
    pub(super) fn starts(&self) -> Vec<String> {
        let log = std::fs::read_to_string(self.dir.path().join("agent").join("args.log")).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }
}
