use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use ide_companion::Snapshot;
use ide_wire_net::{Credentials, Key};

use super::*;

/// How long a test waits for what must come without it.
const HANGS: Duration = Duration::from_secs(20);

fn server(mark: u8) -> Server {
    Server {
        name: format!("box-{mark}"),
        addresses: vec![format!("10.0.0.{mark}:1"), format!("10.0.1.{mark}:1")],
        credentials: Credentials::shared("phone".into(), Key([0; 32]), Fingerprint([mark; 32])),
        prefix: None,
    }
}

/// What a read of the server `mark` brings when it answers.
fn found(mark: u8) -> Option<(Option<String>, Publication)> {
    let snapshot = Snapshot {
        prefix: prefix(mark),
        ..Snapshot::default()
    };
    Some(super::super::publication(&server(mark), snapshot, 1.0))
}

fn prefix(mark: u8) -> String {
    format!("p{mark}")
}

fn mark(server: &Server) -> u8 {
    server.credentials.fingerprint.0[0]
}

/// `heard` in short: the record that answered, or that went silent.
fn short(heard: &Heard) -> String {
    match heard {
        Heard::Answered(publication, _) => publication.record.clone(),
        Heard::Silent(record) => format!("silent {}", record.as_deref().unwrap_or("unknown")),
        Heard::Settled => "settled".into(),
    }
}

fn next(told: &Receiver<String>) -> String {
    told.recv_timeout(HANGS)
        .expect("told without waiting for another server")
}

/// One whole round in which the servers of `answering` answer; what it told.
fn round(routes: &Mutex<Routes>, servers: &[Server], answering: &[u8]) -> Vec<String> {
    let told = Mutex::new(Vec::new());
    let answer = |server: &Server| found(mark(server)).filter(|_| answering.contains(&mark(server)));
    read(routes, servers, &answer, &|heard| {
        told.lock().unwrap().push(short(&heard));
    });
    told.into_inner().unwrap()
}

#[test]
fn each_server_shows_as_it_answers_while_another_is_out_of_reach() {
    let routes = Mutex::new(Routes::new());
    let servers = [server(1), server(2), server(3)];
    let (release, blocked): (Sender<()>, Receiver<()>) = channel();
    let blocked = Mutex::new(blocked);
    let (tell, told) = channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let answer = |server: &Server| {
                if mark(server) == 1 {
                    let _ = blocked.lock().unwrap().recv();
                    return None;
                }
                found(mark(server))
            };
            read(&routes, &servers, &answer, &|heard| tell.send(short(&heard)).unwrap());
        });
        let mut first = [next(&told), next(&told)];
        first.sort();
        assert_eq!(first, ["mac-p2", "mac-p3"]);
        {
            let routes = lock(&routes);
            assert_eq!(routes.route("p2"), Some(&servers[1]));
            assert!(!routes.silent("p1"), "its own try has not ended");
            assert!(routes.undecided("p1"), "so what waits for it may still go directly");
            assert!(!routes.undecided("p2"));
        }
        drop(release);
        assert_eq!([next(&told), next(&told)], ["silent unknown", "settled"]);
        assert!(lock(&routes).silent("p1"));
        assert!(!lock(&routes).undecided("p1"));
    });
    assert_eq!(lock(&routes).workers, 0);
}

#[test]
fn a_round_keeps_the_route_of_every_server_until_its_own_try_fails() {
    let routes = Mutex::new(Routes::new());
    let servers = [server(1), server(2)];
    assert_eq!(
        round(&routes, &servers, &[1, 2]).len(),
        3,
        "two answers and that all were tried"
    );
    assert_eq!(lock(&routes).begin(&servers), 2);
    let mut routes = routes.into_inner().unwrap();
    assert!(servers.iter().all(|server| routes.connected(server)));
    let (one, started) = routes.next().unwrap();
    let told = routes.finish(&one, started, None).unwrap();
    assert_eq!(short(&told), "silent mac-p1");
    assert_eq!(routes.route("p1"), None);
    assert!(routes.silent("p1"));
    assert_eq!(routes.route("p2"), Some(&servers[1]), "still under way");
}

#[test]
fn a_server_is_read_once_at_a_time_and_once_more_when_asked_for_meanwhile() {
    let mut routes = Routes::new();
    let servers = [server(1)];
    assert_eq!(routes.begin(&servers), 1);
    assert_eq!(routes.begin(&servers), 0);
    let (one, started) = routes.next().unwrap();
    assert!(
        routes.waiting.is_empty(),
        "the second call came before the read started"
    );
    routes.finish(&one, started, found(1));
    assert!(routes.release(&one, started));
    assert!(routes.next().is_none());

    assert_eq!(routes.begin(&servers), 1);
    let (one, started) = routes.next().unwrap();
    assert_eq!(routes.begin(&servers), 0, "it is being read");
    assert_eq!(routes.begin(&servers), 0);
    assert!(routes.waiting.is_empty());
    routes.finish(&one, started, found(1));
    assert!(!routes.release(&one, started), "all were tried before");
    let (one, started) = routes.next().expect("once more");
    routes.finish(&one, started, found(1));
    routes.release(&one, started);
    assert!(routes.next().is_none());
    assert_eq!(routes.workers, 0);
}

#[test]
fn a_server_that_moved_while_it_was_read_is_read_again_where_it_is_now() {
    let mut routes = Routes::new();
    routes.begin(&[server(1)]);
    let (before, started) = routes.next().unwrap();
    let moved = Server {
        addresses: vec!["10.0.9.1:1".into()],
        ..server(1)
    };
    routes.begin(std::slice::from_ref(&moved));
    routes.finish(&before, started, found(1));
    assert_eq!(routes.route("p1"), Some(&moved), "a command goes there as well");
    routes.release(&before, started);
    assert_eq!(routes.next().unwrap().0, moved);
}

#[test]
fn a_late_failure_does_not_hide_a_newer_answer() {
    let mut routes = Routes::new();
    let one = server(1);
    routes.begin(std::slice::from_ref(&one));
    let (_, started) = routes.next().unwrap();
    routes.answered(prefix(1), &one);
    assert!(
        routes.finish(&one, started, None).is_none(),
        "the user's own check reached it after that read began"
    );
    assert_eq!(routes.route("p1"), Some(&one));
}

#[test]
fn only_a_few_servers_are_read_at_once_and_those_that_answered_last_go_first() {
    let mut routes = Routes::new();
    let servers: Vec<Server> = (1..=6).map(server).collect();
    routes.answered(prefix(6), &servers[5]);
    assert_eq!(routes.begin(&servers[..5]), PARALLEL);
    assert!(
        !routes.connected(&servers[5]),
        "a server that is no longer paired is forgotten"
    );
    routes.answered(prefix(5), &servers[4]);
    assert_eq!(routes.begin(&servers), 0, "the workers there take the new one too");
    assert_eq!(routes.waiting.len(), 6);

    let mut routes = Routes::new();
    routes.answered(prefix(5), &servers[4]);
    routes.begin(&servers);
    assert_eq!(routes.next().unwrap().0, servers[4]);
}

#[test]
fn a_server_forgotten_while_it_is_read_tells_nothing() {
    let mut routes = Routes::new();
    routes.begin(&[server(1), server(2)]);
    let (one, started) = routes.next().unwrap();
    routes.begin(&[server(2)]);
    assert!(routes.finish(&one, started, found(1)).is_none());
    assert_eq!(routes.route("p1"), None);
    assert!(!routes.release(&one, started), "the other was not tried yet");
}

#[test]
fn a_server_paired_again_while_its_old_read_runs_keeps_its_one_place_in_the_queue() {
    let mut routes = Routes::new();
    let servers = [server(1)];
    routes.begin(&servers);
    let (old, old_started) = routes.next().unwrap();
    routes.begin(&[]);
    routes.begin(&servers);
    routes.release(&old, old_started);
    routes.begin(&servers);
    assert_eq!(routes.waiting.len(), 1);
    let (one, started) = routes.next().unwrap();
    routes.begin(&servers);
    assert!(routes.waiting.is_empty(), "it is being read");
    routes.release(&one, started);
    assert_eq!(routes.waiting.len(), 1, "once more");
}

#[test]
fn the_end_of_an_old_read_does_not_end_the_one_that_runs_since_the_server_was_paired_again() {
    let mut routes = Routes::new();
    let servers = [server(1)];
    routes.begin(&servers);
    let (old, old_started) = routes.next().unwrap();
    routes.begin(&[]);
    routes.begin(&servers);
    let (new, started) = routes.next().unwrap();
    routes.release(&old, old_started);
    routes.begin(&servers);
    assert!(routes.waiting.is_empty(), "the new read still runs");
    routes.release(&new, started);
    assert_eq!(routes.waiting.len(), 1);
}

#[test]
fn without_a_paired_server_there_is_nothing_to_wait_for() {
    let routes = Mutex::new(Routes::new());
    assert!(lock(&routes).undecided("p1"));
    assert_eq!(round(&routes, &[], &[]), ["settled"]);
    assert!(round(&routes, &[], &[]).is_empty(), "said once");
    assert!(lock(&routes).silent("p1"));
}

#[test]
fn the_address_a_server_last_answered_at_is_tried_first() {
    let mut routes = Routes::new();
    let (one, two) = (server(1), server(2));
    assert_eq!(routes.addresses(&one), one.addresses);
    routes.reached(&one, "10.0.1.1:1");
    assert_eq!(routes.addresses(&one), ["10.0.1.1:1", "10.0.0.1:1"]);
    assert_eq!(routes.addresses(&two), two.addresses);
    routes.reached(&one, "10.0.0.1:1");
    assert_eq!(routes.addresses(&one), one.addresses);
}

#[test]
fn a_server_that_comes_back_names_its_record_once_it_went() {
    let routes = Mutex::new(Routes::new());
    let servers = [server(1)];
    let rounds = [&[1][..], &[], &[], &[1]];
    let told = rounds.map(|answering| round(&routes, &servers, answering).join(", "));
    assert_eq!(told, ["mac-p1, settled", "silent mac-p1", "silent unknown", "mac-p1"]);
}

#[test]
fn a_server_stays_the_same_one_while_its_key_moves() {
    let mut routes = Routes::new();
    let before = server(1);
    routes.begin(std::slice::from_ref(&before));
    let (_, started) = routes.next().unwrap();
    routes.finish(&before, started, found(1));
    let mut after = before.clone();
    after.credentials = Credentials::of_pair(ide_wire_net::KeyPair::new().unwrap(), 1, Fingerprint([1; 32]));
    assert!(routes.connected(&after));
    routes.begin(std::slice::from_ref(&after));
    assert_eq!(routes.route("p1"), Some(&after), "with the key it has now");
}

#[test]
fn a_refusal_counts_until_the_server_lets_the_iphone_in_or_is_forgotten() {
    let mut routes = Routes::new();
    let (one, two) = (server(1), server(2));
    for refused in [&one, &one, &two] {
        routes.refused(refused);
    }
    assert_eq!(routes.all_refused(), [Fingerprint([1; 32]), Fingerprint([2; 32])]);
    routes.reached(&one, "10.0.0.1:1");
    assert_eq!(routes.all_refused(), [Fingerprint([2; 32])]);
    routes.begin(std::slice::from_ref(&one));
    assert!(routes.all_refused().is_empty());
}

#[test]
fn a_server_icloud_does_not_lead_to_keeps_its_way_while_it_is_silent() {
    let routes = Mutex::new(Routes::new());
    let linux = Server {
        prefix: Some(prefix(1)),
        ..server(1)
    };
    let servers = [linux.clone(), server(2)];
    let of_linux = Snapshot {
        prefix: prefix(1),
        device: Device::Linux,
        ..Snapshot::default()
    };
    round(&routes, &servers, &[]);
    assert_eq!(
        lock(&routes).direct_only("p1"),
        None,
        "nothing says yet what machine it is"
    );
    lock(&routes).note_kind(&of_linux, linux.fingerprint());
    assert_eq!(
        lock(&routes).direct_only("p1"),
        Some(&linux),
        "known from a kept snapshot"
    );
    assert!(lock(&routes).lost_one(), "worth trying again soon from launch on");

    round(&routes, &servers, &[1, 2]);
    assert!(!lock(&routes).lost_one());
    round(&routes, &servers, &[]);
    let routes = routes.into_inner().unwrap();
    assert_eq!(routes.route("p1"), None);
    assert_eq!(routes.direct_only("p1"), Some(&linux));
    assert_eq!(routes.direct_only("p2"), None, "a Mac's commands take iCloud");
    assert!(routes.lost_one());
}

#[test]
fn a_server_that_refused_this_iphone_says_so_until_it_answers() {
    let mut routes = Routes::new();
    routes.answered("p1".into(), &server(1));
    assert_eq!(routes.turned_away("p1"), None);
    routes.refused(&server(1));
    assert_eq!(routes.turned_away("p1"), Some(super::super::fit::unpaired()));
    routes.reached(&server(1), "10.0.0.1:1");
    assert_eq!(routes.turned_away("p1"), None);
}

#[test]
fn a_linux_server_of_an_earlier_run_is_known_though_its_ids_were_not_kept_with_it() {
    let mut routes = Routes::new();
    let one = server(1);
    routes.was_direct_only("p1", one.fingerprint());
    assert_eq!(routes.direct_only("p1"), None, "it is not paired");
    routes.begin(std::slice::from_ref(&one));
    assert_eq!(routes.direct_only("p1"), Some(&one));
    assert!(!routes.lost_one(), "it was not tried yet");
    routes.refused(&one);
    assert_eq!(routes.turned_away("p1"), Some(super::super::fit::unpaired()));
    let mut taken = Routes::new();
    taken.was_direct_only("p1", one.fingerprint());
    taken.begin(std::slice::from_ref(&one));
    taken.keep(|_, prefix| prefix != "p1");
    assert_eq!(
        taken.direct_only("p1"),
        None,
        "a Mac says the ids are another server's (E465)"
    );
}

#[test]
fn ids_stay_with_the_linux_server_of_an_earlier_run_and_with_the_first_of_two_that_answer_at_once() {
    let others = |server: &Server| {
        let server = server.fingerprint();
        move |mut holders: &mut dyn Iterator<Item = &Server>| {
            Iterator::all(&mut holders, |holder| holder.fingerprint() == server)
        }
    };
    let (one, two) = (server(1), server(2));
    let servers = [one.clone(), two.clone()];
    let mut routes = Routes::new();
    routes.was_direct_only("p", one.fingerprint());
    assert!(
        !routes.bind("p", &two, &servers, others(&two)),
        "the one that held them is only out of reach"
    );
    assert!(routes.bind("p", &one, &servers, others(&one)));

    assert!(routes.bind("q", &two, &servers, others(&two)));
    assert!(
        !routes.bind("q", &one, &servers, others(&one)),
        "the answer of the first is not noted yet"
    );
    routes.begin(std::slice::from_ref(&one));
    assert!(
        routes.bind("q", &one, std::slice::from_ref(&one), others(&one)),
        "a server that was forgotten holds nothing"
    );
}
