//! What the files of the two apps must hold before a message is read from them. Neither app describes its file, and an
//! update may change it; then nothing is read, and the user hears which part is missing.

use rusqlite::Connection;

use crate::wire::{MessageApp, Refused};

type Tables = &'static [(&'static str, &'static [&'static str])];

const IMESSAGE: Tables = &[
    ("chat", &["chat_identifier", "display_name"]),
    (
        "message",
        &["text", "attributedBody", "date", "is_from_me", "handle_id"],
    ),
    ("handle", &["id"]),
    ("chat_message_join", &["chat_id", "message_id"]),
    ("chat_handle_join", &["chat_id", "handle_id"]),
];

const WHATSAPP: Tables = &[
    ("ZWACHATSESSION", &["Z_PK", "ZPARTNERNAME", "ZCONTACTJID"]),
    (
        "ZWAMESSAGE",
        &["Z_PK", "ZTEXT", "ZISFROMME", "ZFROMJID", "ZCHATSESSION", "ZMESSAGEDATE"],
    ),
];

/// Refuses the open file of `app` unless every table and column the queries name is there.
pub(crate) fn check(db: &Connection, app: MessageApp) -> Result<(), Refused> {
    let tables = match app {
        MessageApp::IMessage => IMESSAGE,
        MessageApp::WhatsApp => WHATSAPP,
    };
    for (table, needed) in tables {
        for column in *needed {
            if !has(db, table, column)? {
                return Err(Refused::Layout {
                    app,
                    missing: format!("{table}.{column}"),
                });
            }
        }
    }
    Ok(())
}

pub(crate) fn has(db: &Connection, table: &str, column: &str) -> Result<bool, Refused> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
        [table, column],
        |row| row.get(0),
    )
    .map_err(|error| failed(&error))
}

pub(crate) fn failed(error: &rusqlite::Error) -> Refused {
    Refused::Failed { why: error.to_string() }
}
