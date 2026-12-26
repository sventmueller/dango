//! "New AI Thread" in a workspace: the agent from an action sheet, then an optional first message, sent to the Mac as
//! a command that opens the thread there; from the same sheet a new order of the Software Factory (E254) and a new
//! terminal (E259).

use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Action, Workspace};
use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly, Message};
use objc2_ui_kit::{
    UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIBarButtonItem, UITextField,
    UIViewController,
};
use splat_i18n::{t, tf};

use crate::appearance::ns;
use crate::compose_model::{
    Asked, Sheet, below_title, new_terminal, opened_terminal, terminal_place, unkept, waits_in_outbox,
};
use crate::deliver;
use crate::outbox::Entry;
use crate::prompts;
use crate::sessions_model::unopened::Draft;
use crate::{remote, ui_helpers, write_sheet};

/// How long after asking for a new thread the list is read again.
const LIST_AGAIN: std::time::Duration = std::time::Duration::from_secs(2);

/// The screen that new threads, orders and terminals are asked for from, which lists them.
pub(crate) trait SessionList: Message + AsRef<UIViewController> + 'static {
    /// A thread of `agent` titled `title` was asked for; gives the id of the row that stands for it.
    fn opening(&self, title: &str, agent: &str) -> String;
    /// Row `id`'s thread is opened by command `command`, which goes out now.
    fn opening_sent(&self, id: &str, command: &str);
    /// Row `id`'s command was carried out.
    fn opened(&self, id: &str);
    /// Row `id` goes, as its thread was not opened.
    fn not_opened(&self, id: &str);
    fn show_terminal(&self, session: &str, title: &str, animated: bool);
    /// Whether the server of `workspace` trusts its folder when the iPhone asks.
    fn can_trust(&self, workspace: &str) -> bool;
}

/// Offers the agents of `workspace` for a new thread in a sheet from `item`; `demo` sends nothing.
pub(crate) fn offer<C: SessionList>(from: &C, item: &UIBarButtonItem, workspace: &Workspace, demo: bool) {
    let mtm = from.as_ref().mtm();
    let sheet = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        None,
        None,
        UIAlertControllerStyle::ActionSheet,
        mtm,
    );
    let offered = Sheet::of(workspace, || from.can_trust(&workspace.id));
    for (id, name) in offered.agents {
        let weak = Weak::from(from);
        let workspace = workspace.id.clone();
        let title = name.clone();
        let pick = RcBlock::new(move |_: NonNull<UIAlertAction>| {
            if let Some(from) = weak.load() {
                ask_prompt(&*from, (&workspace, &id, &name), demo, Draft::default());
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
            ask_order(&*from, &workspace_id, demo, String::new());
        }
    });
    let new_order = UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Neuer Auftrag"))),
        UIAlertActionStyle::Default,
        Some(&order),
        mtm,
    );
    if let Some(enabled) = offered.order {
        new_order.setEnabled(enabled);
        sheet.addAction(&new_order);
    }
    let weak = Weak::from(from);
    let workspace_id = workspace.id.clone();
    let remote = crate::direct::server_of(workspace);
    let terminal = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        if let Some(from) = weak.load() {
            ask_terminal(&*from, from.as_ref(), &workspace_id, remote.as_deref(), demo);
        }
    });
    let new_terminal = UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Neues Terminal"))),
        UIAlertActionStyle::Default,
        Some(&terminal),
        mtm,
    );
    new_terminal.setEnabled(offered.terminal);
    sheet.setMessage(offered.message.map(ns).as_deref());
    sheet.addAction(&new_terminal);
    if offered.trust {
        let (weak, shown) = (Weak::from(from), workspace.clone());
        let trust = RcBlock::new(move |_: NonNull<UIAlertAction>| {
            if let Some(from) = weak.load() {
                crate::create::ask_trust(from.as_ref(), &shown, demo);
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
    from.as_ref()
        .presentViewController_animated_completion(&sheet, true, None);
}

fn cancel(mtm: MainThreadMarker) -> Retained<UIAlertAction> {
    UIAlertAction::actionWithTitle_style_handler(Some(&ns(t("Abbrechen"))), UIAlertActionStyle::Cancel, None, mtm)
}

/// Asks for the first message to agent `agent`, called `name`, in `workspace`, starting from `draft`, then sends the
/// command and shows the thread as being opened.
pub(crate) fn ask_prompt<C: SessionList>(
    from: &C,
    (workspace, agent, name): (&str, &str, &str),
    demo: bool,
    draft: Draft,
) {
    let mtm = from.as_ref().mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(t("Neuer AI-Thread"))),
        Some(&ns(&below_title(name, draft.images.len()))),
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
        let typed = weak_alert
            .load()
            .and_then(|a| a.textFields())
            .and_then(|fields| fields.firstObject())
            .and_then(|field| field.text())
            .map(|text| text.to_string());
        let Some(from) = weak_from.load() else { return };
        let asked = Asked::new((&workspace, &agent), typed.as_deref(), &images);
        let row = from.opening(&asked.title, &agent);
        if !demo {
            send(&*from, asked, row, replaces.clone());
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
    from.as_ref()
        .presentViewController_animated_completion(&alert, true, None);
}

/// Has the Mac open the thread under a command the row hangs on; a thread it did not open loses its row, and the iPhone
/// tells why. One with a first prompt goes through the outbox.
fn send<C: SessionList>(from: &C, asked: Asked, row: String, replaces: Option<(String, String)>) {
    let back = Weak::from(from);
    let command = crate::link::command(asked.action);
    from.opening_sent(&row, &command.id);
    crate::diag::note(&command.id, "new-thread");
    // A server that keeps its tabs lists the new one before it answered, so the list is read again soon.
    crate::later::after(from.as_ref().mtm(), LIST_AGAIN, |_| crate::signals::refresh_macs());
    if waits_in_outbox(&command.action) {
        return keep(from, Entry::new(command, asked.images), row, replaces);
    }
    if let Some((old, shown)) = replaces {
        crate::diag::note(&old, "its text was removed by the user");
        prompts::settle(&[old]);
        from.not_opened(&shown);
    }
    remote::deliver(from.as_ref().mtm(), command, Vec::new(), move |_, done| {
        let Some(from) = back.load() else { return };
        let why = match done {
            Ok(()) => {
                from.opened(&row);
                return crate::signals::refresh_macs();
            }
            Err(why) => why,
        };
        from.not_opened(&row);
        ui_helpers::alert(from.as_ref(), t("Thread nicht geöffnet"), &why.into_reason());
    });
}

/// Keeps `entry`, a new thread with its first prompt, in the outbox, whose deliverer sends it under its id until the
/// server answered; the screen hears the answer. It takes the place of the prompt it `replaces`, if any, in one write. Where
/// it cannot be kept, row `row` goes and the prompt returns as a draft.
fn keep<C: SessionList>(from: &C, entry: Entry, row: String, replaces: Option<(String, String)>) {
    let returned = unkept(&entry, replaces.clone());
    let back = Weak::from(from);
    let old = replaces.as_ref().map(|(old, _)| old.clone());
    prompts::keep_instead(from.as_ref().mtm(), old, entry, move |mtm, kept| {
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
        let Some((workspace, agent, draft)) = returned else {
            return;
        };
        let name = crate::appearance::agent_name(&agent);
        let again = Box::new(move |from: &C| {
            ask_prompt(from, (&workspace, &agent, &name), false, draft.clone());
        });
        not_kept(&*from, unkept.reason(), again);
    });
}

/// Asks for what a new order in `workspace` should do, starting from `draft`, its first line the title, and starts it
/// on the Mac.
fn ask_order<C: SessionList>(from: &C, workspace: &str, demo: bool, draft: String) {
    let workspace = workspace.to_owned();
    let weak = Weak::from(from);
    write_sheet::present_draft(
        from.as_ref(),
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
            remote::act(from.as_ref().mtm(), action, demo, move |_, done| {
                if let (Some(from), Err(why)) = (back.load(), done) {
                    refused(&*from, workspace, demo, text, why.reason());
                }
            });
        },
    );
}

/// Tells why the Mac did not start the order `text`, which the user may edit and send again.
fn refused<C: SessionList>(from: &C, workspace: String, demo: bool, text: String, why: &str) {
    let mtm = from.as_ref().mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(t("Auftrag nicht gestartet"))),
        Some(&ns(why)),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    let weak = Weak::from(from);
    let again = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        if let Some(from) = weak.load() {
            ask_order(&*from, &workspace, demo, text.clone());
        }
    });
    alert.addAction(&cancel(mtm));
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Bearbeiten"))),
        UIAlertActionStyle::Default,
        Some(&again),
        mtm,
    ));
    from.as_ref()
        .presentViewController_animated_completion(&alert, true, None);
}

/// Asks on `front` for a command for a new terminal in `workspace`, which may stay empty, opens the terminal on the Mac, or on
/// the server `remote` it runs on, and then shows it.
pub(crate) fn ask_terminal<C: SessionList>(
    from: &C,
    front: &objc2_ui_kit::UIViewController,
    workspace: &str,
    remote: Option<&str>,
    demo: bool,
) {
    let (weak, front_weak) = (Weak::from(from), Weak::from(front));
    let workspace = workspace.to_owned();
    crate::ui_helpers::ask_line(
        front,
        t("Neues Terminal"),
        &terminal_place(remote),
        t("Befehl (optional)"),
        t("Öffnen"),
        move |line| {
            let Some(from) = weak.load() else { return };
            let action = new_terminal(&workspace, &line);
            let (back, front) = (Weak::from(&*from), front_weak.clone());
            remote::ask(from.as_ref().mtm(), action, demo, move |_, answer| {
                let (Some(from), Some(front)) = (back.load(), front.load()) else {
                    return;
                };
                match opened_terminal(answer) {
                    Ok((session, title)) => from.show_terminal(&session, &title, true),
                    Err(why) => ui_helpers::alert(&front, t("Terminal nicht geöffnet"), why.reason()),
                }
            });
        },
    );
}

/// Says on `from` that a new thread was not opened, as its prompt could not be kept for reason `why`, and offers to
/// edit the prompt with `again` or discard it.
fn not_kept<C: SessionList>(from: &C, why: &str, again: Box<dyn Fn(&C)>) {
    let mtm = from.as_ref().mtm();
    let alert = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(t("Thread nicht geöffnet"))),
        Some(&ns(why)),
        UIAlertControllerStyle::Alert,
        mtm,
    );
    alert.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Verwerfen"))),
        UIAlertActionStyle::Destructive,
        None,
        mtm,
    ));
    let weak = Weak::from(from);
    let edit = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        if let Some(from) = weak.load() {
            again(&from);
        }
    });
    let edit = UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Bearbeiten"))),
        UIAlertActionStyle::Default,
        Some(&edit),
        mtm,
    );
    alert.addAction(&edit);
    alert.setPreferredAction(Some(&edit));
    from.as_ref()
        .presentViewController_animated_completion(&alert, true, None);
}
