//! A service that signs users in only for apps it knows.

use super::*;
use crate::wire::OwnClient;

fn connect(scene: &Scene, client: Option<OwnClient>) -> Result<Answer, Why> {
    scene.desk.answer(Call::Connect {
        service: Service::Address(URL.into()),
        name: "Shop".into(),
        projects: None,
        key: None,
        client,
        variables: BTreeMap::new(),
        confirmed: false,
    })
}

fn own(id: &str) -> Option<OwnClient> {
    let (id, secret) = (id.to_owned(), Some("hush".to_owned()));
    Some(OwnClient { id, secret })
}

#[test]
fn an_app_the_user_registered_there_signs_in_and_is_used_again() {
    let strict = Shop {
        strict: true,
        ..Shop::default()
    };
    let scene = scene("desk-client", strict);
    let asked = connect(&scene, None).unwrap();
    let Answer::Step(Step::Client { redirect, or_key: true }) = asked else {
        panic!("{asked:?}");
    };
    assert_eq!(redirect, ide_oauth::redirect_uri(CALLBACK_PORT));
    assert!(connect(&scene, own("two words")).is_err());

    let Ok(Answer::Step(Step::Browser { address, state, .. })) = connect(&scene, own("mine")) else {
        panic!("it goes to the browser");
    };
    assert!(
        address.contains("client_id=mine") && !address.contains("hush"),
        "{address}"
    );
    let back = Call::Returned {
        state,
        code: "code".into(),
        issuer: None,
    };
    let Step::Done { id } = scene.step(back) else {
        panic!("it is connected");
    };
    let sent = scene.shop.exchanged.lock().unwrap().join("\n");
    assert!(
        sent.contains("client_id=mine") && sent.contains("client_secret=hush"),
        "{sent}"
    );

    let again = Call::Again {
        id,
        key: None,
        client: None,
        confirmed: false,
    };
    let _ = scene.shop.token.fetch_add(1, Ordering::SeqCst);
    let Step::Browser { address, .. } = scene.step(again) else {
        panic!("it goes to the browser anew");
    };
    assert!(
        address.contains("client_id=mine"),
        "nobody has to type it twice: {address}"
    );
}
