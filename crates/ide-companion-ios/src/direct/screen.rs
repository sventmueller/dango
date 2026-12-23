//! The iPhone's entry to direct servers: a sheet from the settings that forgets a paired server, connects to one that
//! does not answer, and pairs another by its address and code.

use std::ptr::NonNull;

use block2::RcBlock;
use dispatch2::{DispatchQueue, MainThreadBound};
use ide_wire_types::capability::PHONE;
use objc2::rc::{Retained, Weak};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{UIAlertAction, UIAlertActionStyle, UIAlertController, UIAlertControllerStyle, UIViewController};
use splat_i18n::{t, tf};

use super::fit::words;
use super::known::{title, with_server};
use super::route::Route;
use super::{Connection, Server, keychain, pair};
use crate::appearance::{guarded, ns};
use crate::ui_helpers;

/// The name the server lists the iPhone under.
const DEVICE: &str = "iPhone";

/// The sheet of paired servers and what can be done with them, once the keychain told them.
pub(crate) fn open(from: &UIViewController) {
    in_background(
        from,
        || super::saved().unwrap_or_default(),
        |from, servers| show(from, &servers),
    );
}

fn show(from: &UIViewController, servers: &[Server]) {
    let mtm = from.mtm();
    let sheet = UIAlertController::alertControllerWithTitle_message_preferredStyle(
        Some(&ns(t("Server direkt"))),
        Some(&ns(&explanation())),
        UIAlertControllerStyle::ActionSheet,
        mtm,
    );
    for server in servers {
        let name = title(server, servers);
        if !super::connected(server) {
            let (shown, name) = (server.clone(), name.clone());
            sheet.addAction(&button(
                from,
                &tf("„{}“ verbinden", &[&name]),
                UIAlertActionStyle::Default,
                move |from| check(from, shown.clone(), name.clone()),
            ));
        }
        let fingerprint = server.credentials.fingerprint;
        sheet.addAction(&button(
            from,
            &tf("„{}“ vergessen", &[&name]),
            UIAlertActionStyle::Destructive,
            move |_| forget(fingerprint),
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

/// What the sheet says: what it is for, whether a Mac still has to let this iPhone in, and the code that Mac shows.
fn explanation() -> String {
    let mut text =
        t("Über Tailscale oder einen Tunnel erreicht das iPhone einen Server ohne den Umweg über iCloud.").to_owned();
    if let Some(own) = super::standing() {
        if own.waits {
            text.push_str("\n\n");
            text.push_str(t(
                "Dein Mac muss diesem iPhone den direkten Zugang noch erlauben. Bis dahin läuft alles über iCloud.",
            ));
        }
        text.push_str("\n\n");
        text.push_str(&tf("Code dieses iPhones: {}", &[&own.mark]));
    }
    text
}

pub(crate) fn ask_address(from: &UIViewController) {
    ui_helpers::ask_line(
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
    ui_helpers::ask_line(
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
                move || {
                    let server = pair(&address, &code, DEVICE)?;
                    // Connections take their credentials from the keychain, so the server is kept before it is asked.
                    keychain::change(|servers| Some(with_server(servers, &server)))
                        .map_err(|why| std::io::Error::new(std::io::ErrorKind::InvalidData, why))?;
                    let unfit = super::unfit(&server, ide_product::VERSION);
                    Ok::<_, std::io::Error>((server.name, unfit))
                },
                |from, paired| match paired {
                    Ok((name, unfit)) => {
                        crate::signals::refresh_macs();
                        let told = unfit.unwrap_or_else(|| tf("„{}“ ist jetzt direkt erreichbar.", &[&name]));
                        ui_helpers::alert(from, t("Gekoppelt"), &told);
                    }
                    Err(why) => ui_helpers::alert(from, t("Nicht gekoppelt"), &words(&why)),
                },
            );
        },
    );
}

/// Connects to `server`, shown as `name`, and tells what it holds, or why it does not answer.
fn check(from: &UIViewController, server: Server, name: String) {
    let in_icloud = (server.prefix.as_deref()).is_some_and(|prefix| !Route::of_prefix(prefix).is_direct_only());
    in_background(
        from,
        move || {
            let mut connection = Connection::open(&server, ide_product::VERSION)?;
            let status = connection.status()?;
            let snapshot = match connection.companion_snapshot() {
                Ok(snapshot) => snapshot,
                Err(_) if !connection.can.can(PHONE) => {
                    super::snapshot(&server.name, &status, &connection.terminals()?)
                }
                Err(why) => return Err(why),
            };
            super::answered(&super::saved()?, &server, &connection.address, &snapshot)?;
            Ok::<_, std::io::Error>((connection.address, status, snapshot))
        },
        move |from, found| match found {
            Ok((address, status, snapshot)) => ui_helpers::alert(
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
            Err(why) if !in_icloud => ui_helpers::alert(from, &name, &words(&why)),
            Err(why) => ui_helpers::alert(
                from,
                &name,
                &tf("Nicht direkt erreichbar, es bleibt iCloud: {}", &[&words(&why)]),
            ),
        },
    );
}

fn forget(fingerprint: ide_wire_net::Fingerprint) {
    crate::worker::run("companion-forget", move || {
        let without = |servers: &[Server]| {
            let others = (servers.iter()).filter(|known| known.credentials.fingerprint != fingerprint);
            Some(others.cloned().collect())
        };
        if let Err(why) = keychain::change(without) {
            eprintln!("companion: cannot forget the server: {why}");
        }
    });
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
