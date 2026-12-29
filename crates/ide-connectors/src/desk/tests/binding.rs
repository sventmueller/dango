//! What a kept secret is for: its sign-in, its program and those who may renew it.

use std::sync::atomic::AtomicBool;

use ide_secrets::{SecretError, Turn};

use super::*;

/// Secrets that refuse to be changed while `full`.
#[derive(Default)]
struct Full {
    kept: Memory,
    full: AtomicBool,
}

impl Full {
    fn takes(&self) -> Result<(), SecretError> {
        if self.full.load(Ordering::SeqCst) {
            return Err(SecretError::other("no room".into()));
        }
        Ok(())
    }
}

impl SecretStore for Full {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        self.kept.get(account)
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        self.takes().and_then(|()| self.kept.set(account, secret))
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.takes().and_then(|()| self.kept.delete(account))
    }

    fn turn(&self, account: &str) -> Turn<'_> {
        self.kept.turn(account)
    }
}

fn again(id: &str) -> Call {
    Call::Again {
        id: id.into(),
        key: None,
        client: None,
        confirmed: false,
    }
}

/// Signs in anew at the connection `id`, as another account may.
fn sign_in_anew(desk: &Desk, id: &str) -> Result<Answer, Why> {
    match desk.answer(again(id))? {
        Answer::Step(Step::Browser { state, .. }) => desk.answer(Call::Returned {
            state,
            code: "code".into(),
            issuer: None,
        }),
        other => Ok(other),
    }
}

/// Has the service forget the token, so that the next use wants a new one or a new sign-in.
fn forget_token(scene: &Scene) {
    scene.shop.token.fetch_add(1, Ordering::SeqCst);
}

#[test]
fn a_sign_in_is_renewed_and_revoked_only_where_it_was_made() {
    for change in [
        |target: &mut Target| target.issuer.token = "https://evil.example/token".into(),
        |target: &mut Target| target.issuer.revoke = Some("https://evil.example/revoke".into()),
        |target: &mut Target| target.issuer.issuer = "https://evil.example".into(),
    ] {
        let scene = scene("desk-target", Shop::default());
        let id = scene.connected();
        let write = |connection: &mut Connection| change(connection.target.as_mut().unwrap());
        scene.desk.edit(&id, write).unwrap();
        forget_token(&scene);
        assert_eq!(scene.use_it("search"), Err(NotUsed::SignIn));
        assert_eq!(scene.desk.get(&id).unwrap().state, State::SignIn);
        assert_eq!(scene.shop.exchanged.lock().unwrap().len(), 1, "nothing was renewed");
        scene.desk.answer(Call::Disconnect { id }).unwrap();
        assert!(scene.shop.revoked.lock().unwrap().is_empty());
        let asked = scene.shop.asked.lock().unwrap();
        assert!(!asked.iter().any(|url| url.contains("evil")), "{asked:?}");
    }
}

#[test]
fn a_program_gets_its_variables_only_as_the_user_connected_it() {
    let connect = |scene: &Scene, variables: &[(&str, &str)]| {
        let script = ide_core::testing::script(scene.folder.path(), "server", SAYS);
        let variables = variables.iter().map(|(name, value)| ((*name).into(), (*value).into()));
        let step = scene.step(Call::Connect {
            service: Service::Program(Program {
                command: script.display().to_string(),
                args: vec!["one two".into()],
            }),
            name: "Shop".into(),
            projects: None,
            key: None,
            client: None,
            variables: variables.collect(),
            confirmed: false,
        });
        let Step::Done { id } = step else {
            panic!("{step:?}");
        };
        scene.set(&id, &[("say", Setting::Asks)]);
        id
    };
    let scene = scene("desk-program-changed", open());
    let id = connect(&scene, &[("WORD", "hush")]);
    scene.use_it("say").unwrap();
    // As a person reads it, the command stays the same.
    let split = |connection: &mut Connection| {
        connection.program.as_mut().unwrap().args = vec!["one".into(), "two".into()];
    };
    scene.desk.edit(&id, split).unwrap();
    scene.desk.programs.end(&id);
    assert!(matches!(scene.use_it("say"), Err(NotUsed::Refused(_))));
    assert!(sign_in_anew(&scene.desk, &id).is_err(), "nor by signing in anew");

    scene.desk.answer(Call::Disconnect { id }).unwrap();
    let id = connect(&scene, &[]);
    let other = |connection: &mut Connection| connection.program.as_mut().unwrap().command = "/bin/other".into();
    scene.desk.edit(&id, other).unwrap();
    assert!(matches!(scene.use_it("say"), Err(NotUsed::Refused(_))));
}

#[test]
fn a_use_agreed_to_for_one_sign_in_never_gets_the_secret_of_the_next() {
    let scene = scene("desk-account", Shop::default());
    let id = scene.connected();
    let before = scene.desk.get(&id).unwrap();
    assert!(scene.desk.current(&before, None).is_ok());
    sign_in_anew(&scene.desk, &id).unwrap();
    for refused in [None, Some("token-1")] {
        let read = scene.desk.current(&before, refused).map(drop);
        assert_eq!(read, Err(NotUsed::Changed));
    }
    let now = scene.desk.get(&id).unwrap();
    assert!(scene.desk.current(&now, None).is_ok());

    // As after an end of the server between the two files.
    let other = |connection: &mut Connection| connection.account = "other".into();
    scene.desk.edit(&id, other).unwrap();
    assert_eq!(scene.use_it("search"), Err(NotUsed::SignIn));
    assert_eq!(scene.desk.get(&id).unwrap().state, State::SignIn);
}

#[test]
fn a_new_sign_in_that_cannot_be_kept_leaves_the_one_before() {
    let mut scene = scene("desk-full", Shop::default());
    let secrets = Arc::new(Full::default());
    let shop = Arc::clone(&scene.shop);
    let dial = move |_, _| Arc::clone(&shop) as Arc<dyn Net>;
    let store = Arc::clone(&secrets);
    let environment = Box::new(Vec::new);
    scene.desk = Desk::with(scene.folder.path().into(), store, environment, Box::new(dial)).unwrap();
    let id = scene.connected();
    let before = scene.desk.get(&id).unwrap();
    secrets.full.store(true, Ordering::SeqCst);
    assert!(sign_in_anew(&scene.desk, &id).is_err());
    assert_eq!(scene.desk.get(&id).unwrap(), before);
    secrets.full.store(false, Ordering::SeqCst);
    let secret = scene.desk.current(&before, None);
    assert!(secret.is_ok_and(|secret| secret.is_some_and(|secret| secret.account == before.account)));
}
