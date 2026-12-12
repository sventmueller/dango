//! The iPhone's entry to direct servers: a bar button that lists the paired servers with their state, pairs another by
//! its address and code, and forgets one.

use std::ptr::NonNull;

use block2::RcBlock;
use dispatch2::{DispatchQueue, MainThreadBound};
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::NSArray;
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle,
    UIBarButtonItem, UIImage, UIViewController,
};
use splat_i18n::{t, tf};

use super::{Connection, Server, keychain, pair};
use crate::look::{guarded, ns};

/// The name the server lists the iPhone under.
const DEVICE: &str = "iPhone";

/// Adds the button to the leading items of `controller`'s navigation bar.
pub(crate) fn add_button(controller: &UIViewController) {
    let mtm = controller.mtm();
    let action = crate::tap::action(controller, open);
    let item = UIBarButtonItem::initWithPrimaryAction(UIBarButtonItem::alloc(mtm), Some(&action));
    item.setImage(UIImage::systemImageNamed(&ns("network")).as_deref());
    item.setAccessibilityLabel(Some(&ns(t("Server direkt"))), mtm);
    let navigation = controller.navigationItem();
    let mut items: Vec<Retained<UIBarButtonItem>> = navigation
        .leftBarButtonItems()
        .map(|items| items.to_vec())
        .unwrap_or_default();
    items.push(item);
    navigation.setLeftBarButtonItems(Some(&NSArray::from_retained_slice(&items)));
}

/// The sheet of paired servers and what can be done with them.
fn open(from: &UIViewController) {
    let mtm = from.mtm();
    let sheet = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(t("Server direkt"))),
        Some(&ns(t(
            "Über Tailscale oder einen Tunnel erreicht das iPhone einen Server ohne den Umweg über iCloud.",
        ))),
        UIAlertControllerStyle::ActionSheet,
        mtm,
    );
    for server in keychain::load() {
        let shown = server.clone();
        sheet.addAction(&button(from, &server.name, UIAlertActionStyle::Default, move |from| {
            check(from, shown.clone());
        }));
        let name = server.name.clone();
        sheet.addAction(&button(
            from,
            &tf("„{}“ vergessen", &[&server.name]),
            UIAlertActionStyle::Destructive,
            move |_| forget(&name),
        ));
    }
    sheet.addAction(&button(
        from,
        t("Server koppeln …"),
        UIAlertActionStyle::Default,
        ask_address,
    ));
    sheet.addAction(&UIAlertAction::actionWithTitle_style_handler(
        Some(&ns(t("Abbrechen"))),
        UIAlertActionStyle::Cancel,
        None,
        mtm,
    ));
    from.presentViewController_animated_completion(&sheet, true, None);
}

fn ask_address(from: &UIViewController) {
    crate::screen::ask_line(
        from,
        t("Server koppeln"),
        t("Die Adresse des Servers im Tailnet oder der eines Tunnels, mit Port, wenn er nicht 7341 ist."),
        "box.tailnet.ts.net",
        t("Weiter"),
        {
            let from = Weak::from(from);
            move |address| {
                if let Some(from) = from.load() {
                    ask_code(&from, address);
                }
            }
        },
    );
}

fn ask_code(from: &UIViewController, address: String) {
    let weak = Weak::from(from);
    crate::screen::ask_line(
        from,
        t("Kopplungscode"),
        t(
            "Der Code, den der Server zeigt: auf dem Mac in den Einstellungen unter Server, unter Linux mit „ide-server pair“.",
        ),
        "123 456",
        t("Koppeln"),
        move |code| {
            let Some(from) = weak.load() else { return };
            let address = address.clone();
            in_background(
                &from,
                move || pair(&address, &code, DEVICE),
                |from, paired| match paired {
                    Ok(server) => {
                        let name = server.name.clone();
                        match remember(server) {
                            Ok(()) => crate::screen::alert(
                                from,
                                t("Gekoppelt"),
                                &tf("„{}“ ist jetzt direkt erreichbar.", &[&name]),
                            ),
                            Err(why) => crate::screen::alert(from, t("Nicht gekoppelt"), &why),
                        }
                    }
                    Err(why) => crate::screen::alert(from, t("Nicht gekoppelt"), &why.to_string()),
                },
            );
        },
    );
}

/// Connects to `server` and tells what it holds, or why it does not answer.
fn check(from: &UIViewController, server: Server) {
    let name = server.name.clone();
    in_background(
        from,
        move || {
            let mut connection = Connection::open(&server, ide_product::VERSION)?;
            let status = connection.status()?;
            let snapshot = match connection.companion_snapshot() {
                Ok(snapshot) => snapshot,
                Err(_) => super::snapshot(&server.name, &status, &connection.terminals()?),
            };
            Ok::<_, std::io::Error>((connection.address, status, snapshot))
        },
        move |from, found| match found {
            Ok((address, status, snapshot)) => crate::screen::alert(
                from,
                &name,
                &tf(
                    "Verbunden über {}, Version {}: {} Sitzungen in {} Arbeitsbereichen.",
                    &[
                        &address,
                        &status.version,
                        &snapshot.sessions.len().to_string(),
                        &snapshot.workspaces.len().to_string(),
                    ],
                ),
            ),
            Err(why) => crate::screen::alert(
                from,
                &name,
                &tf("Nicht direkt erreichbar, es bleibt iCloud: {}", &[&why.to_string()]),
            ),
        },
    );
}

fn remember(server: Server) -> Result<(), String> {
    let mut servers = keychain::load();
    servers.retain(|known| known.name != server.name);
    servers.push(server);
    keychain::save(&servers)
}

fn forget(name: &str) {
    let mut servers = keychain::load();
    servers.retain(|known| known.name != name);
    if let Err(why) = keychain::save(&servers) {
        eprintln!("companion: cannot forget the server: {why}");
    }
}

/// Runs `work` off the main thread, which waits for the network, then `done` with its result over `from`, if it is
/// still there.
fn in_background<T: Send + 'static>(
    from: &UIViewController,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&UIViewController, T) + 'static,
) {
    let back = MainThreadBound::new((Weak::from(from), done), from.mtm());
    let spawned = std::thread::Builder::new()
        .name("companion-direct".into())
        .spawn(move || {
            let result = work();
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                let (weak, done) = back.into_inner(mtm);
                if let Some(from) = weak.load() {
                    guarded((), || done(&from, result));
                }
            });
        });
    if let Err(error) = spawned {
        eprintln!("companion: cannot reach the server: {error}");
    }
}

fn button(
    from: &UIViewController,
    title: &str,
    style: UIAlertActionStyle,
    f: impl Fn(&UIViewController) + 'static,
) -> Retained<UIAlertAction> {
    let weak = Weak::from(from);
    let block = RcBlock::new(move |_: NonNull<UIAlertAction>| {
        if let Some(from) = weak.load() {
            guarded((), || f(&from));
        }
    });
    UIAlertAction::actionWithTitle_style_handler(Some(&ns(title)), style, Some(&block), from.mtm())
}
