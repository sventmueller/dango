//! What the sheet for new threads, orders and terminals offers, the commands it makes, and what the server's answer to
//! a new terminal opens.

use std::path::PathBuf;

use ide_companion::deliver::Failure;
use ide_companion::outbox::Entry;
use ide_companion::{Action, Detail, TextTail, Workspace, jpegs};
use splat_i18n::{t, tf};

use crate::sessions_model::unopened::Draft;
use crate::words::agent_name;

/// The agents offered when the workspace's Mac does not list its own yet.
const AGENTS: [(&str, &str); 2] = [("claude", "Claude"), ("codex", "Codex")];

/// What the sheet offers in a workspace.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Sheet {
    /// The agents for a new thread, by id and name.
    pub(crate) agents: Vec<(String, String)>,
    /// Whether a new order can be asked for; `None` where the Mac takes none at all.
    pub(crate) order: Option<bool>,
    /// Whether a new terminal can be asked for.
    pub(crate) terminal: bool,
    /// The folder can be trusted from here.
    pub(crate) trust: bool,
    /// Why something is switched off.
    pub(crate) message: Option<&'static str>,
}

impl Sheet {
    /// What the sheet offers in `workspace`, whose server trusts its folder from here where `can_trust` says so.
    pub(crate) fn of(workspace: &Workspace, can_trust: impl FnOnce() -> bool) -> Sheet {
        let own = |(id, name): &(&str, &str)| ((*id).to_owned(), (*name).to_owned());
        // A Mac that says whether it takes orders lists its agents itself, even none.
        let agents = if workspace.agents.is_empty() && workspace.orders {
            AGENTS.iter().map(own).collect()
        } else {
            (workspace.agents.iter())
                .map(|agent| (agent.id.clone(), agent.name.clone()))
                .collect()
        };
        let runs = workspace.runs();
        Sheet {
            agents,
            order: workspace.orders.then_some(workspace.trusted),
            terminal: runs,
            trust: !runs && can_trust(),
            message: (!runs).then(|| t("Aufträge und Terminals gibt es nur in Ordnern, denen du vertraust.")),
        }
    }
}

/// What the dialog for the first message to the agent called `name` says below its title, with `images` attached.
pub(crate) fn below_title(name: &str, images: usize) -> String {
    match images {
        0 => name.to_owned(),
        1 => format!("{name}\n{}", t("1 Bild")),
        n => format!("{name}\n{}", tf("{} Bilder", &[&n.to_string()])),
    }
}

/// A new thread as the dialog asks for it, with the title of the row that stands for it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) title: String,
    pub(crate) action: Action,
    pub(crate) images: Vec<PathBuf>,
}

impl Asked {
    /// The thread of `agent` in `workspace` whose first message is `typed` with `images`; one without either starts
    /// empty.
    pub(crate) fn new(
        (workspace, agent): (&str, &str),
        typed: Option<&str>,
        images: &[(PathBuf, Option<String>)],
    ) -> Asked {
        let prompt = typed
            .map(str::trim)
            .filter(|text| !text.is_empty() || !images.is_empty());
        Asked {
            title: title(prompt.unwrap_or_default(), agent),
            action: Action::NewThread {
                workspace: workspace.to_owned(),
                agent: agent.to_owned(),
                images: jpegs(images.iter().map(|(_, name)| name.clone())),
                prompt: prompt.map(str::to_owned),
            },
            images: images.iter().map(|(path, _)| path.clone()).collect(),
        }
    }
}

/// The title of a row for a new thread of `agent` whose first prompt is `text`, which images alone leave empty.
pub(crate) fn title(text: &str, agent: &str) -> String {
    match text.lines().next().filter(|line| !line.is_empty()) {
        Some(line) => line.to_owned(),
        None => tf("Neuer Thread mit {}", &[&agent_name(agent)]),
    }
}

/// Whether `action` waits in the outbox until the server has it: only what carries a prompt that must not get lost.
pub(crate) fn waits_in_outbox(action: &Action) -> bool {
    matches!(action, Action::NewThread { prompt: Some(_), .. })
}

/// The workspace, the agent and the draft of the new thread of `entry`, which could not be kept, in place of what it was
/// to replace.
pub(crate) fn unkept(entry: &Entry, replaces: Option<(String, String)>) -> Option<(String, String, Draft)> {
    let Action::NewThread {
        workspace,
        agent,
        prompt: Some(prompt),
        images,
    } = &entry.command.action
    else {
        return None;
    };
    let names = images.iter().map(|image| image.name.clone());
    let draft = Draft {
        text: prompt.clone(),
        images: entry.images.iter().cloned().zip(names).collect(),
        replaces,
    };
    Some((workspace.clone(), agent.clone(), draft))
}

/// What a new terminal runs: the command `typed`, none for an empty line.
pub(crate) fn new_terminal(workspace: &str, typed: &str) -> Action {
    Action::NewTerminal {
        workspace: workspace.to_owned(),
        command: Some(typed.trim().to_owned()).filter(|line| !line.is_empty()),
    }
}

/// Where a new terminal opens: on the server `remote`, or on the Mac itself.
pub(crate) fn terminal_place(remote: Option<&str>) -> String {
    match remote {
        Some(server) => tf("Öffnet sich auf {} im Ordner des Projekts.", &[server]),
        None => t("Öffnet sich auf dem Mac im Ordner des Projekts.").to_owned(),
    }
}

/// The session and title of the terminal the server opened, or why none shows.
pub(crate) fn opened_terminal(answer: Result<Detail, Failure>) -> Result<(String, String), Failure> {
    match answer? {
        Detail::Text(TextTail {
            session: Some(session),
            title,
            ..
        }) => Ok((session, title)),
        _ => Err(Failure::Unclear(
            t("Die Antwort des Macs ließ sich nicht lesen.").to_owned(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::{Command, Demo, Source};

    use super::*;

    fn workspace() -> Workspace {
        Demo.workspaces().remove(0)
    }

    #[test]
    fn an_untrusted_folder_switches_orders_and_terminals_off_and_says_why() {
        let mut shown = workspace();
        let trusted = Sheet::of(&shown, || true);
        assert_eq!(
            (trusted.order, trusted.terminal, trusted.trust, trusted.message),
            (Some(true), true, false, None)
        );
        shown.trusted = false;
        let locked = Sheet::of(&shown, || true);
        assert_eq!(
            (locked.order, locked.terminal, locked.trust),
            (Some(false), false, true)
        );
        assert!(locked.message.is_some());
        assert!(!Sheet::of(&shown, || false).trust, "its server cannot");
        shown.runs_untrusted = true;
        let runs = Sheet::of(&shown, || true);
        assert_eq!(
            (runs.order, runs.terminal, runs.trust, runs.message),
            (Some(false), true, false, None)
        );
    }

    #[test]
    fn a_mac_that_names_no_agents_offers_the_usual_ones_unless_it_takes_no_orders() {
        let mut shown = workspace();
        assert_eq!(Sheet::of(&shown, || false).agents.len(), shown.agents.len());
        shown.agents.clear();
        assert_eq!(Sheet::of(&shown, || false).agents.len(), AGENTS.len());
        shown.orders = false;
        let none = Sheet::of(&shown, || false);
        assert_eq!((none.agents.len(), none.order), (0, None));
    }

    #[test]
    fn a_first_message_goes_with_its_images_and_only_a_message_waits_in_the_outbox() {
        let image = (PathBuf::from("/tmp/a.jpg"), Some("a.jpg".to_owned()));
        let empty = Asked::new(("app", "claude"), Some("  "), &[]);
        assert!(!waits_in_outbox(&empty.action));
        assert_eq!(empty.title, tf("Neuer Thread mit {}", &["Claude"]));
        let picture = Asked::new(("app", "claude"), Some(" "), std::slice::from_ref(&image));
        assert!(waits_in_outbox(&picture.action), "images alone are a message");
        assert_eq!(picture.images, std::slice::from_ref(&image.0));
        let asked = Asked::new(("app", "claude"), Some(" Fix it\nsoon "), &[image]);
        assert_eq!(asked.title, "Fix it");
        assert!(
            matches!(&asked.action, Action::NewThread { prompt: Some(text), images, .. }
            if text == "Fix it\nsoon" && images.len() == 1)
        );
        assert_ne!(below_title("Claude", 1), below_title("Claude", 2));
        assert_eq!(below_title("Claude", 0), "Claude");
    }

    #[test]
    fn a_thread_that_could_not_be_kept_returns_as_the_draft_it_was() {
        let image = (PathBuf::from("/tmp/a.jpg"), Some("a.jpg".to_owned()));
        let asked = Asked::new(("app", "claude"), Some("Fix it"), std::slice::from_ref(&image));
        let command = |action| Command {
            id: "c-1".into(),
            sent: 1.0,
            action,
            spoken: false,
        };
        let replaces = Some(("c-0".to_owned(), "row".to_owned()));
        let entry = Entry::new(command(asked.action), asked.images);
        let (workspace, agent, draft) = unkept(&entry, replaces.clone()).unwrap();
        assert_eq!((workspace.as_str(), agent.as_str()), ("app", "claude"));
        let whole = Draft {
            text: "Fix it".into(),
            images: vec![image],
            replaces,
        };
        assert_eq!(draft, whole);
        let terminal = Entry::new(command(new_terminal("app", "")), Vec::new());
        assert_eq!(unkept(&terminal, None), None);
    }

    #[test]
    fn a_new_terminal_opens_only_with_an_answer_that_names_it() {
        assert!(matches!(
            new_terminal("app", " "),
            Action::NewTerminal { command: None, .. }
        ));
        assert!(matches!(new_terminal("app", " top "), Action::NewTerminal { command: Some(top), .. } if top == "top"));
        let no = || Failure::Refused("no".into());
        assert_eq!(opened_terminal(Err(no())), Err(no()));
        assert!(
            opened_terminal(Ok(Detail::Busy(Vec::new()))).is_err(),
            "what a newer server may answer"
        );
        let mut tail = TextTail {
            title: "zsh".into(),
            ..TextTail::default()
        };
        assert!(opened_terminal(Ok(Detail::Text(tail.clone()))).is_err());
        tail.session = Some("t-9".into());
        assert_eq!(
            opened_terminal(Ok(Detail::Text(tail))),
            Ok(("t-9".into(), "zsh".into()))
        );
    }

    #[test]
    fn a_new_terminal_says_where_it_opens() {
        assert!(terminal_place(Some("box")).contains("box"));
        assert_ne!(terminal_place(None), terminal_place(Some("box")));
    }
}
