//! A command for a workspace whose folder is still being read waits for the folder, instead of being refused as one
//! for a folder nobody trusts.

use std::rc::Rc;

use ide_companion::Action;
use ide_thread::Attachment;

use super::execute_now;
use crate::answer::Answer;
use crate::back::with_state;
use crate::finding::{find_workspace, no_workspace};
use crate::host::sidebar_host;
use crate::state::State;

/// The answer of a command that waits, refused when the workspace closes before its folder is there.
struct Waiting(Option<Answer>);

impl Drop for Waiting {
    fn drop(&mut self) {
        if let Some(answer) = self.0.take() {
            answer.refuse(no_workspace());
        }
    }
}

/// Carries out `action` with `attachments`, once the folder of the workspace it names is read.
pub(crate) fn execute(cx: &Rc<State>, prefix: &str, action: &Action, attachments: Vec<Attachment>, answer: Answer) {
    let opening = workspace_of(action)
        .and_then(|workspace| find_workspace(cx, prefix, workspace))
        .filter(|workspace| sidebar_host().is_opening(*workspace));
    let Some(workspace) = opening else {
        return execute_now(cx, prefix, action, attachments, answer);
    };
    let (prefix, action, mut waiting) = (prefix.to_owned(), action.clone(), Waiting(Some(answer)));
    let back = cx.back();
    sidebar_host().when_opened(
        workspace,
        Box::new(move || {
            with_state(&back, |cx| {
                if let Some(answer) = waiting.0.take() {
                    execute_now(cx, &prefix, &action, attachments, answer);
                }
            });
        }),
    );
}

/// The workspace `action` starts or changes something in.
fn workspace_of(action: &Action) -> Option<&str> {
    match action {
        Action::NewThread { workspace, .. }
        | Action::NewTerminal { workspace, .. }
        | Action::NewOrder { workspace, .. }
        | Action::CreateFile { workspace, .. }
        | Action::SaveFile { workspace, .. }
        | Action::Commit { workspace, .. }
        | Action::Push { workspace, .. }
        | Action::RerunCi { workspace, .. }
        | Action::FixCi { workspace, .. } => Some(workspace),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::Forwarded;

    use super::*;
    use crate::finding::not_trusted;
    use crate::testing::{Room, answer, id_of, stage};

    #[test]
    fn a_command_waits_for_its_workspaces_folder_and_is_refused_when_that_closes_first() {
        let stage = stage(vec![Room::new(1, None).untrusted()]);
        let (cx, _) = stage.linked("mac");
        let new_terminal = Action::NewTerminal {
            workspace: id_of(&cx, "mac", 1),
            command: None,
        };
        stage.opens(true);
        let (sent, waits) = answer();
        execute(&cx, "mac", &new_terminal, Vec::new(), sent);
        assert!(waits.try_recv().is_err());
        for waiting in stage.held() {
            waiting();
        }
        assert_eq!(waits.try_recv().ok(), Some(Forwarded::refused(not_trusted())));
        let (sent, dropped) = answer();
        execute(&cx, "mac", &new_terminal, Vec::new(), sent);
        drop(stage.held());
        assert_eq!(dropped.try_recv().ok(), Some(Forwarded::refused(no_workspace())));
        stage.opens(false);
        let (sent, at_once) = answer();
        execute(&cx, "mac", &new_terminal, Vec::new(), sent);
        assert!(at_once.try_recv().is_ok());
    }
}
