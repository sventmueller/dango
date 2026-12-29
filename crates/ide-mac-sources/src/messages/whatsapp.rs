//! `ChatStorage.sqlite` of WhatsApp, whose tables Apple's Core Data names.

use std::ops::ControlFlow;

use rusqlite::{Connection, params};

use super::{EPOCH, Kept, Row, SCANNED, Wanted, as_json, filled};
use crate::layout::{failed, has};
use crate::people::Book;
use crate::wire::{Chat, MessageApp, Refused};

pub(super) fn chats(db: &Connection, book: &Book) -> Result<Vec<Kept>, Refused> {
    let sql = "SELECT s.Z_PK, s.ZCONTACTJID, s.ZPARTNERNAME,
                      (SELECT CAST(max(m.ZMESSAGEDATE) AS INTEGER) FROM ZWAMESSAGE m WHERE m.ZCHATSESSION = s.Z_PK)
                 FROM ZWACHATSESSION s WHERE s.ZCONTACTJID <> ''";
    let mut statement = db.prepare(sql).map_err(|error| failed(&error))?;
    let mut rows = statement.query([]).map_err(|error| failed(&error))?;
    let mut kept: Vec<Kept> = Vec::new();
    while let Some(row) = rows.next().map_err(|error| failed(&error))? {
        let read = || -> rusqlite::Result<_> {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<i64>>(3)?,
            ))
        };
        let (number, id, title, last) = read().map_err(|error| failed(&error))?;
        // The status posts of others, which are no chat.
        if id.ends_with("@broadcast") || id.ends_with("@status") {
            continue;
        }
        if let Some(known) = kept.iter_mut().find(|kept| kept.chat.id == id) {
            known.rows.push(number);
            continue;
        }
        let address = number_of(&id);
        let known = address
            .as_deref()
            .and_then(|address| book.name(address))
            .map(str::to_owned);
        let group = id.ends_with("@g.us");
        let title = filled(title);
        let (name, unverified_name) = match (known, group) {
            (Some(known), _) => (known, None),
            (None, true) => (title.unwrap_or_else(|| id.clone()), None),
            (None, false) => {
                let marked = title.as_ref().map(|title| format!("~{title}"));
                let name = address.clone().or(marked).unwrap_or_else(|| id.clone());
                (name, title)
            }
        };
        kept.push(Kept {
            chat: Chat {
                app: MessageApp::WhatsApp,
                group,
                id,
                name,
                unverified_name,
                address,
                last: last.map_or(0, |last| last.saturating_add(EPOCH)),
            },
            rows: vec![number],
        });
    }
    Ok(kept)
}

pub(super) fn visit(
    db: &Connection,
    wanted: &Wanted,
    mut visit: impl FnMut(Row) -> ControlFlow<()>,
) -> Result<(), Refused> {
    let members = has(db, "ZWAMESSAGE", "ZGROUPMEMBER")?
        && has(db, "ZWAGROUPMEMBER", "ZMEMBERJID")?
        && has(db, "ZWAGROUPMEMBER", "ZCONTACTNAME")?;
    let (from, name, join) = if members {
        (
            "coalesce(g.ZMEMBERJID, m.ZFROMJID)",
            "g.ZCONTACTNAME",
            "LEFT JOIN ZWAGROUPMEMBER g ON g.Z_PK = m.ZGROUPMEMBER",
        )
    } else {
        ("m.ZFROMJID", "NULL", "")
    };
    let sql = format!(
        "SELECT m.Z_PK, m.ZCHATSESSION, CAST(m.ZMESSAGEDATE AS INTEGER), m.ZISFROMME, {from},
                CASE WHEN s.ZCONTACTJID LIKE '%@g.us' THEN {name} ELSE s.ZPARTNERNAME END, m.ZTEXT
           FROM ZWAMESSAGE m JOIN ZWACHATSESSION s ON s.Z_PK = m.ZCHATSESSION {join}
          WHERE m.ZCHATSESSION IN (SELECT value FROM json_each(?1))
            AND (?2 IS NULL OR (m.ZMESSAGEDATE, m.Z_PK) <
                               (SELECT b.ZMESSAGEDATE, b.Z_PK FROM ZWAMESSAGE b WHERE b.Z_PK = ?2
                                   AND b.ZCHATSESSION IN (SELECT value FROM json_each(?1))))
            AND (?3 IS NULL OR m.ZMESSAGEDATE >= ?3)
          ORDER BY m.ZMESSAGEDATE DESC, m.Z_PK DESC LIMIT ?4"
    );
    let mut statement = db.prepare(&sql).map_err(|error| failed(&error))?;
    let given = params![
        as_json(wanted.rows),
        wanted.before,
        wanted.since.map(|since| since.saturating_sub(EPOCH)),
        i64::try_from(SCANNED).unwrap_or(i64::MAX),
    ];
    let mut rows = statement.query(given).map_err(|error| failed(&error))?;
    while let Some(row) = rows.next().map_err(|error| failed(&error))? {
        let read = || -> rusqlite::Result<Row> {
            let from: Option<String> = row.get(4)?;
            Ok(Row {
                id: row.get(0)?,
                chat: row.get(1)?,
                at: row.get::<_, Option<i64>>(2)?.unwrap_or_default(),
                mine: row.get::<_, Option<bool>>(3)?.unwrap_or_default(),
                address: from.as_deref().and_then(number_of),
                name: filled(row.get(5)?),
                text: filled(row.get(6)?),
            })
        };
        if visit(read().map_err(|error| failed(&error))?).is_break() {
            break;
        }
    }
    Ok(())
}

/// The number in WhatsApp's address of a person; a group and a person known only by an internal number have none.
fn number_of(address: &str) -> Option<String> {
    let number = address.strip_suffix("@s.whatsapp.net")?;
    let number = number.split_once(':').map_or(number, |(number, _device)| number);
    let is_number = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then(|| format!("+{number}"))
}
