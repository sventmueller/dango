use super::*;
use crate::sql::stub::{Entry, PASSWORD, Reply, Stub};
use crate::wire::{Database, Engine};

fn connecting(database: &Database, password: Option<&str>) -> Call {
    Call::Connect {
        service: Service::Database(database.clone()),
        name: String::new(),
        projects: Some(vec!["/p".into()]),
        key: password.map(|password| Key {
            header: "Password".into(),
            value: password.into(),
        }),
        client: None,
        variables: BTreeMap::new(),
        confirmed: false,
    }
}

#[test]
fn a_database_asks_for_its_password_and_keeps_it_secret_and_bound_to_its_server() {
    let stub = Stub::new(Entry::Scram, &[]);
    let database = Database {
        engine: Engine::Postgres(stub.server.clone()),
        writable: true,
    };
    let mut scene = scene("desk-database", open());
    let dialing = stub.dialing();
    scene.desk.mail = Box::new(move |silence| Ok(dialing(silence)));
    let connect = |password: Option<&str>| scene.desk.answer(connecting(&database, password));
    assert!(matches!(connect(None), Ok(Answer::Step(Step::Key { .. }))));
    assert!(connect(Some("wrong")).is_err() && connect(Some("")).is_err() && scene.desk.is_empty());
    let Ok(Answer::Step(Step::Done { id })) = connect(Some(PASSWORD)) else {
        panic!("it connects");
    };
    let connection = scene.desk.get(&id).unwrap();
    assert_eq!((connection.name.as_str(), &connection.kind), ("shop", &Kind::Database));
    let file = std::fs::read_to_string(scene.folder.path().join("connections.json")).unwrap();
    let shown = serde_json::to_string(&scene.desk.look(&id).unwrap()).unwrap();
    assert!(!file.contains(PASSWORD) && !shown.contains(PASSWORD));

    // Even where the user says that it only reads, as the next statement is another.
    let settings = BTreeMap::from([("execute".to_owned(), Setting::Reads)]);
    (scene.desk.edit(&id, |connection| connection.settings = settings)).unwrap();
    let want = |action: &str, sql: &str| {
        let who = (Role::Thread, Path::new("/p"), Marks::default());
        scene.desk.want(who, ("shop", action), json!({ "sql": sql })).unwrap()
    };
    let query = want("query", "SELECT 1");
    assert_eq!(ask(Role::Thread, &query.used), Ask::Once(Scope::Connection));
    let execute = want("execute", "DELETE FROM goods");
    assert_eq!(ask(Role::Thread, &execute.used), Ask::EveryTime);
    assert!(!scene.desk.carry_out(&query, "Thread 1").unwrap().failed);

    // Whoever changes the file alone gets no password sent anywhere else.
    let moved = scene.desk.edit(&id, |connection| {
        if let Some(Engine::Postgres(server)) = connection.database.as_mut().map(|one| &mut one.engine) {
            server.host = "localhost".into();
        }
    });
    moved.unwrap();
    let before = stub.said().len();
    let refused = scene.desk.carry_out(&query, "Thread 1");
    assert!(matches!(refused, Err(NotUsed::Refused(_))), "{refused:?}");
    assert_eq!(stub.said().len(), before);
}

#[test]
fn a_mighty_user_is_told_of_and_not_connected() {
    let roles = vec![vec![Some("pg_execute_server_program".into())]];
    let script = [("SELECT r.rolname", Reply::Rows(&["rolname"], roles))];
    let stub = Stub::new(Entry::Open, &script);
    let mut scene = scene("desk-mighty", open());
    let dialing = stub.dialing();
    scene.desk.mail = Box::new(move |silence| Ok(dialing(silence)));
    let database = Database {
        engine: Engine::Postgres(stub.server.clone()),
        writable: false,
    };
    let why = scene.desk.answer(connecting(&database, None)).unwrap_err();
    assert!(why.contains("pg_execute_server_program"), "{why}");
    assert!(scene.desk.is_empty());
}

#[test]
fn a_file_is_connected_without_a_password_and_by_the_path_it_really_has() {
    let folder = scratch("desk-file");
    let path = folder.path().canonicalize().unwrap().join("shop.db");
    let made = rusqlite::Connection::open(&path).unwrap();
    made.execute_batch("CREATE TABLE goods (id)").unwrap();
    let link = folder.path().join("link.db");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    let of = |path: &Path| Database {
        engine: Engine::Sqlite(path.to_owned()),
        writable: false,
    };
    let scene = scene("desk-file-desk", open());
    assert!(scene.desk.answer(connecting(&of(&link), Some("x"))).is_err());
    let text = folder.path().join("notes.txt");
    std::fs::write(&text, "no database, but long enough to be read as the head of one").unwrap();
    assert!(scene.desk.answer(connecting(&of(&text), None)).is_err());
    let Ok(Answer::Step(Step::Done { id })) = scene.desk.answer(connecting(&of(&link), None)) else {
        panic!("it connects");
    };
    let connection = scene.desk.get(&id).unwrap();
    assert_eq!(Path::new(&connection.address), path);
    assert_eq!(connection.name, "shop.db");
}
