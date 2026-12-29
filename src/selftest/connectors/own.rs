//! The steps of the `connectors` scenario for the connections of the app itself: a mailbox, whose servers follow its
//! address, and a feed, which this Mac serves.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use objc2::sel;
use splat_i18n::t;

use super::super::helpers::wait_until;
use super::super::window_commands::type_into;
use super::super::{check, drawn_snapshot, give_up, snapshot};
use super::{SCENARIO, field_called, find, on_sheet, page, press, sheet, sheet_says, texts_of};

const FEED: &str = "<?xml version=\"1.0\"?><rss version=\"2.0\"><channel><title>Versionen</title>\
    <item><guid>1</guid><title>Version 1.2</title><description>Behebt zwei Fehler.</description></item></channel></rss>";

fn answer(mut stream: TcpStream) -> std::io::Result<()> {
    let mut request = [0u8; 4096];
    let _ = stream.read(&mut request)?;
    let length = FEED.len();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{FEED}"
    )
}

fn serve() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            // A client that hangs up early asks again.
            let _ = answer(stream);
        }
    });
    Ok(port)
}

pub(super) fn picture(name: &str) {
    if let Some(sheet) = sheet() {
        drawn_snapshot(&sheet, name);
    }
}

fn type_address(text: &str) -> bool {
    let field = on_sheet().and_then(|view| field_called(&view, t("Adresse")));
    if let Some(field) = &field {
        type_into(field, text);
    }
    field.is_some()
}

/// Whether the field `name` of the sheet holds `value`.
pub(super) fn holds(name: &str, value: &str) -> bool {
    let field = on_sheet().and_then(|view| field_called(&view, name));
    field.is_some_and(|field| field.stringValue().to_string() == value)
}

/// Looks at the sheet of a mailbox without connecting one, connects a feed and goes on with `then`.
pub(super) fn run(then: impl FnOnce() + 'static) {
    press(page(), sel!(ideConnectorsMail:), "");
    let typed = type_address("anna@icloud.com");
    check(
        "the address of a known provider fills in its servers",
        typed && holds(t("Empfang (IMAP)"), "imap.mail.me.com") && holds(t("Versand (SMTP)"), "smtp.mail.me.com"),
        format!("{:?}", texts_of(on_sheet())),
    );
    picture("connectors-mailbox");
    type_address("anna@outlook.com");
    press(on_sheet(), sel!(ideConnectGo:), "");
    let said = texts_of(on_sheet());
    let go = find(on_sheet(), sel!(ideConnectGo:), "");
    check(
        "a provider without passwords says so once and cannot be connected",
        said.iter().filter(|text| text.contains("Outlook.com")).count() == 1 && go.is_some_and(|go| !go.isEnabled()),
        format!("{said:?}"),
    );
    picture("connectors-mailbox-outlook");
    press(on_sheet(), sel!(ideConnectCancel:), "");
    let Ok(port) = serve() else {
        return give_up(SCENARIO, "this Mac serves a feed");
    };
    press(page(), sel!(ideConnectorsFeed:), "");
    type_address(&format!("http://127.0.0.1:{port}/feed"));
    picture("connectors-feed");
    press(on_sheet(), sel!(ideConnectGo:), "");
    wait_until(
        || sheet_says(t("Verbunden. Agenten können den Dienst ab sofort nutzen.")),
        move |connected| {
            let said = texts_of(on_sheet());
            check("a feed connects by its address alone", connected, format!("{said:?}"));
            press(on_sheet(), sel!(ideConnectGo:), "");
            let host = format!("127.0.0.1:{port}");
            let is_named = move || {
                let texts = texts_of(page());
                texts.contains(&host) && texts.iter().any(|text| text == t("Einträge lesen"))
            };
            wait_until(is_named, move |named| {
                check(
                    "a feed without a name is called by its host, and its action in the user's words",
                    named,
                    format!("{:?}", texts_of(page())),
                );
                if let Some(window) = super::settings_window() {
                    snapshot(&window, "connectors-feed-detail");
                }
                wait_until(|| sheet().is_none(), move |_| then());
            });
        },
    );
}
