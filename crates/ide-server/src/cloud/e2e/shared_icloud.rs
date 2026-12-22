//! iCloud as the bridge and the iPhone share it: one private database of named records that both read and write, which
//! the test takes offline for the iPhone's saves or for both.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use ide_cloud::{Fields, Priority, Value};
use ide_core::LockRepairing;

use crate::cloud::{Error, Found, Save, Store};

#[derive(Default)]
struct Records {
    /// By name: the record's type and its fields.
    kept: BTreeMap<String, (String, Fields)>,
    /// Every request fails while set.
    offline: bool,
    /// Where an asset read is copied, as CloudKit hands each read its own copy, and how many were.
    copies: Option<(std::path::PathBuf, u64)>,
    /// How many saves of receipts fail before they land again, as when the server is cut off right after a command.
    lose_receipts: u32,
}

/// The database; its clones share the records.
#[derive(Clone, Default)]
pub(super) struct Sky(Arc<Mutex<Records>>);

impl Sky {
    fn records(&self) -> MutexGuard<'_, Records> {
        self.0.lock_repairing("the records of the fake iCloud", |_| {})
    }

    pub(super) fn set_offline(&self, offline: bool) {
        self.records().offline = offline;
    }

    /// Hands every read of an asset a copy of its file in `dir`, which the reader may delete.
    pub(super) fn copy_assets_in(&self, dir: std::path::PathBuf) {
        std::fs::create_dir_all(&dir).expect("a folder for the copies");
        self.records().copies = Some((dir, 0));
    }

    /// Fails the next `count` saves that write a receipt.
    pub(super) fn lose_receipts(&self, count: u32) {
        self.records().lose_receipts = count;
    }

    /// Saves record `name` of `kind` with `fields`, as the iPhone does; `false` while offline.
    pub(super) fn put(&self, kind: &str, name: &str, fields: Fields) -> bool {
        let save = (kind.to_owned(), name.to_owned(), fields);
        self.save_all(Priority::Control, &[save]).is_ok()
    }

    /// The text of field `key` of record `name`, as the iPhone reads it; `None` while offline or where there is none.
    pub(super) fn text(&self, name: &str, key: &str) -> Option<String> {
        let records = self.records();
        if records.offline {
            return None;
        }
        let (_, fields) = records.kept.get(name)?;
        (fields.iter())
            .find(|(field, _)| field == key)
            .and_then(|(_, value)| value.text().map(str::to_owned))
    }

    /// Whether record `name` is there.
    pub(super) fn has(&self, name: &str) -> bool {
        self.records().kept.contains_key(name)
    }
}

fn found(name: &str, (kind, fields): &(String, Fields), copies: &mut Option<(std::path::PathBuf, u64)>) -> Found {
    let fields = (fields.iter())
        .map(|(key, value)| match (value, copies.as_mut()) {
            (Value::Asset(path), Some((dir, count))) => {
                *count += 1;
                let copy = dir.join(format!("{count}.asset"));
                std::fs::copy(path, &copy).expect("the asset is copied");
                (key.clone(), Value::Asset(copy))
            }
            _ => (key.clone(), value.clone()),
        })
        .collect();
    Found {
        name: name.to_owned(),
        kind: kind.clone(),
        modified: None,
        fields,
    }
}

fn offline() -> Error {
    Error::Failed("offline".into())
}

impl Store for Sky {
    fn ready(&self) -> bool {
        true
    }

    fn query(&self, _: Priority, kind: &str, _: &[&str]) -> Result<Vec<Found>, Error> {
        let mut records = self.records();
        if records.offline {
            return Err(offline());
        }
        let Records { kept, copies, .. } = &mut *records;
        Ok((kept.iter())
            .filter(|(_, (of, _))| of == kind)
            .map(|(name, record)| found(name, record, copies))
            .collect())
    }

    fn lookup(&self, _: Priority, names: &[String], _: &[&str]) -> Result<Vec<Found>, Error> {
        let mut records = self.records();
        if records.offline {
            return Err(offline());
        }
        let Records { kept, copies, .. } = &mut *records;
        Ok((names.iter())
            .filter_map(|name| kept.get(name).map(|record| found(name, record, copies)))
            .collect())
    }

    fn save_all(&self, _: Priority, saves: &[Save]) -> Result<(), Error> {
        let mut records = self.records();
        if records.offline {
            return Err(offline());
        }
        let receipts = saves.iter().any(|(kind, _, _)| kind == ide_companion::RECEIPT_TYPE);
        if receipts && records.lose_receipts > 0 {
            records.lose_receipts -= 1;
            return Err(offline());
        }
        for (kind, name, fields) in saves {
            let (_, kept) = (records.kept)
                .entry(name.clone())
                .or_insert_with(|| (kind.clone(), Vec::new()));
            for (key, value) in fields {
                kept.retain(|(field, _)| field != key);
                kept.push((key.clone(), value.clone()));
            }
        }
        Ok(())
    }

    fn delete_all(&self, _: Priority, names: &[String]) -> Result<(), Error> {
        let mut records = self.records();
        if records.offline {
            return Err(offline());
        }
        for name in names {
            records.kept.remove(name);
        }
        Ok(())
    }
}

/// The text of `value` as a field the iPhone writes holds it.
pub(super) fn sealed(text: String) -> Value {
    Value::Private { text, sealed: true }
}
