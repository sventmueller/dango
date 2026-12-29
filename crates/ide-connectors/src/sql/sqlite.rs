//! SQLite files on the server's machine. SQLite itself refuses what a statement may not do as it prepares it.

use std::fs::Metadata;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::config::DbConfig;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::{Value as Kept, ValueRef};
use rusqlite::{Connection, ErrorCode, OpenFlags};
use serde_json::Value;

use super::{LOCK, Statement, TIME, Table, refused};
use crate::mcp::Failure;

pub(super) const TABLES: &str = "SELECT name, type AS kind FROM pragma_table_list \
    WHERE schema = 'main' AND name NOT LIKE 'sqlite~_%' ESCAPE '~' ORDER BY name";
pub(super) const COLUMNS: &str = "SELECT name, type, CASE \"notnull\" WHEN 0 THEN 'yes' ELSE 'no' END AS nullable, \
    dflt_value AS \"default\", pk AS primary_key FROM pragma_table_xinfo(?1)";
pub(super) const TIES: &str = "SELECT type AS kind, name, sql FROM sqlite_schema \
    WHERE tbl_name = ?1 COLLATE NOCASE AND sql IS NOT NULL ORDER BY rowid";

/// How many bytes a value, a row or a statement may have.
const LARGEST: i32 = 8 * 1024 * 1024;
/// How many steps SQLite takes between two looks at the clock.
const STEPS: i32 = 10_000;

/// Why a path is no database to connect.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unfit {
    /// It does not begin at the root.
    NotWhole,
    Unreadable(String),
    NoFile,
    /// It lies in the app's own data folder, where the sign-ins may be.
    OwnData,
}

/// The file `path` leads to, without links, unless it lies in `own`.
pub(super) fn place(path: &Path, own: &Path) -> Result<PathBuf, Unfit> {
    if !path.is_absolute() {
        return Err(Unfit::NotWhole);
    }
    let unreadable = |error: std::io::Error| Unfit::Unreadable(error.to_string());
    let place = path.canonicalize().map_err(unreadable)?;
    if place.to_str().is_none() {
        return Err(Unfit::Unreadable("its path is not UTF-8".into()));
    }
    if !place.metadata().map_err(unreadable)?.is_file() {
        return Err(Unfit::NoFile);
    }
    // By their marks rather than their names, as a disk may take several spellings for one folder.
    let own = match own.metadata() {
        Ok(own) => Some(mark(&own)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(unreadable(error)),
    };
    for folder in place.ancestors().skip(1) {
        if Some(mark(&folder.metadata().map_err(unreadable)?)) == own {
            return Err(Unfit::OwnData);
        }
    }
    Ok(place)
}

fn mark(file: &Metadata) -> (u64, u64) {
    (file.dev(), file.ino())
}

/// An open database, for one action.
pub(super) struct File {
    connection: Connection,
}

impl File {
    /// The database at `path`, which was free of links when the user connected it and has to be still.
    pub(super) fn open(path: &Path, own: &Path, writes: bool) -> Result<File, Failure> {
        let unreached = |why: String| Failure::NotSent(format!("the database file cannot be opened: {why}"));
        let moved = || refused("the path of the database now leads to another file, so it has to be connected anew");
        let now = place(path, own).map_err(|unfit| match unfit {
            Unfit::Unreadable(why) => unreached(why),
            Unfit::NotWhole | Unfit::NoFile | Unfit::OwnData => moved(),
        })?;
        if now != path {
            return Err(moved());
        }
        let mark_now = || path.symlink_metadata().map(|file| mark(&file));
        let before = mark_now().map_err(|error| unreached(error.to_string()))?;
        let access = if writes {
            OpenFlags::SQLITE_OPEN_READ_WRITE
        } else {
            OpenFlags::SQLITE_OPEN_READ_ONLY
        };
        let flags = access | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let connection = Connection::open_with_flags(path, flags).map_err(|error| unreached(error.to_string()))?;
        if mark_now().map_err(|error| unreached(error.to_string()))? != before {
            return Err(moved());
        }
        let mut file = File { connection };
        file.confine(writes).map_err(|error| unreached(error.to_string()))?;
        Ok(file)
    }

    fn confine(&mut self, writes: bool) -> rusqlite::Result<()> {
        let connection = &mut self.connection;
        connection.busy_timeout(Duration::from_secs(LOCK))?;
        connection.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
        // Functions in the file's own views and triggers are strangers' as much as its rows.
        connection.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
        connection.set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)?;
        connection.set_limit(Limit::SQLITE_LIMIT_LENGTH, LARGEST)?;
        if !writes {
            connection.pragma_update(None, "query_only", true)?;
        }
        let may = if writes { may_change } else { may_read };
        connection.authorizer(Some(move |asked: AuthContext<'_>| {
            if may(&asked.action) {
                Authorization::Allow
            } else {
                Authorization::Deny
            }
        }))?;
        let until = Instant::now() + Duration::from_secs(TIME);
        connection.progress_handler(STEPS, Some(move || Instant::now() >= until))
    }

    pub(super) fn read(&self, statement: Statement<'_>) -> Result<Table, Failure> {
        self.run(statement, false)
    }

    /// Carries `statement` out; how many rows it changed and what it gave.
    pub(super) fn execute(&self, statement: Statement<'_>) -> Result<(u64, Table), Failure> {
        let before = self.connection.total_changes();
        let table = self.run(statement, true)?;
        Ok((self.connection.total_changes().saturating_sub(before), table))
    }

    fn run(&self, asked: Statement<'_>, writes: bool) -> Result<Table, Failure> {
        let mut statement = self.connection.prepare(asked.sql).map_err(|error| told(&error))?;
        if !writes && !(statement.readonly() && statement.column_count() > 0) {
            return Err(refused(
                "this only reads, so the statement has to be one that gives rows",
            ));
        }
        let places = statement.parameter_count();
        if places != asked.values.len() {
            let given = asked.values.len();
            return Err(Failure::Refused(format!(
                "the statement has {places} places for values and got {given}"
            )));
        }
        for (at, value) in asked.values.iter().enumerate() {
            let bound = statement.raw_bind_parameter(at + 1, kept(value));
            bound.map_err(|error| told(&error))?;
        }
        let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
        let columns = names.len();
        let mut table = Table::new(names, asked.most);
        let mut rows = statement.raw_query();
        while let Some(row) = rows.next().map_err(|error| told(&error))? {
            let cells = (0..columns).map(|at| row.get_ref(at).map(shown));
            let cells = cells
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|error| told(&error))?;
            // A statement that changes something is only done once all its rows were taken.
            if !table.add(cells) && !writes {
                break;
            }
        }
        Ok(table)
    }
}

/// Whether a statement that only reads may do `action`.
fn may_read(action: &AuthAction<'_>) -> bool {
    match action {
        AuthAction::Select | AuthAction::Recursive | AuthAction::Read { .. } => true,
        AuthAction::Function { function_name } => stays_inside(function_name),
        AuthAction::Pragma {
            pragma_name,
            pragma_value,
        } => tells(pragma_name, pragma_value.is_some()),
        _ => false,
    }
}

/// Whether one that changes the database may do `action`, which stays within this one file and one transaction.
fn may_change(action: &AuthAction<'_>) -> bool {
    match action {
        AuthAction::Function { .. } | AuthAction::Pragma { .. } => may_read(action),
        AuthAction::Attach { .. }
        | AuthAction::Detach { .. }
        | AuthAction::Transaction { .. }
        | AuthAction::Savepoint { .. }
        | AuthAction::Unknown { .. } => false,
        _ => true,
    }
}

fn stays_inside(function: &str) -> bool {
    let reaches_out = ["load_extension", "fts3_tokenizer"];
    !reaches_out.iter().any(|name| name.eq_ignore_ascii_case(function))
}

/// Whether the pragma `name` only tells something, `is_given` a value.
fn tells(name: &str, is_given: bool) -> bool {
    match name.to_ascii_lowercase().as_str() {
        "table_list" | "table_info" | "table_xinfo" | "index_list" | "index_info" | "index_xinfo"
        | "foreign_key_list" => true,
        // Full-text tables ask for the last two themselves.
        "user_version" | "schema_version" | "encoding" | "data_version" | "page_size" => !is_given,
        _ => false,
    }
}

/// `value` as SQLite keeps it.
fn kept(value: &Value) -> Kept {
    match value {
        Value::Null => Kept::Null,
        Value::Bool(is) => Kept::Integer(i64::from(*is)),
        Value::Number(number) => match (number.as_i64(), number.as_f64()) {
            (Some(whole), _) => Kept::Integer(whole),
            (None, Some(real)) => Kept::Real(real),
            (None, None) => Kept::Text(number.to_string()),
        },
        Value::String(text) => Kept::Text(text.clone()),
        other => Kept::Text(other.to_string()),
    }
}

fn shown(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(number) => number.into(),
        ValueRef::Real(number) => number.into(),
        ValueRef::Text(text) => String::from_utf8_lossy(text).into(),
        ValueRef::Blob(bytes) => format!("({} bytes)", bytes.len()).into(),
    }
}

fn told(error: &rusqlite::Error) -> Failure {
    Failure::Refused(match error.sqlite_error_code() {
        Some(ErrorCode::OperationInterrupted) => format!("the statement took longer than {TIME} seconds"),
        Some(ErrorCode::AuthorizationForStatementDenied) => format!("this is not allowed here: {error}"),
        _ if matches!(error, rusqlite::Error::MultipleStatement) => "send one statement at a time".to_owned(),
        _ => super::table::start(&error.to_string()),
    })
}
