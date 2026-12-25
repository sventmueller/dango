//! The link against services that misbehave: a thread speaks for them, and a sleeping process stands for theirs.

use std::process::Command;

use super::*;

/// A service that does not listen when it is asked to end.
struct Deaf;

impl Control for Deaf {
    fn end(&self) {}
}

fn sleeper() -> u32 {
    let mut child = Command::new("/bin/sleep").arg("60").spawn().unwrap();
    let pid = child.id();
    std::thread::spawn(move || child.wait().unwrap());
    pid
}

/// A service whose thread greets the app and then does `serve`.
fn service(serve: impl FnOnce(UnixStream) + Send + 'static) -> Started {
    let (stream, mut theirs) = UnixStream::pair().unwrap();
    std::thread::spawn(move || {
        Frame::<ToService>::read(&mut theirs).unwrap();
        Frame::new(ToApp::Hello { version: VERSION })
            .write(&mut theirs)
            .unwrap();
        serve(theirs);
    });
    Started {
        stream,
        pid: sleeper(),
        control: Box::new(Deaf),
    }
}

fn next(stream: &mut UnixStream) -> Option<ToService> {
    Frame::<ToService>::read(stream).ok().flatten().map(|frame| frame.head)
}

fn ask(link: &Link) -> Result<(Done, Vec<u8>), Error> {
    link.call(Call::Close { document: 1 }, Vec::new(), &mut |_, _| {
        (HostAnswer::Done, Vec::new())
    })
}

/// Whether the process that stands for the service was ended.
fn is_killed(link: &Link) -> bool {
    is_gone(link.pid)
}

fn is_gone(pid: u32) -> bool {
    let until = Instant::now() + Duration::from_secs(5);
    while system::exists(pid) && Instant::now() < until {
        std::thread::yield_now();
    }
    !system::exists(pid)
}

fn tight() -> Bounds {
    Bounds {
        longest: Duration::from_millis(50),
        ..Bounds::default()
    }
}

#[test]
fn an_extension_asks_and_goes_on_with_the_answer() {
    let started = service(|mut stream| {
        let Some(ToService::Call { id, .. }) = next(&mut stream) else {
            return;
        };
        let wanted = HostCall::Node;
        Frame::new(ToApp::Ask {
            ask: 7,
            call: id,
            wanted,
        })
        .write(&mut stream)
        .unwrap();
        let answered = next(&mut stream);
        let is_answer = matches!(
            answered,
            Some(ToService::Answer {
                ask: 7,
                answer: HostAnswer::Done
            })
        );
        let outcome = if is_answer {
            Ok(Done::Nothing)
        } else {
            Err(Failure::Unknown)
        };
        Frame::new(ToApp::Done { id, outcome }).write(&mut stream).unwrap();
        next(&mut stream);
    });
    let link = Link::new(started, 1, Bounds::default()).unwrap();
    assert!(matches!(ask(&link), Ok((Done::Nothing, _))));
    link.end(Ended::Stopped);
    assert!(is_killed(&link));
}

#[test]
fn waiting_for_the_user_does_not_count_as_the_extensions_time() {
    let start = Instant::now();
    let after = |millis| start + Duration::from_millis(millis);
    let mut running = Running {
        events: channel().0,
        limit: Duration::from_millis(50),
        used: Duration::ZERO,
        since: Some(start),
        grammar: None,
    };
    assert!(running.pause(after(40)));
    assert!(!running.pause(after(41)), "one question at a time");
    assert!(!running.is_late(after(60_000)), "the user takes a minute");
    running.since = Some(after(60_000));
    assert!(!running.is_late(after(60_500)));
    assert!(running.is_late(after(60_600)), "but its own time goes on from there");
}

#[test]
fn a_service_that_never_answers_is_ended() {
    let started = service(|mut stream| while next(&mut stream).is_some() {});
    let link = Link::new(started, 1, tight()).unwrap();
    let done = link.colour(5, Call::Close { document: 1 }, Vec::new());
    assert!(matches!(done, Err(Error::Service(ServiceError::TooSlow))), "{done:?}");
    assert_eq!(link.culprit(), Some(5), "the grammar at work is known");
    assert!(is_killed(&link));
    assert!(matches!(ask(&link), Err(Error::Service(ServiceError::TooSlow))));
}

#[test]
fn a_service_over_its_memory_is_ended() {
    let started = service(|mut stream| while next(&mut stream).is_some() {});
    let bounds = Bounds {
        service_memory: 1,
        ..Bounds::default()
    };
    let link = Link::new(started, 1, bounds).unwrap();
    let done = ask(&link);
    assert!(
        matches!(done, Err(Error::Service(ServiceError::TooMuchMemory))),
        "{done:?}"
    );
    assert!(is_killed(&link));
}

#[test]
fn a_service_without_work_ends_and_a_crash_in_a_call_is_an_answer() {
    let started = service(|mut stream| while next(&mut stream).is_some() {});
    let bounds = Bounds {
        idle: Duration::from_millis(20),
        ..Bounds::default()
    };
    let link = Link::new(started, 1, bounds).unwrap();
    assert!(is_killed(&link));
    assert!(matches!(ask(&link), Err(Error::Stopped)));

    let started = service(|mut stream| drop(next(&mut stream)));
    let link = Link::new(started, 2, Bounds::default()).unwrap();
    assert!(matches!(ask(&link), Err(Error::Service(ServiceError::Crashed))));
}

#[test]
fn oversized_and_unknown_messages_end_the_service_and_not_the_app() {
    let too_long = u32::MAX.to_le_bytes().repeat(2);
    let unknown = [&4u32.to_le_bytes()[..], &0u32.to_le_bytes(), b"what"].concat();
    let stranger = {
        let mut bytes = Vec::new();
        let wanted = HostCall::Node;
        let ask = ToApp::Ask {
            ask: 1,
            call: 99,
            wanted,
        };
        Frame::new(ask).write(&mut bytes).unwrap();
        bytes
    };
    for bytes in [too_long, unknown, stranger] {
        let started = service(move |mut stream| {
            use std::io::Write;
            next(&mut stream);
            stream.write_all(&bytes).unwrap();
            while next(&mut stream).is_some() {}
        });
        let link = Link::new(started, 1, Bounds::default()).unwrap();
        let done = ask(&link);
        assert!(matches!(done, Err(Error::Service(ServiceError::Crashed))), "{done:?}");
        assert!(is_killed(&link));
    }
}

#[test]
fn a_service_of_another_version_is_not_used() {
    let (stream, mut theirs) = UnixStream::pair().unwrap();
    let hello = ToApp::Hello { version: VERSION + 1 };
    Frame::new(hello).write(&mut theirs).unwrap();
    let started = Started {
        stream,
        pid: sleeper(),
        control: Box::new(Deaf),
    };
    let link = Link::new(started, 1, Bounds::default());
    assert!(matches!(link, Err(Error::Service(ServiceError::Start(_)))));
}

#[test]
fn a_service_that_does_not_greet_in_time_is_killed() {
    let (stream, _theirs) = UnixStream::pair().unwrap();
    let pid = sleeper();
    let started = Started {
        stream,
        pid,
        control: Box::new(Deaf),
    };
    let bounds = Bounds {
        greeting: Duration::from_millis(20),
        ..Bounds::default()
    };
    assert!(matches!(
        Link::new(started, 1, bounds),
        Err(Error::Service(ServiceError::Start(_)))
    ));
    assert!(is_gone(pid));
}
