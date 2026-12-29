//! The central workspace between two servers over their own connection: the user's app alone has it move, whatever the
//! servers may do at each other.

use ide_central::wire::{Call as Asked, Memory};
use ide_peering::wire::{CentralClaim, CentralPlace, CentralStep, MoveStands, MoveStep, Moved};
use ide_wire::capability::CENTRAL;

use super::*;

/// Lets `server` have a central workspace, one of its own where it `is_born`.
pub(super) fn with_central(server: &Server, is_born: bool) {
    let file = server.dir.path().join("server-state.json");
    crate::central::start(&server.hub, &file, is_born);
    crate::connectors::stand_in(&server.hub, &server.dir.path().join("connectors"));
}

fn step(app: &App, step: CentralStep) -> Result<CentralPlace, String> {
    match app.addon(SERVERS, &Call::Central { step }, WAIT) {
        Ok(answer) => Ok(answer.expect("a content").read().expect("the place")),
        Err(crate::AskError::Refused(why)) => Err(why.reason),
        Err(other) => panic!("no answer: {other}"),
    }
}

pub(super) fn instruct(server: &Server, text: &str) {
    let call = Asked::SetInstructions { text: text.into() };
    crate::central::answer(&server.hub, call).expect("kept");
}

#[test]
fn it_moves_by_the_users_app_at_both_servers_though_neither_may_do_anything_there() {
    let (a, b) = (Server::new("linked-central-a"), Server::new("linked-central-b"));
    with_central(&a, true);
    with_central(&b, false);
    introduce(&a, &b, false);
    instruct(&a, "be brief");
    let (at_a, at_b) = (
        a.join(ClientKind::Mac, Origin::Local),
        b.join(ClientKind::Mac, Origin::Local),
    );
    let wait = CentralStep::Await {
        from: a.id(),
        id: None,
        projects: vec![b.shop.clone()],
    };
    let id = step(&at_b, wait).expect("it waits").arrives.expect("awaited").id;
    let (to, stranger) = (b.id(), "ef".repeat(32));
    let nowhere = CentralStep::Move {
        to: stranger,
        id: id.clone(),
    };
    assert!(step(&at_a, nowhere).is_err(), "only to a connected one");
    assert!(a.hub.central().is_on(), "a refusal stops nothing");
    step(&at_a, CentralStep::Move { to: to.clone(), id }).expect("it stops");
    let ended = a.hub.central().moving.wait_ended(WAIT);
    assert_eq!(ended.problem, None);

    let old = step(&at_a, CentralStep::Look {}).expect("the place");
    assert!(old.went.is_some_and(|went| went.told && went.to == to));
    assert!(!a.hub.central().is_on() && b.hub.central().is_on());
    let memory = crate::central::answer(&b.hub, Asked::Memory { search: String::new() });
    let memory: Memory = memory.expect("read").read().expect("the memory");
    assert_eq!(memory.instructions, "be brief");

    let line = over_ssh(&b);
    let reached = line.addon(CENTRAL, &Asked::Overview {}, WAIT).is_ok();
    // Only a server without an app of its own takes who comes over ssh for the user.
    assert_eq!(reached, !cfg!(target_os = "macos"));
}

/// A connection as the user's app has it to an added server.
fn over_ssh(server: &Server) -> App {
    let open = || {
        let (ours, theirs) = UnixStream::pair()?;
        let hub = Arc::clone(&server.hub);
        std::thread::spawn(move || crate::serve::accept(&hub, theirs, Origin::Local, crate::serve::seat()));
        Ok(ours)
    };
    App::reach_for(open, ClientKind::Bridge, "1", &[CENTRAL]).expect("welcome")
}

#[test]
fn nobody_else_has_it_move() {
    let (a, b) = (
        Server::new("linked-central-closed-a"),
        Server::new("linked-central-closed-b"),
    );
    with_central(&a, true);
    with_central(&b, true);
    introduce(&a, &b, false);
    let peer = |kind| {
        Origin::Device(Peer {
            id: "d".into(),
            name: "n".into(),
            kind,
        })
    };
    let phone = a.join(ClientKind::Phone, peer(DeviceKind::Phone));
    for asked in [
        CentralStep::Look {},
        CentralStep::GiveUp {},
        CentralStep::Begin { arrived: false },
    ] {
        assert!(step(&phone, asked).is_err());
    }
    let line = a.join(ClientKind::Bridge, Origin::Local);
    if cfg!(target_os = "macos") {
        assert!(step(&line, CentralStep::Look {}).is_err(), "no command line on a Mac");
    }

    let app_over_ssh = over_ssh(&a);
    if cfg!(target_os = "macos") {
        let asked = app_over_ssh.addon(CENTRAL, &Asked::Overview {}, WAIT);
        assert!(asked.is_err(), "naming it opens nothing on a Mac");
    }

    let other = a.as_other(&b);
    let call = Wire::addon(
        SERVERS,
        &Call::Central {
            step: CentralStep::Look {},
        },
    )
    .expect("json");
    assert!(other.call(call, WAIT).is_err(), "a server asks, it commands nothing");
    let begins = MoveStep::HandedOver { digest: "d".into() };
    let ask = |step| Ask::Move { id: "m".into(), step };
    assert!(told::<Moved>(&other, &ask(begins)).is_err());
    let stands: Moved = told(&other, &ask(MoveStep::Stands {})).expect("answered");
    assert_eq!(stands.stands, MoveStands::Over);
    let claim = CentralClaim::default();
    let theirs: CentralClaim = told(&other, &Ask::Central { claim }).expect("answered whatever it may do");
    assert_eq!(theirs.own, None, "nothing is in it");
    instruct(&a, "be brief");
    let claim = CentralClaim::default();
    let theirs: CentralClaim = told(&other, &Ask::Central { claim }).expect("answered");
    assert_eq!(theirs.own.map(|mark| mark.number), Some(1));
}
