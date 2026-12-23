//! The rewind step of the `agent` scenario: a recorded session goes back to just before its second prompt (I6).

use std::path::PathBuf;

use super::agent::{NAME, QUESTION, controller_of, picture};
use super::agent_rows::squeezed;
use super::{check, give_up, give_up_saying};

pub(super) fn rewind(root: PathBuf) {
    let Some(controller) = controller_of(&root) else {
        return give_up(NAME, "the folder's window is open");
    };
    let Some(tab) = ide_ui_agent::probe::open_replay(&controller) else {
        return give_up(NAME, "the AI tab opens");
    };
    ide_ui_agent::probe::tab(&tab).feed(QUESTION);
    let thread = tab.snapshot();
    let main = thread.entries(&ide_thread::Lane::Main);
    let prompts: Vec<(usize, u64, String)> = main
        .iter()
        .enumerate()
        .filter_map(|(n, e)| match &e.kind {
            ide_thread::EntryKind::UserMessage(m) => Some((n, e.id.get(), m.text.clone())),
            _ => None,
        })
        .collect();
    let Some((cut, id, text)) = prompts.get(1).cloned() else {
        return give_up_saying(NAME, "the recording has two prompts", format!("{}", prompts.len()));
    };
    ide_ui_agent::probe::tab(&tab).rewind(id, 1);
    let rows = ide_ui_agent::probe::tab(&tab).inspect().rows;
    check(
        "rewinding keeps the turns before the prompt",
        rows == cut,
        format!("{rows} rows, {cut} before the prompt"),
    );
    check(
        "the rewound prompt goes back into the composer",
        ide_ui_agent::probe::tab(&tab).composer_text() == text,
        ide_ui_agent::probe::tab(&tab).composer_text(),
    );
    check(
        "the rewind waits for the agent to accept it",
        ide_ui_agent::probe::tab(&tab).rewind_pending(),
        "",
    );
    super::agent::when_drawn(root, move |root| {
        if let Some(controller) = controller_of(&root) {
            picture(&controller, "agent-rewind");
        }
        squeezed(root);
    });
}
