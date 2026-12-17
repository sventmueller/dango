//! A `claude` stand-in that records every frame it reads, answers each control request and ends each turn at once,
//! or, while held, leaves its turn running; what it recorded is how often a prompt or a setting reached the agent.
//! Each conversation has an id of its own, which a resumed one keeps, and the model and mode it was started with.

use std::path::{Path, PathBuf};

use ide_session::{AgentPath, Launch, PortableLaunch, UserChoices};

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
printf '%s\n' "$*" >> "$here/argv"
sid= model=claude-haiku-5-5 mode=default
for arg in "$@"; do
    case "$arg" in
        --resume=*) sid=${arg#--resume=} ;;
        --session-id=*) [ -z "$sid" ] && sid=${arg#--session-id=} ;;
        --model=*) model=${arg#--model=} ;;
        --permission-mode=*) mode=${arg#--permission-mode=} ;;
    esac
done
[ -z "$sid" ] && sid=$(uuidgen | tr 'A-Z' 'a-z')
told=
while IFS= read -r frame; do
    printf '%s\n' "$frame" >> "$here/heard"
    case "$frame" in
        *'"type":"control_request"'*)
            id=$(printf '%s' "$frame" | sed -n 's/.*"request_id":"\([^"]*\)".*/\1/p')
            printf '{"type":"control_response","response":{"subtype":"success","request_id":"%s","response":{"commands":[],"models":[],"account":{},"output_style":"default"}}}\n' "$id"
            if [ -z "$told" ]; then
                told=1
                printf '{"type":"system","subtype":"init","session_id":"%s","cwd":"/","model":"%s","permissionMode":"%s","tools":[]}\n' "$sid" "$model" "$mode"
            fi
            ;;
        *'"type":"user"'*)
            [ -e "$here/hold" ] && continue
            printf '%s\n' '{"type":"assistant","message":{"id":"reply","content":[{"type":"text","text":"done"}]},"parent_tool_use_id":null}'
            printf '{"type":"result","subtype":"success","is_error":false,"result":"done","session_id":"%s"}\n' "$sid"
            ;;
    esac
done
"#;

/// The stand-in in its folder, which every run of the server starts the same.
pub(super) struct StandIn {
    dir: PathBuf,
}

impl StandIn {
    pub(super) fn new(dir: &Path) -> StandIn {
        let dir = dir.join("agent");
        std::fs::create_dir_all(&dir).expect("the stand-in's folder");
        let script = dir.join("claude");
        std::fs::write(&script, SCRIPT).expect("the stand-in is written");
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .expect("the stand-in is executable");
        StandIn { dir }
    }

    /// The stand-in's own folder, where a tab opens by default.
    pub(super) fn folder(&self) -> PathBuf {
        self.dir.clone()
    }

    /// How a tab in `folder` launches the stand-in, resuming the conversation it names.
    pub(super) fn tab_launch(&self, folder: &Path) -> ide_ui_agent::headless::Launcher {
        let (program, folder) = (self.dir.join("claude"), folder.to_path_buf());
        Box::new(move |resume| {
            let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
            let mut launch = Launch::new(AgentPath::claude(program.clone()), &folder, env, UserChoices::default());
            launch.trusted = true;
            launch.resume = resume;
            launch
        })
    }

    /// The launch of a session of the stand-in, as a tab hands it to the server.
    pub(super) fn launch(&self) -> PortableLaunch {
        self.launch_in(&self.dir)
    }

    /// The launch of a session of the stand-in in `folder`, as a tab hands it to the server.
    pub(super) fn launch_in(&self, folder: &Path) -> PortableLaunch {
        let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
        let program = AgentPath::claude(self.dir.join("claude"));
        let mut launch = Launch::new(program, folder, env, UserChoices::default());
        launch.trusted = true;
        launch.portable().expect("the launch crosses")
    }

    fn frames(&self) -> Vec<String> {
        let heard = std::fs::read_to_string(self.dir.join("heard")).unwrap_or_default();
        heard.lines().map(str::to_owned).collect()
    }

    /// How often the prompt `text` reached the agent.
    pub(super) fn prompted(&self, text: &str) -> usize {
        let quoted = format!("\"text\":\"{text}\"");
        (self.frames().iter())
            .filter(|frame| frame.contains(r#""type":"user""#) && frame.contains(&quoted))
            .count()
    }

    /// How many control requests of `subtype` reached the agent.
    pub(super) fn asked(&self, subtype: &str) -> usize {
        let quoted = format!("\"subtype\":\"{subtype}\"");
        (self.frames().iter())
            .filter(|frame| frame.contains(r#""type":"control_request""#) && frame.contains(&quoted))
            .count()
    }

    /// The position among the frames the agent read of the first that carries `marker`, a control request's subtype
    /// or a prompt's text.
    pub(super) fn first(&self, marker: &str) -> Option<usize> {
        let (subtype, text) = (format!("\"subtype\":\"{marker}\""), format!("\"text\":\"{marker}\""));
        (self.frames().iter()).position(|frame| frame.contains(&subtype) || frame.contains(&text))
    }

    /// The command lines the agent was started with, in their order.
    pub(super) fn starts(&self) -> Vec<String> {
        let argv = std::fs::read_to_string(self.dir.join("argv")).unwrap_or_default();
        argv.lines().map(str::to_owned).collect()
    }

    /// Whether the agent leaves each turn running rather than ending it.
    pub(super) fn hold(&self, held: bool) {
        let flag = self.dir.join("hold");
        if held {
            std::fs::write(flag, "").expect("the hold flag");
        } else {
            let _ = std::fs::remove_file(flag);
        }
    }
}
