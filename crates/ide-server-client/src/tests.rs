use std::os::unix::net::UnixStream;

use ide_session::{Command, HandleCall, Prompt, Reply as SessionReply};

use super::*;

const WAIT: Duration = Duration::from_secs(10);

/// A client of a server that answers as `answer` says, and the calls that server hears.
fn served(answer: impl FnMut(&Call) -> Option<Reply> + Send + 'static) -> (Client, mpsc::Receiver<Call>) {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let heard = ide_wire::testing::scripted(theirs, answer).unwrap();
    (Client::over(ours, ClientKind::Mac, "1").unwrap(), heard)
}

fn is_sent(outcome: &SessionOutcome<SessionReply>) -> bool {
    matches!(outcome, SessionOutcome::Answered(SessionReply::Sent(Ok(turn))) if turn.get() == 3)
}

/// The names of the calls `heard` so far, as they cross.
fn names(heard: &mpsc::Receiver<Call>) -> Vec<&'static str> {
    (heard.try_iter())
        .map(|call| match call {
            Call::Session { once: None, .. } => "plain",
            Call::Session { .. } => "payload",
            Call::SessionHandle { once: Some(_), .. } => "handle",
            Call::StartSession { .. } => "start",
            Call::After(_) => "after",
            other => panic!("no such call is made: {other:?}"),
        })
        .collect()
}

fn sent() -> Option<Reply> {
    Content::of(&serde_json::json!({"turn": 3})).ok().map(Reply::Fields)
}

fn prompt(text: &str) -> Command {
    Command::Send(Prompt::new(text))
}

/// A server that still runs every call under an id until it was asked `asks` times.
fn running_for(asks: usize) -> impl FnMut(&Call) -> Option<Reply> + Send {
    let mut left = asks;
    move |_| {
        if left == 0 {
            return sent();
        }
        left -= 1;
        Some(Reply::Refused(Refusal::of(refusal::RUNNING)))
    }
}

#[test]
fn a_call_asked_after_again_carries_its_payload_once() {
    let (client, heard) = served(running_for(2));
    for ended in [false, false, true] {
        let outcome = client.command_once(7, "p-1", &prompt("hello"), WAIT);
        assert_eq!(outcome.is_open(), !ended, "{outcome:?}");
    }
    assert_eq!(names(&heard), ["payload", "after", "after"], "(E469)");
    let _ = client.command_once(7, "p-2", &prompt("another"), WAIT);
    assert_eq!(names(&heard), ["payload"], "another id is another call");
}

#[test]
fn a_call_the_server_never_heard_of_goes_out_whole_again() {
    let mut answers = [refusal::RUNNING, refusal::UNHEARD]
        .map(|code| Reply::Refused(Refusal::of(code)))
        .into_iter();
    let (client, heard) = served(move |_| answers.next().or_else(sent));
    assert!(client.command_once(7, "p", &prompt("x"), WAIT).is_open());
    assert!(is_sent(&client.command_once(7, "p", &prompt("x"), WAIT)));
    assert_eq!(names(&heard), ["payload", "after", "payload"]);
}

#[test]
fn a_large_call_asks_first_whether_an_earlier_connection_brought_it_over() {
    let large = prompt(&"x".repeat(80 * 1024));
    let (client, heard) = served(|_| sent());
    assert!(is_sent(&client.command_once(7, "p", &large, WAIT)));
    assert_eq!(names(&heard), ["after"], "it ran, so its pictures do not cross again");
}

#[test]
fn a_refusal_that_passes_leaves_the_call_open_and_the_next_ask_carries_it_again() {
    let mut answers = vec![Reply::Refused(Refusal::coded(refusal::NOT_WOKEN, "asleep"))].into_iter();
    let (client, heard) = served(move |_| answers.next().or_else(sent));
    let refused = client.command_once(7, "p", &prompt("x"), WAIT);
    assert!(matches!(refused, SessionOutcome::Busy(why) if why == "asleep"));
    assert!(is_sent(&client.command_once(7, "p", &prompt("x"), WAIT)));
    assert_eq!(names(&heard), ["payload", "payload"], "the server does not remember it");
}

#[test]
fn what_only_reads_is_asked_anew_and_never_asked_after() {
    let (client, heard) = served(|_| sent());
    for _ in 0..2 {
        let _ = client.command_once(7, "r", &Command::Thread, WAIT);
    }
    assert_eq!(names(&heard), ["plain", "plain"]);
}

#[test]
fn a_change_through_the_handle_is_asked_after_like_a_command() {
    let (client, heard) = served(running_for(1));
    let call = HandleCall::SetRemoteControl(true);
    assert!(client.handle_once(7, "h", &call, WAIT).is_open());
    let _ = client.handle_once(7, "h", &call, WAIT);
    assert_eq!(names(&heard), ["handle", "after"]);
}

#[test]
fn a_call_on_a_closed_connection_did_not_go_out() {
    let (client, heard) = served(|_| sent());
    client.link.transport.close();
    assert!(matches!(
        client.command_once(7, "p", &prompt("x"), WAIT),
        SessionOutcome::NotSent
    ));
    drop(client);
    assert!(heard.iter().next().is_none());
}

/// A client at the other end of a server's side of a stream, greeted with `welcome`, and that side.
fn greeted(welcome: Welcome) -> (Client, std::io::BufReader<UnixStream>) {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let mut reader = std::io::BufReader::new(theirs);
    let server = std::thread::spawn(move || {
        let Incoming::Call {
            id,
            call: Ok(Call::Hello(_)),
        } = next(&mut reader)
        else {
            panic!("the hello comes first");
        };
        tell(
            &reader,
            &Message::Reply {
                id,
                reply: Reply::Welcome(welcome),
            },
        );
        reader
    });
    let client = Client::over(ours, ClientKind::Mac, "1").unwrap();
    (client, server.join().unwrap())
}

fn next(reader: &mut std::io::BufReader<UnixStream>) -> Incoming {
    Incoming::read(&ide_process::framing::read(reader).unwrap().unwrap())
}

fn tell(server: &std::io::BufReader<UnixStream>, message: &Message) {
    std::io::Write::write_all(&mut server.get_ref(), &message.to_frame().unwrap()).unwrap();
}

fn welcome() -> Welcome {
    Welcome::new("i", "1", ide_wire::PROTOCOL, ide_wire::Capabilities::core())
}

#[test]
fn a_question_of_the_server_is_a_request_the_client_answers_under_its_id() {
    let (client, mut server) = greeted(welcome());
    let call = Call::addon("window", &serde_json::json!({"method": "ask"})).unwrap();
    let expected = call.expects();
    tell(&server, &Message::Call { id: 4, call });
    let (heard, questions) = mpsc::channel();
    client.on_question(move |question| heard.send(question).unwrap());
    let asked = questions.recv_timeout(WAIT).unwrap();
    assert_eq!(asked.addon, "window");
    client.answer(&asked, Content::of(&5).ok());
    let Incoming::Reply { id: 4, reply } = next(&mut server) else {
        panic!("the answer carries the question's id");
    };
    assert_eq!(reply.read(expected).unwrap(), Reply::Answer(Content::of(&5).ok()));

    tell(
        &server,
        &Message::Call {
            id: 5,
            call: Call::Ping,
        },
    );
    let Incoming::Reply { id: 5, reply } = next(&mut server) else {
        panic!("another call is refused");
    };
    assert!(matches!(reply.0, Err(why) if why.is(refusal::UNKNOWN)));
}

#[test]
fn what_cannot_be_read_costs_the_client_neither_the_connection_nor_the_next_answer() {
    let (client, mut server) = greeted(welcome());
    for garbage in [&b"no json"[..], b"[]", br#"{"jsonrpc":"2.0","method":"newer/thing"}"#] {
        let frame = ide_process::framing::frame(garbage);
        std::io::Write::write_all(&mut server.get_ref(), &frame).unwrap();
    }
    let pinged = std::thread::scope(|scope| {
        let pinged = scope.spawn(|| client.ping(WAIT));
        let Incoming::Call {
            id,
            call: Ok(Call::Ping),
        } = next(&mut server)
        else {
            panic!("the client goes on");
        };
        let instance = "i".to_owned();
        tell(
            &server,
            &Message::Reply {
                id,
                reply: Reply::Pong { instance },
            },
        );
        pinged.join().unwrap()
    });
    assert_eq!(pinged, Ok("i".to_owned()));
}

#[test]
fn a_server_that_takes_less_is_sent_no_more_than_that() {
    let mut small = welcome();
    small.limits.message_bytes = Some(2_000);
    let (client, _server) = greeted(small);
    let large = client.command_once(7, "r", &prompt(&"x".repeat(3_000)), Duration::from_millis(50));
    assert!(matches!(large, SessionOutcome::Refused(_)), "{large:?}");
}

#[test]
fn a_handshake_that_fails_leaves_neither_threads_nor_the_socket() {
    let refused = || Reply::Refused(Refusal::coded(refusal::NO_COMMON_PROTOCOL, "older"));
    let no_welcome = || Reply::Pong { instance: "i".into() };
    for reply in [refused(), no_welcome()] {
        let (ours, theirs) = UnixStream::pair().unwrap();
        theirs.set_read_timeout(Some(WAIT)).unwrap();
        let mut server = std::io::BufReader::new(theirs);
        let answering = std::thread::spawn(move || {
            let Incoming::Call { id, .. } = next(&mut server) else {
                panic!("the hello comes first");
            };
            tell(&server, &Message::Reply { id, reply });
            // The server keeps its side open, so only the client can end the connection.
            ide_process::framing::read(&mut server).expect("the end and no timeout")
        });
        assert!(Client::over(ours, ClientKind::Mac, "1").is_err());
        assert_eq!(answering.join().unwrap(), None);
    }
}

/// A question of the server at the other end of `server`, as `client` hears it.
fn question(client: &Client, server: &std::io::BufReader<UnixStream>) -> Question {
    let call = Call::addon("window", &serde_json::json!({"method": "ask"})).unwrap();
    tell(server, &Message::Call { id: 4, call });
    let (heard, questions) = mpsc::channel();
    client.on_question(move |question| drop(heard.send(question)));
    questions.recv_timeout(WAIT).unwrap()
}

#[test]
fn an_answer_the_queue_does_not_take_ends_the_connection() {
    let (client, server) = greeted(welcome());
    let asked = question(&client, &server);
    for _ in 0..100_000 {
        client.answer(&asked, Content::of("the server reads nothing").ok());
        if !client.is_open() {
            return;
        }
    }
    panic!("the server waits for an answer that was dropped (E473)");
}

#[test]
fn an_answer_above_the_servers_limit_is_refused_as_that() {
    let mut small = welcome();
    small.limits.message_bytes = Some(2_000);
    let (client, mut server) = greeted(small);
    let asked = question(&client, &server);
    client.answer(&asked, Content::of(&"x".repeat(3_000)).ok());
    let Incoming::Reply { id: 4, reply } = next(&mut server) else {
        panic!("the question is answered");
    };
    assert!(matches!(reply.0, Err(why) if why.is(refusal::TOO_LARGE)));
    assert!(client.is_open());
}
