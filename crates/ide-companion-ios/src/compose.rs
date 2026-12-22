//! "New AI Thread" in a workspace: the agent from an action sheet, then an optional first message, sent to the Mac as
//! a command that opens the thread there; from the same sheet a new order of the Software Factory (E254) and a new
//! terminal (E259).

use std::path::PathBuf;
use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Action, Detail, TextTail, Workspace, jpegs};
use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIBarButtonItem, UITextField,
};
use splat_i18n::{t, tf};

use crate::appearance::ns;
use crate::outbox::Entry;
use crate::outbox::deliver;
use crate::outbox::send;
use crate::sessions::SessionsController;
use crate::{remote, ui_helpers, write_sheet};

/// The agents offered when the workspace's Mac does not list its own yet.
const AGENTS: [(&str, &str); 2] = [("claude", "Claude"), ("codex", "Codex")];
/// How long after asking for a new thread the list is read again.
const LIST_AGAIN: std::time::Duration = std::time::Duration::from_secs(2);

/// The first message a new thread's dialog starts from.
#[derive(Debug, Clone, Default)]
pub(crate) struct Draft {
    pub(crate) text: String,
    /// The files of its images, with their names.
    pub(crate) images: Vec<(PathBuf, Option<String>)>,
    /// The command in the outbox whose prompt this is, and its row; both stay until the new one is kept in its place.
    pub(crate) replaces: Option<(String, String)>,
}

/// Offers the agents of `workspace` for a new thread in a sheet from `item`; `demo` sends nothing.
pub(crate) fn offer(from: &SessionsController, item: &UIBarButtonItem, workspace: &Workspace, demo: bool) {
    let mtm = from.mtm();
    let sheet = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        None,
        None,
        UIAlertControllerStyle::ActionSheet,
        mtm,
    );
    // A Mac that says whether it takes orders lists its agents itself, even none.
    let agents: Vec<(String, String)> = if workspace.agents.is_empty() && workspace.orders {
        AGENTS
            .iter()
            .map(|(id, name)| (id.to_string(), name.to_string()))
            .collect()
    } else {
        workspace
            .agents
            .iter()
            .map(|a| (a.id.clone(), a.name.clone()))
            .collect()
    };
    for (id, name) in agents {
        let weak = Weak::from(from);
        let workspace = workspace.id.clone();
        let title = name.clone();
        let pick = RcBlock::new(move |_: NonNull<UIAlertAction>| {
            if let Some(from) = weak.load() {
                ask_prompt(&from, (&workspace, &id, &name), demo, Draft::default());
            }
        });
        sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(&title)),
            UIAlertActionStyle::Default,
            Some(&pick),
            mtm,
        ));
    }
    let weak = Weak::from(from);
    let workspace_id = workspace.id.clone();
    let order = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        if let Some(from) = weak.load() {
            ask_order(&from, &workspace_id, demo, String::new());
        }
    });
    let new_order = UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Neuer Auftrag"))),
        UIAlertActionStyle::Default,
        Some(&order),
        mtm,
    );
    new_order.setEnabled(workspace.trusted);
    let orders = workspace.orders.then_some(new_order);
    let weak = Weak::from(from);
    let workspace_id = workspace.id.clone();
    let remote = crate::direct::server_of(workspace);
    let terminal = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        if let Some(from) = weak.load() {
            ask_terminal(&from, &workspace_id, remote.clone(), demo);
        }
    });
    let new_terminal = UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Neues Terminal"))),
        UIAlertActionStyle::Default,
        Some(&terminal),
        mtm,
    );
    new_terminal.setEnabled(workspace.runs());
    if !workspace.runs() {
        sheet.setMessage(Some(&ns(t(
            "Aufträge und Terminals gibt es nur in Ordnern, denen du vertraust.",
        ))));
    }
    if let Some(new_order) = &orders {
        sheet.addAction(new_order);
    }
    sheet.addAction(&new_terminal);
    if !workspace.runs() && from.can_trust(&workspace.id) {
        let (weak, shown) = (Weak::from(from), workspace.clone());
        let trust = RcBlock::new(move |_: NonNull<UIAlertAction>| {
            if let Some(from) = weak.load() {
                crate::workspaces::manage::ask_trust(from.as_super().as_super(), &shown, demo);
            }
        });
        sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
            Some(&ns(t("Ordner vertrauen"))),
            UIAlertActionStyle::Default,
            Some(&trust),
            mtm,
        ));
    }
    sheet.addAction(&cancel(mtm));
    if let Some(popover) = sheet.popoverPresentationController() {
        popover.setSourceItem(Some(ProtocolObject::from_ref(item)));
    }
    from.presentViewController_animated_completion(&sheet, true, None);
}

fn cancel(mtm: MainThreadMarker) -> Retained<UIAlertAction> {
    UIAlertAction::actionWithTitle_style_handler(Some(&ns(t("Abbrechen"))), UIAlertActionStyle::Cancel, None, mtm)
}

/// Asks for the first message to agent `agent`, called `name`, in `workspace`, starting from `draft`, then sends the
/// command and shows the thread as being opened.
pub(crate) fn ask_prompt(
    from: &SessionsController,
    (workspace, agent, name): (&str, &str, &str),
    demo: bool,
    draft: Draft,
) {
    let mtm = from.mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(t("Neuer AI-Thread"))),
        Some(&ns(&match draft.images.len() {
            0 => name.to_owned(),
            1 => format!("{name}\n{}", t("1 Bild")),
            n => format!("{name}\n{}", tf("{} Bilder", &[&n.to_string()])),
        })),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    let hint = tf("Nachricht an {}", &[name]);
    let agent = agent.to_owned();
    let Draft {
        text: draft,
        images,
        replaces,
    } = draft;
    let setup = RcBlock::new(move |field: NonNull<UITextField>| {
        // SAFETY: UIKit passes the alert's new text field, valid for the call.
        let field = unsafe { field.as_ref() };
        field.setPlaceholder(Some(&ns(&hint)));
        field.setText(Some(&ns(&draft)));
    });
    alert.addTextFieldWithConfigurationHandler(Some(&setup));
    let weak_alert = Weak::from(&*alert);
    let weak_from = Weak::from(from);
    let workspace = workspace.to_owned();
    let open = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        let prompt = weak_alert
            .load()
            .and_then(|a| a.textFields())
            .and_then(|fields| fields.firstObject())
            .and_then(|field| field.text())
            .map(|text| text.to_string().trim().to_owned())
            .filter(|text| !text.is_empty() || !images.is_empty());
        let action = Action::NewThread {
            workspace: workspace.clone(),
            agent: agent.clone(),
            images: jpegs(images.iter().map(|(_, name)| name.clone())),
            prompt: prompt.clone(),
        };
        let Some(from) = weak_from.load() else { return };
        let title = crate::sessions::title(prompt.as_deref().unwrap_or_default(), &agent);
        let row = from.opening(&title, &agent);
        if !demo {
            let files = images.iter().map(|(path, _)| path.clone()).collect();
            send(&from, (action, files), row, replaces.clone());
        }
    });
    let confirm = UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Öffnen"))),
        UIAlertActionStyle::Default,
        Some(&open),
        mtm,
    );
    alert.addAction(&cancel(mtm));
    alert.addAction(&confirm);
    alert.setPreferredAction(Some(&confirm));
    from.presentViewController_animated_completion(&alert, true, None);
}

/// Has the Mac open the thread under a command the row hangs on (E417); a thread it did not open loses its row, and
/// the iPhone tells why. One with a first prompt goes through the outbox (F8).
fn send(
    from: &SessionsController,
    (action, images): (Action, Vec<PathBuf>),
    row: String,
    replaces: Option<(String, String)>,
) {
    let back = Weak::from(from);
    let command = crate::link::command(action);
    from.opening_sent(&row, &command.id);
    crate::diag::note(&command.id, "new-thread");
    // A server that keeps its tabs lists the new one before it answered (E442), so the list is read again soon.
    remote::after(from.mtm(), LIST_AGAIN, |_| crate::link::refresh_macs());
    if matches!(&command.action, Action::NewThread { prompt: Some(_), .. }) {
        return keep(from, Entry::new(command, images), row, replaces);
    }
    if let Some((old, shown)) = replaces {
        crate::diag::note(&old, "its text was removed by the user");
        send::settle(&[old]);
        from.not_opened(&shown);
    }
    remote::deliver(from.mtm(), command, Vec::new(), move |_, done| {
        let Some(from) = back.load() else { return };
        let why = match done {
            Ok(()) => {
                from.opened(&row);
                return crate::link::refresh_macs();
            }
            Err(why) => why,
        };
        from.not_opened(&row);
        ui_helpers::alert(
            from.as_super().as_super(),
            t("Thread nicht geöffnet"),
            &why.into_reason(),
        );
    });
}

/// Keeps `entry`, a new thread with its first prompt, in the outbox, whose deliverer sends it under its id until the
/// server answered; the screen hears the answer. It takes the place of the prompt it `replaces`, if any, in one write. Where
/// it cannot be kept, row `row` goes and the prompt returns as a draft.
fn keep(from: &SessionsController, entry: Entry, row: String, replaces: Option<(String, String)>) {
    let Action::NewThread {
        workspace,
        agent,
        prompt: Some(prompt),
        images,
    } = entry.command.action.clone()
    else {
        return;
    };
    let names = images.into_iter().map(|image| image.name);
    let images: Vec<(PathBuf, Option<String>)> = entry.images.iter().cloned().zip(names).collect();
    let back = Weak::from(from);
    let old = replaces.as_ref().map(|(old, _)| old.clone());
    send::keep_instead(from.mtm(), old, entry, move |mtm, kept| {
        let from = back.load();
        let unkept = match kept {
            Ok(()) => {
                if let (Some(from), Some((_, shown))) = (&from, &replaces) {
                    from.not_opened(shown);
                }
                return deliver::pump(mtm);
            }
            Err(unkept) => unkept,
        };
        let Some(from) = from else { return };
        from.not_opened(&row);
        let name = crate::appearance::agent_name(&agent);
        let draft = Draft {
            text: prompt,
            images,
            replaces,
        };
        let again = Box::new(move |from: &SessionsController| {
            ask_prompt(from, (&workspace, &agent, &name), false, draft.clone());
        });
        crate::sessions::not_kept(&from, unkept.reason(), again);
    });
}

/// Asks for what a new order in `workspace` should do, starting from `draft`, its first line the title, and starts it
/// on the Mac.
fn ask_order(from: &SessionsController, workspace: &str, demo: bool, draft: String) {
    let workspace = workspace.to_owned();
    let weak = Weak::from(from);
    write_sheet::present_draft(
        from.as_super().as_super(),
        (
            t("Neuer Auftrag"),
            t("Was soll die Software Factory bauen? Die erste Zeile wird der Titel."),
            t("Starten"),
        ),
        &draft,
        move |text| {
            let Some(from) = weak.load() else { return };
            let action = Action::NewOrder {
                workspace: workspace.clone(),
                text: text.clone(),
            };
            let back = Weak::from(&*from);
            remote::act(from.mtm(), action, demo, move |_, done| {
                if let (Some(from), Err(why)) = (back.load(), done) {
                    refused(&from, workspace, demo, text, &why);
                }
            });
        },
    );
}

/// Tells why the Mac did not start the order `text`, which the user may edit and send again.
fn refused(from: &SessionsController, workspace: String, demo: bool, text: String, why: &str) {
    let mtm = from.mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(t("Auftrag nicht gestartet"))),
        Some(&ns(why)),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    let weak = Weak::from(from);
    let again = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        if let Some(from) = weak.load() {
            ask_order(&from, &workspace, demo, text.clone());
        }
    });
    alert.addAction(&cancel(mtm));
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Bearbeiten"))),
        UIAlertActionStyle::Default,
        Some(&again),
        mtm,
    ));
    from.presentViewController_animated_completion(&alert, true, None);
}

/// Asks for a command for a new terminal in `workspace`, which may stay empty, opens the terminal on the Mac, or on
/// the server `remote` it runs on, and then shows it (E259).
fn ask_terminal(from: &SessionsController, workspace: &str, remote: Option<String>, demo: bool) {
    let weak = Weak::from(from);
    let workspace = workspace.to_owned();
    crate::screen::ask_line(
        from.as_super().as_super(),
        t("Neues Terminal"),
        &match remote.as_deref() {
            Some(server) => tf("Öffnet sich auf {} im Ordner des Projekts.", &[server]),
            None => t("Öffnet sich auf dem Mac im Ordner des Projekts.").to_owned(),
        },
        t("Befehl (optional)"),
        t("Öffnen"),
        move |line| {
            let Some(from) = weak.load() else { return };
            let command = Some(line.trim().to_owned()).filter(|line| !line.is_empty());
            let action = Action::NewTerminal {
                workspace: workspace.clone(),
                command,
            };
            let back = Weak::from(&*from);
            let remote = remote.clone();
            remote::ask(from.mtm(), action, demo, move |mtm, answer| {
                let Some(from) = back.load() else { return };
                match answer {
                    Ok(Detail::Text(TextTail {
                        session: Some(session),
                        title,
                        ..
                    })) => {
                        let screen = crate::terminal::controller(mtm, &session, &title, remote.as_deref(), demo);
                        if let Some(navigation) = from.navigationController() {
                            navigation.pushViewController_animated(&screen, true);
                        }
                    }
                    Ok(_) => ui_helpers::alert(
                        from.as_super().as_super(),
                        t("Terminal nicht geöffnet"),
                        t("Die Antwort des Macs ließ sich nicht lesen."),
                    ),
                    Err(why) => ui_helpers::alert(from.as_super().as_super(), t("Terminal nicht geöffnet"), &why),
                }
            });
        },
    );
}
