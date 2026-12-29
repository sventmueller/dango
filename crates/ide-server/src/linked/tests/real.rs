//! Two servers on two machines over the tailnet. This process is the one, `REAL_SERVER='<socket>|<project>|<marker>'`
//! names the other: a real `ide-server` whose socket is forwarded here, the id of a project of its own, and a file
//! this test makes once the other server is to be restarted.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ide_central::wire::{Call as Asked, Memory};
use ide_peering::wire::{CentralPlace, CentralStep};
use ide_wire::Endpoint;
use ide_wire::capability::CENTRAL;

use super::*;

const PATIENCE: Duration = Duration::from_secs(60);

fn asked<T: serde::de::DeserializeOwned>(app: &App, call: &Call) -> T {
    let answer = app.addon(SERVERS, call, PATIENCE).expect("taken");
    answer.expect("a content").read().expect("read")
}

fn app(socket: &Path) -> App {
    let endpoint = Endpoint::new(socket, socket);
    App::reach_for(|| endpoint.connect(), ClientKind::Mac, ide_product::VERSION, &[CENTRAL]).expect("welcome")
}

fn until(what: &str, is_so: impl Fn() -> bool) {
    let begun = Instant::now();
    while !is_so() {
        assert!(begun.elapsed() < PATIENCE, "{what}");
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("{what}: {:.1} s", begun.elapsed().as_secs_f32());
}

fn instructions(at: &App) -> String {
    let memory = at.addon(CENTRAL, &Asked::Memory { search: String::new() }, PATIENCE);
    let memory: Memory = memory.expect("taken").expect("a content").read().expect("the memory");
    memory.instructions
}

#[test]
#[ignore = "needs a server on another machine, named by REAL_SERVER"]
fn two_machines_connect_and_the_central_workspace_moves_and_stays_over_a_restart() {
    let named = std::env::var("REAL_SERVER").expect("REAL_SERVER names the other server");
    let [socket, project, marker] = named.split('|').collect::<Vec<_>>()[..] else {
        panic!("a socket, a project and a marker");
    };
    let (socket, marker) = (PathBuf::from(socket), PathBuf::from(marker));
    let here = Server::new("linked-real");
    here.hub.network().leave_loopback();
    super::central::with_central(&here, true);
    super::central::instruct(&here, "be brief");
    let there = app(&socket);

    let own = here.invite();
    let other: Invitation = asked(&there, &Call::Invite {});
    println!(
        "addresses: {} here, {} there",
        own.addresses.len(),
        other.addresses.len()
    );
    let shown = vec![ServerGrant {
        project: project.to_owned(),
        rights: vec![Right::State],
    }];
    here.link(&own, &other, here.sees_shop()).expect("connected here");
    let back = Call::Link {
        own: other.public.clone(),
        server: own.clone(),
        allowed: shown,
    };
    there.addon(SERVERS, &back, PATIENCE).expect("connected there");
    let known = || {
        let known = list(&here.hub).expect("the list").known;
        known.into_iter().find(|known| known.server == other.server)
    };
    until("this server sees the other one", || {
        known().is_some_and(|known| known.state.is_some())
    });
    until("the other one sees this server", || {
        let servers: Servers = asked(&there, &Call::List {});
        let mut known = servers.known.into_iter();
        known.any(|known| known.server == own.server && known.state.is_some())
    });

    let step = |step| -> CentralPlace { asked(&there, &Call::Central { step }) };
    let wait = CentralStep::Await {
        from: own.server.clone(),
        id: None,
        projects: vec![project.to_owned()],
    };
    let id = step(wait).arrives.expect("awaited").id;
    let at_home = here.join(ClientKind::Mac, Origin::Local);
    let go = CentralStep::Move {
        to: other.server.clone(),
        id,
    };
    let _: CentralPlace = asked(&at_home, &Call::Central { step: go });
    assert_eq!(here.hub.central().moving.wait_ended(PATIENCE).problem, None);
    assert!(!here.hub.central().is_on(), "only one works");
    // The older connection was offered no central workspace; the app connects anew then, too.
    let there = app(&socket);
    assert_eq!(instructions(&there), "be brief");

    std::fs::write(&marker, "").expect("written");
    until("the restart of the other one", || !there.is_open());
    until("its return", || {
        Endpoint::new(&socket, &socket).connect().is_ok() && !marker.exists()
    });
    until("this server sees it again", || {
        known().is_some_and(|known| known.contact == Contact::Connected)
    });
    assert_eq!(instructions(&app(&socket)), "be brief", "it is kept over the restart");
}
