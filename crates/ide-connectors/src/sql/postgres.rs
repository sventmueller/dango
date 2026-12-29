//! PostgreSQL over its own protocol. Whoever reads does so in a transaction the server itself keeps from changing
//! anything, and which is never committed.

use std::io;
use std::net::IpAddr;

use bytes::BytesMut;
use fallible_iterator::FallibleIterator;
use postgres_protocol::IsNull;
use postgres_protocol::authentication::md5_hash;
use postgres_protocol::authentication::sasl::{ChannelBinding, SCRAM_SHA_256, ScramSha256};
use postgres_protocol::message::backend::{DataRowBody, ErrorResponseBody, Message};
use postgres_protocol::message::frontend;
use serde_json::Value;

use super::{LOCK, Statement, TIME, Table, refused};
use crate::mail::{Dial, Line, Secured, Timed};
use crate::mcp::{Challenge, Failure};
use crate::wire::Postgres;

pub(super) const TABLES: &str = "SELECT n.nspname AS schema, c.relname AS name, \
    CASE c.relkind WHEN 'v' THEN 'view' WHEN 'm' THEN 'materialized view' WHEN 'f' THEN 'foreign table' \
    ELSE 'table' END AS kind, pg_catalog.obj_description(c.oid, 'pg_class') AS comment \
    FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
    WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f') AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' \
    AND pg_catalog.has_schema_privilege(n.oid, 'USAGE') ORDER BY 1, 2";
pub(super) const COLUMNS: &str = "SELECT a.attname AS name, \
    pg_catalog.format_type(a.atttypid, a.atttypmod) AS type, \
    CASE WHEN a.attnotnull THEN 'no' ELSE 'yes' END AS nullable, \
    pg_catalog.pg_get_expr(d.adbin, d.adrelid) AS \"default\", \
    pg_catalog.col_description(a.attrelid, a.attnum) AS comment \
    FROM pg_catalog.pg_attribute a JOIN pg_catalog.pg_class c ON c.oid = a.attrelid \
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace \
    LEFT JOIN pg_catalog.pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
    WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f') AND c.relname = $1 AND a.attnum > 0 AND NOT a.attisdropped \
    AND CASE WHEN $2::text IS NULL THEN pg_catalog.pg_table_is_visible(c.oid) ELSE n.nspname = $2::text END \
    ORDER BY a.attnum";
pub(super) const TIES: &str = "SELECT k.conname AS name, pg_catalog.pg_get_constraintdef(k.oid) AS definition \
    FROM pg_catalog.pg_constraint k JOIN pg_catalog.pg_class c ON c.oid = k.conrelid \
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace WHERE c.relname = $1 \
    AND CASE WHEN $2::text IS NULL THEN pg_catalog.pg_table_is_visible(c.oid) ELSE n.nspname = $2::text END \
    ORDER BY k.contype DESC, k.conname";

/// The roles of the signed-in user that reach beyond tables, also those they could only switch to.
const MIGHTY: &str = "SELECT r.rolname FROM pg_catalog.pg_roles r \
    WHERE (r.rolsuper OR r.rolname IN \
    ('pg_read_server_files', 'pg_write_server_files', 'pg_execute_server_program')) \
    AND pg_catalog.pg_has_role(session_user, r.oid, 'MEMBER') ORDER BY 1 LIMIT 5";

/// How many bytes one message and one answer may have.
const LARGEST: usize = 8 * 1024 * 1024;
const WHOLE: usize = 32 * 1024 * 1024;

pub(super) enum Wire {
    /// To this machine alone.
    Plain(Line<Timed>),
    Encrypted(Box<Line<Secured>>),
}

impl Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Wire::Plain(line) => line.write(bytes),
            Wire::Encrypted(line) => line.write(bytes),
        }
    }

    fn exactly(&mut self, into: &mut Vec<u8>, count: usize) -> io::Result<()> {
        match self {
            Wire::Plain(line) => line.exactly(into, count),
            Wire::Encrypted(line) => line.exactly(into, count),
        }
    }
}

/// A connection in which the user is signed in.
pub(super) struct Session {
    wire: Wire,
}

/// What the server said to one batch of messages.
#[derive(Default)]
struct Answer {
    columns: Option<Vec<String>>,
    rows: Vec<DataRowBody>,
    /// What the statement did, such as `UPDATE 3`.
    tag: String,
    /// Whether a transaction is open and sound.
    is_open: bool,
}

/// Signs in at `server`, encrypted unless it is this machine.
pub(super) fn open(server: &Postgres, password: Option<&str>, dial: &Dial) -> Result<Session, Failure> {
    let wire = if is_here(&server.host) {
        Wire::Plain(reach_here(server, dial)?)
    } else {
        encrypted(server, dial)?
    };
    signed_in(wire, server, password)
}

fn is_here(host: &str) -> bool {
    host == "localhost" || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// By number, so that no name service sends the password elsewhere.
fn reach_here(server: &Postgres, dial: &Dial) -> Result<Line<Timed>, Failure> {
    let open = |host: &str| dial.open(host, server.port, server.reaches());
    if server.host == "localhost" {
        open("127.0.0.1").or_else(|failure| open("::1").map_err(|_| failure))
    } else {
        open(&server.host)
    }
}

pub(super) fn encrypted(server: &Postgres, dial: &Dial) -> Result<Wire, Failure> {
    let mut line = dial.open(&server.host, server.port, server.reaches())?;
    let mut ask = BytesMut::new();
    frontend::ssl_request(&mut ask);
    line.write(&ask).map_err(|error| unsent(&error))?;
    let mut answer = Vec::new();
    line.exactly(&mut answer, 1).map_err(|error| unsent(&error))?;
    if answer != b"S" {
        let why = format!("{} offers no encrypted connection", server.host);
        return Err(Failure::NotSent(why));
    }
    let line = line.secure(dial, &server.host)?;
    Ok(Wire::Encrypted(Box::new(line)))
}

pub(super) fn signed_in(wire: Wire, server: &Postgres, password: Option<&str>) -> Result<Session, Failure> {
    let mut session = Session { wire };
    let parameters = [
        ("user", server.user.as_str()),
        ("database", server.database.as_str()),
        ("client_encoding", "UTF8"),
    ];
    session.say(|out| frontend::startup_message(parameters, out))?;
    session.prove(server, password)?;
    loop {
        match session.next()? {
            Message::ReadyForQuery(_) => return Ok(session),
            Message::ErrorResponse(said) => return Err(not_let_in(&said, server)),
            _ => {}
        }
    }
}

impl Session {
    fn say(&mut self, write: impl FnOnce(&mut BytesMut) -> io::Result<()>) -> Result<(), Failure> {
        let mut out = BytesMut::new();
        // Only a zero byte or too much in a text makes this fail.
        write(&mut out).map_err(|_| refused("this cannot be sent to a database"))?;
        self.wire
            .write(&out)
            .map_err(|error| Failure::Unclear(error.to_string()))
    }

    /// The next message, but for what a server says beside the matter.
    fn next(&mut self) -> Result<Message, Failure> {
        let lost = |error: io::Error| Failure::Unclear(error.to_string());
        loop {
            let mut message = Vec::new();
            self.wire.exactly(&mut message, 5).map_err(lost)?;
            let length = match message[..] {
                [_, a, b, c, d] => u32::from_be_bytes([a, b, c, d]),
                _ => 0,
            };
            let rest = usize::try_from(length).ok().and_then(|length| length.checked_sub(4));
            let rest = rest.ok_or_else(|| Failure::Malformed("a message without a length".into()))?;
            if rest > LARGEST {
                return Err(refused("a row is larger than 8 MB; ask for fewer or shorter columns"));
            }
            self.wire.exactly(&mut message, rest).map_err(lost)?;
            let read = Message::parse(&mut BytesMut::from(message.as_slice()));
            let read = read.map_err(|_| Failure::Malformed("no message of PostgreSQL".into()))?;
            match read.ok_or_else(|| Failure::Malformed("half a message of PostgreSQL".into()))? {
                Message::NoticeResponse(_) | Message::ParameterStatus(_) | Message::NotificationResponse(_) => {}
                message => return Ok(message),
            }
        }
    }

    /// Shows who the user is in the way the server asks for.
    fn prove(&mut self, server: &Postgres, password: Option<&str>) -> Result<(), Failure> {
        let password = || password.ok_or_else(|| Failure::SignIn(Challenge::default()));
        let mut scram: Option<ScramSha256> = None;
        let mut is_proven = false;
        let doubtful = || refused("the server did not show that it knows the password, so it may be another one");
        loop {
            match self.next()? {
                Message::AuthenticationOk if scram.is_none() || is_proven => return Ok(()),
                Message::AuthenticationOk => return Err(doubtful()),
                Message::AuthenticationCleartextPassword if matches!(self.wire, Wire::Encrypted(_)) => {
                    let password = password()?;
                    self.say(|out| frontend::password_message(password.as_bytes(), out))?;
                }
                Message::AuthenticationCleartextPassword => {
                    return Err(refused("the server wants the password unencrypted"));
                }
                Message::AuthenticationMd5Password(body) => {
                    let hash = md5_hash(server.user.as_bytes(), password()?.as_bytes(), body.salt());
                    self.say(|out| frontend::password_message(hash.as_bytes(), out))?;
                }
                Message::AuthenticationSasl(body) => {
                    let known = body.mechanisms().any(|name| Ok(name == SCRAM_SHA_256));
                    if !known.is_ok_and(|known| known) {
                        return Err(refused("the server wants a sign-in this version does not know"));
                    }
                    let begun = ScramSha256::new(password()?.as_bytes(), ChannelBinding::unsupported());
                    self.say(|out| frontend::sasl_initial_response(SCRAM_SHA_256, begun.message(), out))?;
                    scram = Some(begun);
                }
                Message::AuthenticationSaslContinue(body) => {
                    let scram = scram.as_mut().ok_or_else(doubtful)?;
                    scram.update(body.data()).map_err(|_| doubtful())?;
                    self.say(|out| frontend::sasl_response(scram.message(), out))?;
                }
                Message::AuthenticationSaslFinal(body) => {
                    let scram = scram.as_mut().ok_or_else(doubtful)?;
                    scram.finish(body.data()).map_err(|_| doubtful())?;
                    is_proven = true;
                }
                Message::ErrorResponse(said) => return Err(not_let_in(&said, server)),
                _ => return Err(refused("the server wants a sign-in this version does not know")),
            }
        }
    }

    /// Reads up to where the server waits for more. What it says went wrong comes only then, as it reads on till there.
    fn answer(&mut self) -> Result<Answer, Failure> {
        let mut answer = Answer::default();
        let (mut wrong, mut size) = (None, 0);
        loop {
            match self.next()? {
                Message::ReadyForQuery(body) => {
                    answer.is_open = body.status() == b'T';
                    return wrong.map_or(Ok(answer), Err);
                }
                Message::ErrorResponse(said) => wrong = wrong.or(Some(told(&said))),
                Message::RowDescription(body) => {
                    let names = body.fields().map(|field| Ok(field.name().to_owned())).collect();
                    let names = names.map_err(|_| Failure::Malformed("no columns of PostgreSQL".into()));
                    answer.columns = Some(names?);
                }
                Message::DataRow(row) => {
                    size += row.buffer().len();
                    if size > WHOLE {
                        return Err(refused("the rows are larger than 32 MB; ask for fewer rows or columns"));
                    }
                    answer.rows.push(row);
                }
                Message::CommandComplete(body) => {
                    let tag = body
                        .tag()
                        .map_err(|_| Failure::Malformed("no result of PostgreSQL".into()));
                    tag?.clone_into(&mut answer.tag);
                }
                // The server would wait for data without end.
                Message::CopyInResponse(_) | Message::CopyOutResponse(_) => {
                    return Err(refused("COPY to or from the client is not possible here"));
                }
                _ => {}
            }
        }
    }

    /// Carries out statements of this file.
    fn simple(&mut self, sql: &str) -> Result<Answer, Failure> {
        self.say(|out| frontend::query(sql, out))?;
        self.answer()
    }

    /// Begins the one transaction of this connection, unless the user has roles that reach beyond tables.
    pub(super) fn begin(&mut self, writes: bool) -> Result<(), Failure> {
        // Without a word on it the server's own default holds, which may forbid this user to write.
        let access = if writes { "" } else { " READ ONLY" };
        // Without the narrow path a schema of somebody else's could bring its own meaning of `=`.
        let begin = format!(
            "BEGIN TRANSACTION{access}; SET LOCAL statement_timeout = {}; SET LOCAL lock_timeout = {}; \
             SET LOCAL idle_in_transaction_session_timeout = {}; SET LOCAL search_path = pg_catalog",
            TIME * 1000,
            LOCK * 1000,
            2 * TIME * 1000
        );
        let mut begun = || {
            self.simple(&begin)?;
            let roles = self.simple(MIGHTY)?.rows;
            // In a transaction within the first, which has read already, no statement can lift that it only reads.
            self.simple("SET LOCAL search_path TO DEFAULT; SAVEPOINT before")?;
            let name = |row| match cells(row)?.as_slice() {
                [Value::String(name)] => Ok(name.clone()),
                _ => Err(Failure::Malformed("a role of PostgreSQL is no single name".into())),
            };
            roles.iter().map(name).collect::<Result<Vec<_>, _>>()
        };
        let roles = begun().map_err(nothing_yet)?;
        if roles.is_empty() {
            return Ok(());
        }
        Err(Failure::TooMighty(roles.join(", ")))
    }

    /// The names of the columns `sql` brings, once the server prepared it; none for one that brings no rows.
    fn prepare(&mut self, sql: &str) -> Result<Option<Vec<String>>, Failure> {
        self.say(|out| {
            frontend::parse("", sql, [], out)?;
            frontend::describe(b'S', "", out)?;
            frontend::sync(out);
            Ok(())
        })?;
        Ok(self.answer()?.columns)
    }

    /// Runs what [`Self::prepare`] prepared, for at most `most` rows or, with 0, for all.
    fn run(&mut self, values: &[Value], most: usize) -> Result<Answer, Failure> {
        let most = i32::try_from(most).unwrap_or(i32::MAX);
        self.say(|out| {
            let write = |value: &Value, out: &mut BytesMut| {
                let text = match value {
                    Value::Null => return Ok(IsNull::Yes),
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                out.extend_from_slice(text.as_bytes());
                Ok(IsNull::No)
            };
            let bound = frontend::bind("", "", [], values, write, [], out);
            bound.map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
            frontend::execute("", most, out)?;
            frontend::sync(out);
            Ok(())
        })?;
        self.answer()
    }

    pub(super) fn read(&mut self, statement: Statement<'_>) -> Result<Table, Failure> {
        // Those without columns, such as COMMIT, SET or DO, are never carried out.
        let columns = self.prepare(statement.sql)?;
        let columns =
            columns.ok_or_else(|| refused("this only reads, so the statement has to be one that gives rows"))?;
        let answer = self.run(statement.values, statement.most + 1)?;
        table(columns, &answer.rows, statement.most)
    }

    /// Carries `statement` out for good; what it did and gave. Until it is kept, a failure means that nothing changed.
    pub(super) fn execute(mut self, statement: Statement<'_>) -> Result<(String, Option<Table>), Failure> {
        let mut carried_out = || {
            let columns = self.prepare(statement.sql)?;
            let answer = self.run(statement.values, 0)?;
            let given = columns.map(|columns| table(columns, &answer.rows, statement.most));
            Ok((answer.tag, given.transpose()?, answer.is_open))
        };
        let (done, given, is_open) = carried_out().map_err(nothing_yet)?;
        if !is_open {
            return Err(refused("the statement ended its transaction, so nothing was changed"));
        }
        // The server answers a commit it cannot keep with ROLLBACK rather than an error.
        if self.simple("COMMIT")?.tag != "COMMIT" {
            return Err(refused("the server did not keep the change"));
        }
        self.leave();
        Ok((done, given))
    }

    /// Ends the connection, and with it a transaction that is still open.
    pub(super) fn leave(mut self) {
        let left = self.simple("ROLLBACK").and_then(|_| {
            self.say(|out| {
                frontend::terminate(out);
                Ok(())
            })
        });
        if let Err(failure) = left {
            ide_core::diag::report("taking leave of a database", format!("{failure:?}"));
        }
    }
}

fn unsent(error: &io::Error) -> Failure {
    Failure::NotSent(error.to_string())
}

/// `failure` as it counts before anything could be kept.
fn nothing_yet(failure: Failure) -> Failure {
    match failure {
        Failure::Unclear(why) | Failure::Malformed(why) => {
            Failure::NotSent(format!("the connection broke before anything was kept: {why}"))
        }
        other => other,
    }
}

fn table(columns: Vec<String>, rows: &[DataRowBody], most: usize) -> Result<Table, Failure> {
    let mut table = Table::new(columns, most);
    for row in rows {
        if !table.add(cells(row)?) {
            break;
        }
    }
    Ok(table)
}

fn cells(row: &DataRowBody) -> Result<Vec<Value>, Failure> {
    let text = |range: Option<std::ops::Range<usize>>| {
        let bytes = range.and_then(|range| row.buffer().get(range));
        Ok(bytes.map_or(Value::Null, |bytes| String::from_utf8_lossy(bytes).into()))
    };
    let cells = row.ranges().map(text).collect();
    cells.map_err(|_| Failure::Malformed("no row of PostgreSQL".into()))
}

/// The code of what went wrong and what the server says of it.
fn fields(said: &ErrorResponseBody) -> (String, String) {
    let (mut code, mut text) = (String::new(), String::new());
    let mut fields = said.fields();
    // What cannot be read of an error is left out of it.
    while let Ok(Some(field)) = fields.next() {
        let value = String::from_utf8_lossy(field.value_bytes());
        match field.type_() {
            b'C' if value.len() == 5 && value.bytes().all(|byte| byte.is_ascii_alphanumeric()) => {
                code = value.into_owned();
            }
            b'M' => text = super::table::start(&value),
            b'H' => text = format!("{text} ({})", super::table::start(&value)),
            _ => {}
        }
    }
    (code, text)
}

/// Why the server let nobody in, without its words, which could repeat what was sent.
fn not_let_in(said: &ErrorResponseBody, server: &Postgres) -> Failure {
    let (code, _) = fields(said);
    match code.as_str() {
        "28P01" => Failure::SignIn(Challenge::default()),
        "28000" => refused("the server does not let this user in from here (28000)"),
        "3D000" => Failure::Refused(format!("there is no database `{}`", server.database)),
        "53300" | "57P03" => Failure::Busy(None),
        code => Failure::Refused(format!("the server refused the connection ({code})")),
    }
}

fn told(said: &ErrorResponseBody) -> Failure {
    let (code, text) = fields(said);
    Failure::Refused(match code.as_str() {
        "57014" => format!("the statement took longer than {TIME} seconds"),
        "55P03" => format!("others held what the statement needs for longer than {LOCK} seconds"),
        code => format!("{text} ({code})"),
    })
}
