//! The connector with a real server, which `REAL_POSTGRES='<port>|<certificate>'` names on this machine. It has the
//! user `ann` with the password of the stand-in, a database `shop` and the superuser `root` with the same password.

use std::sync::Arc;
use std::time::Duration;

use rustls::ClientConfig;

use super::*;
use crate::mail::Dial;
use crate::mail::stub::trusting;
use crate::wire::Postgres;

fn real(user: &str) -> (Postgres, Arc<ClientConfig>) {
    let named = std::env::var("REAL_POSTGRES").expect("REAL_POSTGRES names the server");
    let (port, certificate) = named.split_once('|').expect("a port and a certificate");
    let server = Postgres {
        host: "localhost".into(),
        port: port.parse().unwrap(),
        user: user.into(),
        database: "shop".into(),
    };
    (server, trusting(certificate))
}

fn asked(user: &str, writable: bool, action: &str, arguments: &Value) -> Result<Value, Failure> {
    let (server, trusted) = real(user);
    let database = Database {
        engine: Engine::Postgres(server),
        writable,
    };
    let dial = || Ok(Dial::with(trusted.clone(), Duration::from_secs(10)));
    let sql = Sql {
        database: &database,
        password: Some(PASSWORD),
        dial: &dial,
    };
    answer(&sql, action, arguments)
}

fn count() -> Value {
    asked("ann", false, QUERY, &json!({"sql": "SELECT count(*) AS n FROM orders"})).unwrap()["rows"][0]["n"].clone()
}

#[test]
#[ignore = "needs a real PostgreSQL"]
fn a_real_server_answers_and_keeps_what_only_reads_from_changing_it() {
    let tables = asked("ann", false, TABLES, &json!({})).unwrap().to_string();
    assert!(tables.contains("orders") && tables.contains("open_orders"), "{tables}");
    let table = asked("ann", false, TABLE, &json!({"table": "orders"}))
        .unwrap()
        .to_string();
    assert!(table.contains("amount") && table.contains("PRIMARY KEY"), "{table}");

    let some = json!({"sql": "SELECT id, amount, note, made FROM orders WHERE id > $1 ORDER BY id", "values": [1]});
    println!("{}", asked("ann", false, QUERY, &some).unwrap());
    let before = count();
    for change in [
        "DELETE FROM orders",
        "WITH gone AS (DELETE FROM orders RETURNING id) SELECT * FROM gone",
        "SELECT add_order()",
        "COMMIT; DELETE FROM orders",
        "SELECT set_config('transaction_read_only', 'off', false)",
        "COPY orders TO PROGRAM 'cat'",
    ] {
        let said = asked("ann", false, QUERY, &json!({"sql": change}));
        println!("{change}: {said:?}");
        assert_eq!(count(), before, "{change}");
        assert!(said.is_err() || change.contains("set_config"), "{change}");
    }
    let slow = asked("ann", false, QUERY, &json!({"sql": "SELECT pg_sleep(60)"}));
    assert!(slow.is_err(), "{slow:?}");

    let insert = json!({"sql": "INSERT INTO orders (amount, note) VALUES ($1, $2)", "values": [5, "it's new"]});
    println!("{:?}", asked("ann", true, EXECUTE, &insert).unwrap());
    assert_ne!(count(), before);
}

#[test]
#[ignore = "needs a real PostgreSQL"]
fn a_real_server_is_refused_for_a_superuser_and_takes_an_encrypted_sign_in() {
    let mighty = asked("root", false, QUERY, &json!({"sql": "SELECT 1"}));
    assert!(matches!(mighty, Err(Failure::TooMighty(_))), "{mighty:?}");
    let (server, trusted) = real("ann");
    let dial = |config| Dial::with(config, Duration::from_secs(10));
    let sign_in = |password| {
        let wire = postgres::encrypted(&server, &dial(trusted.clone()))?;
        postgres::signed_in(wire, &server, Some(password)).map(postgres::Session::leave)
    };
    assert_eq!(sign_in(PASSWORD), Ok(()));
    let wrong = sign_in("wrong");
    assert!(wrong.is_err(), "{wrong:?}");
}
