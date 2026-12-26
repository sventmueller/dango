//! The mentions step of the `agent` scenario: completing `@` mentions, the editor's selection as context and a
//! terminal for `@terminal`.

use std::path::PathBuf;

use ide_ui_agent::AgentKey;

use super::agent::{NAME, controller_of, picture, tab_of, terminal, when_drawn};
use super::{check, give_up, helpers};
use crate::selftest::helpers::editor_in;

pub(super) fn mentions(root: PathBuf, key: AgentKey, first: AgentKey) {
    let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
        return give_up(NAME, "the folder's window and the AI tab are open");
    };
    let labels = ide_ui_agent::probe::tab(&tab).suggestion_labels();
    check(
        "typing @ offers the project's files",
        labels.iter().any(|l| l == "README.md"),
        labels.join(", "),
    );
    tab.submit();
    ide_ui_agent::probe::tab(&tab).type_in_composer(&format!("{}@ter", ide_ui_agent::probe::tab(&tab).composer_text()));
    let labels = ide_ui_agent::probe::tab(&tab).suggestion_labels();
    tab.submit();
    check(
        "a chosen completion becomes a mention",
        ide_ui_agent::probe::tab(&tab).composer_text() == "schau dir @README.md @terminal ",
        format!(
            "{:?} after {}",
            ide_ui_agent::probe::tab(&tab).composer_text(),
            labels.join(", ")
        ),
    );
    let readme = root.join("README.md");
    controller.tabs().open_file(&readme);
    if let Some(editor) = editor_in(&controller, &readme) {
        editor.setSelectedRange(objc2_foundation::NSRange::new(0, 7));
    }
    tab.select();
    tab.focus_composer();
    check(
        "the editor's selection is offered as context",
        ide_ui_agent::probe::tab(&tab).has_offer(),
        "",
    );
    tab.use_selection();
    // Whether the selection lies outside the project is looked up on the disk lane.
    let attached = move || tab_of(key).is_some_and(|tab| ide_ui_agent::probe::tab(&tab).attachments_arriving() == 0);
    helpers::wait_until(attached, move |_| selection(root, key, first));
}

/// The editor's selection as an attachment, and a terminal for `@terminal`.
fn selection(root: PathBuf, key: AgentKey, first: AgentKey) {
    let (Some(controller), Some(tab)) = (controller_of(&root), tab_of(key)) else {
        return give_up(NAME, "the folder's window and the AI tab are open");
    };
    let names = ide_ui_agent::probe::tab(&tab).attachment_names();
    check(
        "the offered selection becomes an attachment",
        names.iter().any(|n| n.ends_with("README.md")),
        names.join(", "),
    );
    crate::terminal::open_tab(&controller, Some(&root));
    tab.select();
    when_drawn(root, move |root| {
        if let Some(controller) = controller_of(&root) {
            picture(&controller, "agent-context");
        }
        let shell = root.clone();
        let output = move || controller_of(&shell).is_some_and(|c| ide_ui_agent::probe::terminal_context(&c));
        helpers::wait_until(output, move |_| terminal(root, first));
    });
}
