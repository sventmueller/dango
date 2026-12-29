//! `chat.db` of Messages.

use std::collections::HashMap;
use std::ops::ControlFlow;

use rusqlite::{Connection, params};

use super::{EPOCH, Kept, Row, SCANNED, Wanted, as_json, filled};
use crate::body;
use crate::layout::{failed, has};
use crate::people::Book;
use crate::wire::{Chat, MessageApp, Refused};

/// Times are nanoseconds since macOS 10.13 and were seconds before; a file that came along has both.
const SECONDS: &str = "CASE WHEN m.date > 100000000000 THEN m.date / 1000000000 ELSE m.date END";

pub(super) fn chats(db: &Connection, book: &Book) -> Result<Vec<Kept>, Refused> {
    let sql = format!(
        "SELECT c.ROWID, c.chat_identifier, c.display_name,
                (SELECT json_group_array(h.id) FROM chat_handle_join x JOIN handle h ON h.ROWID = x.handle_id
                  WHERE x.chat_id = c.ROWID),
                (SELECT max({SECONDS}) FROM chat_message_join j JOIN message m ON m.ROWID = j.message_id
                  WHERE j.chat_id = c.ROWID)
           FROM chat c WHERE c.chat_identifier <> '' ORDER BY c.ROWID"
    );
    let mut kept: HashMap<String, Kept> = HashMap::new();
    let mut statement = db.prepare(&sql).map_err(|error| failed(&error))?;
    let mut rows = statement.query([]).map_err(|error| failed(&error))?;
    while let Some(row) = rows.next().map_err(|error| failed(&error))? {
        let read = || -> rusqlite::Result<_> {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<i64>>(4)?,
            ))
        };
        let (number, id, title, members, last) = read().map_err(|error| failed(&error))?;
        let members: Vec<String> =
            serde_json::from_str(&members).map_err(|error| Refused::Failed { why: error.to_string() })?;
        let last = last.map_or(0, |last| last.saturating_add(EPOCH));
        if let Some(known) = kept.get_mut(&id) {
            known.rows.push(number);
            known.chat.last = known.chat.last.max(last);
            continue;
        }
        let group = members.len() > 1 || id.starts_with("chat");
        let called = |address: &String| book.name(address).map_or_else(|| address.clone(), str::to_owned);
        let title = filled(title);
        let (name, unverified_name) = if group {
            let of_members = || members.iter().map(called).collect::<Vec<_>>().join(", ");
            let name = title.or_else(|| filled(Some(of_members())));
            (name.unwrap_or_else(|| id.clone()), None)
        } else {
            (called(&id), title.filter(|_| book.name(&id).is_none()))
        };
        let chat = Chat {
            app: MessageApp::IMessage,
            address: (!group).then(|| id.clone()),
            id: id.clone(),
            name,
            unverified_name,
            group,
            last,
        };
        let rows = vec![number];
        kept.insert(id, Kept { chat, rows });
    }
    Ok(kept.into_values().collect())
}

pub(super) fn visit(
    db: &Connection,
    wanted: &Wanted,
    mut visit: impl FnMut(Row) -> ControlFlow<()>,
) -> Result<(), Refused> {
    let mut written = String::new();
    // A reaction and a change of the group's name are messages of their own there, with a text nobody wrote.
    if has(db, "message", "associated_message_type")? {
        written.push_str(" AND coalesce(m.associated_message_type, 0) NOT BETWEEN 2000 AND 3999");
    }
    if has(db, "message", "item_type")? {
        written.push_str(" AND coalesce(m.item_type, 0) = 0");
    }
    let sql = format!(
        "SELECT m.ROWID, p.chat, {SECONDS}, m.is_from_me, h.id, m.text, m.attributedBody
           FROM (SELECT m.ROWID AS id, min(j.chat_id) AS chat, m.date AS date
                   FROM chat_message_join j JOIN message m ON m.ROWID = j.message_id
                  WHERE j.chat_id IN (SELECT value FROM json_each(?1))
                    AND NOT EXISTS (SELECT 1 FROM chat_message_join o WHERE o.message_id = m.ROWID
                                       AND o.chat_id NOT IN (SELECT value FROM json_each(?2)))
                    AND (?3 IS NULL OR (m.date, m.ROWID) <
                        (SELECT b.date, b.ROWID FROM message b WHERE b.ROWID = ?3
                            AND EXISTS (SELECT 1 FROM chat_message_join i WHERE i.message_id = b.ROWID
                                           AND i.chat_id IN (SELECT value FROM json_each(?1)))
                            AND NOT EXISTS (SELECT 1 FROM chat_message_join o WHERE o.message_id = b.ROWID
                                               AND o.chat_id NOT IN (SELECT value FROM json_each(?2)))))
                    AND (?4 IS NULL OR {SECONDS} >= ?4){written}
                  GROUP BY m.ROWID ORDER BY m.date DESC, m.ROWID DESC LIMIT ?5) p
           JOIN message m ON m.ROWID = p.id LEFT JOIN handle h ON h.ROWID = m.handle_id
          ORDER BY p.date DESC, p.id DESC"
    );
    let mut statement = db.prepare(&sql).map_err(|error| failed(&error))?;
    let given = params![
        as_json(wanted.rows),
        as_json(wanted.released),
        wanted.before,
        wanted.since.map(|since| since.saturating_sub(EPOCH)),
        i64::try_from(SCANNED).unwrap_or(i64::MAX),
    ];
    let mut rows = statement.query(given).map_err(|error| failed(&error))?;
    while let Some(row) = rows.next().map_err(|error| failed(&error))? {
        let read = || -> rusqlite::Result<Row> {
            let archive: Option<Vec<u8>> = row.get(6)?;
            Ok(Row {
                id: row.get(0)?,
                chat: row.get(1)?,
                at: row.get::<_, Option<i64>>(2)?.unwrap_or_default(),
                mine: row.get::<_, Option<bool>>(3)?.unwrap_or_default(),
                address: filled(row.get(4)?),
                name: None,
                text: filled(row.get(5)?).or_else(|| body::text(&archive?)),
            })
        };
        if visit(read().map_err(|error| failed(&error))?).is_break() {
            break;
        }
    }
    Ok(())
}
