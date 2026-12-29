use std::path::{Path, PathBuf};

use ide_core::testing::scratch;
use serde_json::{Value, json};

use super::stub::{Entry, PASSWORD, Reply, Stub, USER};
use super::*;
use crate::recipe::Class;

mod real;

fn postgres(stub: &Stub, writable: bool) -> Database {
    Database {
        engine: Engine::Postgres(stub.server.clone()),
        writable,
    }
}

/// Has `stub` carry out `action`, whose answer is JSON.
fn ask(stub: &Stub, writable: bool, action: &str, arguments: &Value) -> Result<Value, Failure> {
    let database = postgres(stub, writable);
    let dial = || Ok(stub.dial());
    let sql = Sql {
        database: &database,
        password: Some(PASSWORD),
        dial: &dial,
    };
    answer(&sql, action, arguments)
}

fn answer(sql: &Sql<'_>, action: &str, arguments: &Value) -> Result<Value, Failure> {
    let mut all = listed(&Database {
        writable: true,
        ..sql.database.clone()
    });
    all.retain(|listed| listed.name == action);
    let outcome = sql.call(&all[0], arguments)?;
    let [Part::Text(text)] = &outcome.parts[..] else {
        panic!("one text");
    };
    Ok(serde_json::from_str(text).unwrap())
}

fn refusal<T: std::fmt::Debug>(result: Result<T, Failure>) -> String {
    match result {
        Err(Failure::Refused(why)) => why,
        other => panic!("not refused: {other:?}"),
    }
}

fn sign_in(stub: &Stub, password: Option<&str>) -> Result<(), Failure> {
    postgres::open(&stub.server, password, &stub.dial()).map(postgres::Session::leave)
}

#[test]
fn a_query_runs_in_a_transaction_that_only_reads_and_is_never_kept() {
    let rows = vec![vec![Some("7".into()), None], vec![Some("ä".into()), Some("x".into())]];
    let stub = Stub::new(Entry::Open, &[("SELECT a", Reply::Rows(&["a", "b"], rows))]);
    let asked = json!({"sql": "SELECT a, b FROM t WHERE c = $1", "values": ["it's", 4, true, null]});
    assert_eq!(
        ask(&stub, false, QUERY, &asked).unwrap(),
        json!({"rows": [{"a": "7", "b": null}, {"a": "ä", "b": "x"}]})
    );
    let said = stub.said_to_the_end();
    assert_eq!(said[0], "startup user ann database shop client_encoding UTF8");
    assert!(said[1].starts_with("query BEGIN TRANSACTION READ ONLY; SET LOCAL statement_timeout = 30000;"));
    assert!(said[2].contains("pg_has_role"), "{said:?}");
    assert!(said[3].ends_with("SAVEPOINT before"), "{said:?}");
    assert_eq!(
        said[4..],
        [
            "parse SELECT a, b FROM t WHERE c = $1",
            "bind it's|4|true|NULL",
            "execute 201",
            "query ROLLBACK",
            "terminate"
        ]
    );
}

#[test]
fn what_brings_no_rows_is_not_carried_out_by_a_query() {
    for sql in ["COMMIT", "SET x = 1", "DO 'x'", "COPY t TO PROGRAM 'x'"] {
        let stub = Stub::new(Entry::Open, &[(sql, Reply::Done("DONE"))]);
        let why = refusal(ask(&stub, false, QUERY, &json!({"sql": sql})));
        assert!(why.contains("gives rows"), "{why}");
        assert!(!stub.said().iter().any(|said| said.starts_with("execute")), "{sql}");
    }
}

#[test]
fn a_user_with_rights_on_the_server_itself_is_turned_away_before_anything_is_asked() {
    let roles = vec![vec![Some("postgres".into())], vec![Some("pg_read_server_files".into())]];
    let stub = Stub::new(Entry::Open, &[("SELECT r.rolname", Reply::Rows(&["rolname"], roles))]);
    let mighty = Err(Failure::TooMighty("postgres, pg_read_server_files".into()));
    for (writable, action) in [(false, QUERY), (true, EXECUTE), (false, TABLES)] {
        assert_eq!(ask(&stub, writable, action, &json!({"sql": "SELECT 1"})), mighty);
    }
    assert!(!stub.said().iter().any(|said| said.starts_with("parse")));
}

#[test]
fn a_role_that_is_no_single_name_lets_nobody_in() {
    let two = vec![Some("postgres".into()), Some("more".into())];
    for (columns, row) in [
        (&[][..], Vec::new()),
        (&["rolname", "more"][..], two),
        (&["rolname"][..], vec![None]),
    ] {
        let stub = Stub::new(
            Entry::Open,
            &[("SELECT r.rolname", Reply::Rows(columns, vec![row.clone()]))],
        );
        let failed = ask(&stub, false, QUERY, &json!({"sql": "SELECT 1"}));
        assert!(matches!(failed, Err(Failure::NotSent(_))), "{row:?}: {failed:?}");
        assert!(!stub.said().iter().any(|line| line.contains("SELECT 1")));
    }
}

#[test]
fn a_change_is_kept_only_where_the_user_connected_the_database_for_it() {
    let stub = Stub::new(Entry::Open, &[("UPDATE", Reply::Done("UPDATE 3"))]);
    let asked = json!({"sql": "UPDATE t SET a = $1", "values": "text of a step"});
    let why = refusal(ask(&stub, false, EXECUTE, &asked));
    assert!(why.contains("reading alone") && stub.said().is_empty(), "{why}");
    assert_eq!(ask(&stub, true, EXECUTE, &asked).unwrap(), json!({"done": "UPDATE 3"}));
    let said = stub.said();
    assert!(said[1].starts_with("query BEGIN TRANSACTION; "), "{said:?}");
    assert_eq!(said[5..8], ["bind text of a step", "execute 0", "query COMMIT"]);
}

#[test]
fn it_is_known_whether_a_broken_change_was_kept() {
    let of = |script: &[(&'static str, Reply)]| {
        let stub = Stub::new(Entry::Open, script);
        ask(&stub, true, EXECUTE, &json!({"sql": "UPDATE t SET a = 1"}))
    };
    let update = ("UPDATE", Reply::Done("UPDATE 3"));
    assert!(matches!(of(&[("UPDATE", Reply::Gone)]), Err(Failure::NotSent(_))));
    assert!(matches!(
        of(&[update.clone(), ("COMMIT", Reply::Gone)]),
        Err(Failure::Unclear(_))
    ));
    let why = refusal(of(&[update.clone(), ("COMMIT", Reply::Ends("ROLLBACK"))]));
    assert!(why.contains("did not keep"), "{why}");
    let why = refusal(of(&[update, ("COMMIT", Reply::Wrong("23503", "no such key"))]));
    assert_eq!(why, "no such key (23503)");
    let why = refusal(of(&[("UPDATE", Reply::Ends("COMMIT"))]));
    assert!(why.contains("ended its transaction"), "{why}");
}

#[test]
fn a_server_brings_no_more_than_is_read() {
    let many = (0..201).map(|row| vec![Some(row.to_string())]).collect();
    let stub = Stub::new(
        Entry::Open,
        &[
            ("SELECT r.rolname", Reply::Rows(&["rolname"], Vec::new())),
            ("SELECT huge", Reply::Huge(1 << 30)),
            ("SELECT slow", Reply::Wrong("57014", "canceled")),
            ("SELECT copies", Reply::Copies),
            ("SELECT", Reply::Rows(&["n"], many)),
        ],
    );
    let query = |sql: &str| ask(&stub, false, QUERY, &json!({ "sql": sql }));
    let all = query("SELECT many").unwrap();
    assert_eq!(
        (all["rows"].as_array().unwrap().len(), all["more"].is_string()),
        (ROWS, true)
    );
    assert!(refusal(query("SELECT huge")).contains("8 MB"));
    assert!(refusal(query("SELECT slow")).contains("longer than 30 seconds"));
    assert!(refusal(query("SELECT copies")).contains("gives rows"));
    let copied = ask(&stub, true, EXECUTE, &json!({"sql": "SELECT copies"}));
    assert!(refusal(copied).contains("COPY"));
}

#[test]
fn every_usual_sign_in_works_and_none_tells_the_password() {
    for entry in [Entry::Open, Entry::Md5, Entry::Scram] {
        let stub = Stub::new(entry, &[]);
        assert_eq!(sign_in(&stub, Some(PASSWORD)), Ok(()), "{entry:?}");
        if entry != Entry::Open {
            for wrong in [Some("wrong"), None] {
                assert!(matches!(sign_in(&stub, wrong), Err(Failure::SignIn(_))), "{entry:?}");
            }
        }
    }
    let stub = Stub::new(Entry::Cleartext, &[]);
    assert!(refusal(sign_in(&stub, Some(PASSWORD))).contains("unencrypted"));
    let stub = Stub::new(Entry::Impostor, &[]);
    assert!(refusal(sign_in(&stub, Some(PASSWORD))).contains("did not show"));
    for code in ["28000", "3D000", "08P01"] {
        let why = refusal(sign_in(&Stub::new(Entry::Shut(code), &[]), Some(PASSWORD)));
        assert!(!why.contains("startup") && !why.contains(PASSWORD), "{why}");
    }
    let busy = sign_in(&Stub::new(Entry::Shut("53300"), &[]), Some(PASSWORD));
    assert_eq!(busy, Err(Failure::Busy(None)));
}

#[test]
fn beyond_this_machine_nothing_is_said_before_the_connection_is_encrypted() {
    let encrypted = |stub: &Stub| {
        let wire = postgres::encrypted(&stub.server, &stub.dial())?;
        postgres::signed_in(wire, &stub.server, Some(PASSWORD)).map(postgres::Session::leave)
    };
    for entry in [Entry::Cleartext, Entry::Scram] {
        assert_eq!(encrypted(&Stub::new(entry, &[])), Ok(()), "{entry:?}");
    }
    let plain = Stub::with(Entry::Open, &[], false);
    assert!(matches!(encrypted(&plain), Err(Failure::NotSent(_))));
    assert!(plain.said().is_empty());

    let (stub, other) = (Stub::new(Entry::Open, &[]), Stub::new(Entry::Open, &[]));
    let unknown = postgres::encrypted(&stub.server, &other.dial()).map(drop);
    assert!(
        matches!(unknown, Err(Failure::NotSent(_))),
        "its certificate is another"
    );
    assert!(stub.said().is_empty());
}

/// A database with a table of three rows and a view, and the folder it is in.
fn file(name: &str) -> (ide_core::testing::Scratch, PathBuf) {
    let folder = scratch(name);
    let path = folder.path().canonicalize().unwrap().join("shop.db");
    let made = rusqlite::Connection::open(&path).unwrap();
    let begin = "CREATE TABLE goods (id INTEGER PRIMARY KEY, name TEXT NOT NULL, price REAL, picture BLOB);
        INSERT INTO goods VALUES (1, 'Pen', 1.5, x'00ff'), (2, 'Ink', NULL, NULL), (3, 'Pad', 2, NULL);
        CREATE VIEW cheap AS SELECT * FROM goods WHERE price < 2;";
    made.execute_batch(begin).unwrap();
    (folder, path)
}

fn in_file(path: &Path, writable: bool, action: &str, arguments: &Value) -> Result<Value, Failure> {
    let database = Database {
        engine: Engine::Sqlite(path.to_owned()),
        writable,
    };
    let dial = || Err(refused("a file is not dialled"));
    let sql = Sql {
        database: &database,
        password: None,
        dial: &dial,
    };
    answer(&sql, action, arguments)
}

#[test]
fn a_file_is_listed_described_and_read() {
    let (_folder, path) = file("sql-read");
    let ask = |action: &str, arguments: Value| in_file(&path, false, action, &arguments);
    assert_eq!(
        ask(TABLES, json!({})).unwrap(),
        json!({"rows": [{"name": "cheap", "kind": "view"}, {"name": "goods", "kind": "table"}]})
    );
    let table = ask(TABLE, json!({"table": "goods"})).unwrap();
    assert_eq!(
        table["columns"][1],
        json!({"name": "name", "type": "TEXT", "nullable": "no", "default": null, "primary_key": 0})
    );
    let made = table["definition"][0]["sql"].as_str().unwrap();
    assert!(made.starts_with("CREATE TABLE goods"), "{made}");
    assert!(refusal(ask(TABLE, json!({"table": "none"}))).contains("no such table"));

    let read = json!({"sql": "SELECT name, price, picture FROM goods WHERE id < ?1 ORDER BY id;", "values": [3]});
    assert_eq!(
        ask(QUERY, read).unwrap(),
        json!({"rows": [{"name": "Pen", "price": 1.5, "picture": "(2 bytes)"}, {"name": "Ink", "price": null, "picture": null}]})
    );
    let text = json!({"sql": "SELECT count(*) AS n FROM goods WHERE id = ?", "values": "2"});
    assert_eq!(ask(QUERY, text).unwrap()["rows"][0]["n"], 1);
    assert!(refusal(ask(QUERY, json!({"sql": "SELECT ?1"}))).contains("1 places"));
}

#[test]
fn a_query_changes_no_file_and_reaches_no_other() {
    let (folder, path) = file("sql-confined");
    let other = folder.path().join("other.db");
    let attach = format!("ATTACH '{}' AS o", other.display());
    let before = std::fs::read(&path).unwrap();
    for sql in [
        "DELETE FROM goods",
        "INSERT INTO goods (name) VALUES ('x') RETURNING id",
        "CREATE TEMP TABLE t (a)",
        "SELECT 1; DELETE FROM goods",
        "SELECT 1; SELECT 2",
        "SELECT load_extension('x')",
        "PRAGMA query_only = 0",
        "PRAGMA journal_mode = DELETE",
        "PRAGMA user_version = 4",
        "PRAGMA database_list",
        "BEGIN IMMEDIATE",
        "-- nothing",
        &attach,
    ] {
        let why = refusal(in_file(&path, true, QUERY, &json!({ "sql": sql })));
        assert!(!why.is_empty(), "{sql}");
    }
    assert!(!other.exists());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let version = in_file(&path, false, QUERY, &json!({"sql": "PRAGMA user_version"}));
    assert_eq!(version.unwrap()["rows"][0]["user_version"], 0);
}

#[test]
fn a_change_stays_within_the_one_file() {
    let (folder, path) = file("sql-change");
    let other = folder.path().join("other.db");
    let execute =
        |writable, sql: &str, values: Value| in_file(&path, writable, EXECUTE, &json!({"sql": sql, "values": values}));
    let update = "UPDATE goods SET name = ?1 WHERE id > 1";
    assert!(refusal(execute(false, update, json!("Nib"))).contains("reading alone"));
    assert_eq!(
        execute(true, update, json!("Nib")).unwrap(),
        json!({"done": "2 rows changed"})
    );
    let given = execute(true, "DELETE FROM goods WHERE id = 3 RETURNING name", json!([]));
    assert_eq!(
        given.unwrap(),
        json!({"rows": [{"name": "Nib"}], "done": "1 rows changed"})
    );
    for sql in [
        format!("VACUUM INTO '{}'", other.display()),
        format!("ATTACH '{}' AS o", other.display()),
        "PRAGMA journal_mode = WAL".to_owned(),
        "BEGIN".to_owned(),
        "DELETE FROM goods; DROP TABLE goods".to_owned(),
    ] {
        let why = refusal(execute(true, &sql, json!([])));
        assert!(!why.is_empty(), "{sql}");
    }
    assert!(!other.exists());
    let left = in_file(&path, false, QUERY, &json!({"sql": "SELECT count(*) AS n FROM goods"}));
    assert_eq!(left.unwrap()["rows"][0]["n"], 2);
}

#[test]
fn a_path_leads_to_the_file_the_user_connected_and_never_to_the_apps_own() {
    let (folder, path) = file("sql-path");
    let own = folder.path().join("own");
    std::fs::create_dir(&own).unwrap();
    let secrets = own.join("secrets.db");
    std::fs::copy(&path, &secrets).unwrap();
    let link = folder.path().join("link.db");
    std::os::unix::fs::symlink(&secrets, &link).unwrap();
    for inside in [&secrets, &link] {
        assert_eq!(sqlite::place(inside, &own), Err(Unfit::OwnData));
    }
    assert_eq!(sqlite::place(Path::new("shop.db"), &own), Err(Unfit::NotWhole));
    assert_eq!(sqlite::place(&own, &own), Err(Unfit::NoFile));
    assert!(matches!(
        sqlite::place(&folder.path().join("none"), &own),
        Err(Unfit::Unreadable(_))
    ));

    let nowhere = folder.path().join("nowhere");
    let kept = sqlite::place(&link, &nowhere).unwrap();
    assert_eq!(
        kept,
        secrets.canonicalize().unwrap(),
        "a link is followed once, as it is connected"
    );
    assert!(sqlite::File::open(&path, &nowhere, false).is_ok());
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&secrets, &path).unwrap();
    let why = refusal(sqlite::File::open(&path, &nowhere, false).map(drop));
    assert!(why.contains("another file"), "{why}");
}

#[test]
fn a_database_is_checked_as_the_user_typed_it() {
    let good = || Postgres {
        host: " DB.Example.com. ".into(),
        port: 5432,
        user: USER.into(),
        database: "shop".into(),
    };
    let of = |server: Postgres| Database {
        engine: Engine::Postgres(server),
        writable: false,
    };
    let kept = of(good()).checked().unwrap();
    assert_eq!(kept.address(), "postgres://ann@db.example.com:5432/shop");
    for spoil in [
        |server: &mut Postgres| server.host = "postgres://db.example.com".into(),
        |server: &mut Postgres| server.host = "/tmp".into(),
        |server: &mut Postgres| server.port = 0,
        |server: &mut Postgres| server.user = String::new(),
        |server: &mut Postgres| server.database = "a\0b".into(),
    ] {
        let mut server = good();
        spoil(&mut server);
        assert!(of(server.clone()).checked().is_err(), "{server:?}");
    }
    let sent = json!({"database": {"engine": {"sqlite": "/data/shop.db"}, "later": 1}});
    let crate::wire::Service::Database(database) = serde_json::from_value(sent).unwrap() else {
        panic!("it is a database");
    };
    assert!(!database.writable && database.address() == "/data/shop.db");
}

#[test]
fn a_statement_is_told_apart_from_what_fills_it_and_changing_is_offered_only_where_wanted() {
    let of = |writable| {
        actions(&Database {
            engine: Engine::Sqlite("/data/shop.db".into()),
            writable,
        })
    };
    let names = |actions: &[Action]| actions.iter().map(|action| action.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&of(false)), [TABLES, TABLE, QUERY]);
    assert_eq!(names(&of(true)), [TABLES, TABLE, QUERY, EXECUTE]);
    for action in of(true) {
        assert_eq!(action.class == Class::Write, action.name == EXECUTE);
        assert!(action.private && action.foreign && action.judged);
    }
    let query = &of(false)[2];
    assert_eq!(
        query.reach(&json!({"sql": "SELECT 1", "values": ["x"]})),
        Field::Statement
    );
    assert!(query.leaves_statement_open(json!({"values": []}).as_object().unwrap()));
    assert!(!query.leaves_statement_open(json!({"sql": "SELECT 1"}).as_object().unwrap()));
    for values in [json!("x"), json!(["x", 1, 1.5, true, null])] {
        let arguments = json!({"sql": "SELECT 1", "values": values});
        assert_eq!(crate::schema::check(&query.schema, &arguments), Ok(()));
    }
}
