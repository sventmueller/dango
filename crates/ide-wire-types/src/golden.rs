//! The goldens, the contract of the format on the wire (README.md § Goldens): every call, reply and event as this
//! build writes it, compared byte for byte with the file checked in for it, and that file read back as the value.

mod calls;
mod events;
mod replies;

use std::path::PathBuf;

use crate::{Incoming, Message, Refusal, Reply, refusal};

/// Set to `1`, the test writes the goldens anew instead of comparing with them.
const UPDATE: &str = "GOLDEN_UPDATE";

/// Samples of every variant of an enum, each with the name of its golden: the match over the patterns does not compile
/// without an entry for a new variant, and each sample must be of its entry's variant.
macro_rules! samples {
    ($ty:ty { $($name:literal: $pattern:pat => $sample:expr),+ $(,)? }) => {{
        fn variant(value: &$ty) {
            match value {
                $($pattern => {})+
            }
        }
        let mut samples: Vec<(&'static str, $ty)> = Vec::new();
        $({
            let sample: $ty = $sample;
            assert!(matches!(sample, $pattern), "the sample `{}` is of another variant", $name);
            samples.push(($name, sample));
        })+
        samples.iter().for_each(|(_, sample)| variant(sample));
        samples
    }};
}
pub(crate) use samples;

/// The goldens of one kind of message, in `tests/golden/<kind>` of the crate.
pub(crate) struct Goldens {
    folder: PathBuf,
    update: bool,
    seen: Vec<String>,
    failures: Vec<String>,
}

impl Goldens {
    pub(crate) fn new(kind: &str) -> Goldens {
        Goldens {
            folder: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("tests/golden")
                .join(kind),
            update: std::env::var(UPDATE).is_ok_and(|update| update == "1"),
            seen: Vec::new(),
            failures: Vec::new(),
        }
    }

    /// Compares `written` with the golden `name`, or writes it there in the update mode; what to read back: the golden
    /// where there is one, else `written`.
    pub(crate) fn check(&mut self, name: &str, written: &[u8]) -> Vec<u8> {
        self.seen.push(name.to_owned());
        let path = self.folder.join(format!("{name}.json"));
        let mut file = written.to_vec();
        file.push(b'\n');
        let golden = std::fs::read(&path).ok();
        if self.update {
            if golden.as_deref() != Some(&file[..]) {
                let wrote = std::fs::create_dir_all(&self.folder).and_then(|()| std::fs::write(&path, &file));
                wrote.unwrap_or_else(|error| panic!("{} cannot be written: {error}", path.display()));
            }
            return written.to_vec();
        }
        let Some(mut golden) = golden else {
            self.fail(name, format!("has no golden at {}", path.display()));
            return written.to_vec();
        };
        if golden != file {
            let (was, is) = (String::from_utf8_lossy(&golden), String::from_utf8_lossy(written));
            self.fail(
                name,
                format!(
                    "differs from {}\n  golden:  {}\n  written: {is}",
                    path.display(),
                    was.trim_end()
                ),
            );
        }
        if golden.last() == Some(&b'\n') {
            golden.pop();
        }
        golden
    }

    pub(crate) fn fail(&mut self, name: &str, why: impl std::fmt::Display) {
        self.failures.push(format!("`{name}` {why}"));
    }

    /// Fails with everything that differed, also with goldens no sample has any more.
    pub(crate) fn finish(mut self) {
        let files = std::fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut stale: Vec<String> = (files.map(|file| file.path()))
            .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
            .filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
            .filter(|name| !self.seen.contains(name))
            .collect();
        stale.sort();
        for name in stale {
            self.fail(
                &name,
                "has a golden but no sample: a variant that went away breaks older peers",
            );
        }
        assert!(
            self.failures.is_empty(),
            "the wire format changed in {}:\n{}\n\nA change of the format needs a protocol decision (docs/phase-32.md, \
             E481, E488): peers from protocol 6 on read each other both ways. Where it is decided, write the goldens \
             anew with `{UPDATE}=1 cargo test -p ide-wire-types golden` and review their diff.",
            self.folder.display(),
            self.failures.join("\n")
        );
    }
}

/// `message` written, `None` where it never travels.
fn written(message: &Message) -> Option<Vec<u8>> {
    message.to_body().ok()
}

#[test]
fn every_call_keeps_its_form_on_the_wire() {
    let mut goldens = Goldens::new("call");
    for (name, call) in calls::samples().into_iter().chain(calls::optional()) {
        let message = Message::Call {
            id: 7,
            call: call.clone(),
        };
        let sent = calls::NEVER_SENT.contains(&name);
        let Some(body) = written(&message) else {
            if !sent {
                goldens.fail(name, "cannot be written");
            }
            continue;
        };
        if sent {
            goldens.fail(name, "is written, though it never travels");
        }
        let golden = goldens.check(name, &body);
        match Incoming::read(&golden) {
            // A call on a session reads as the params of its method, which it is written as again.
            Incoming::Call { id: 7, call: Ok(read) } if call.verb().is_some() => {
                if written(&Message::Call { id: 7, call: read }).as_ref() != Some(&golden) {
                    goldens.fail(name, "is written otherwise once read");
                }
            }
            Incoming::Call { id: 7, call: Ok(read) } if read == call => {}
            other => goldens.fail(name, format!("reads as {other:?}")),
        }
    }
    goldens.finish();
}

#[test]
fn every_reply_keeps_its_form_on_the_wire() {
    let mut goldens = Goldens::new("reply");
    for (name, reply) in replies::samples() {
        let call = replies::asked(&reply);
        let Some(body) = written(&Message::Reply {
            id: 9,
            reply: reply.clone(),
        }) else {
            goldens.fail(name, "cannot be written");
            continue;
        };
        let golden = goldens.check(name, &body);
        let Incoming::Reply { id: 9, reply: answered } = Incoming::read(&golden) else {
            goldens.fail(name, "reads as no reply");
            continue;
        };
        let read = match (answered.read(call.expects()), call.verb()) {
            (Ok(read), Some(verb)) => verb.told(read),
            (read, _) => read,
        };
        if read.as_ref().ok() != Some(&reply) {
            goldens.fail(name, format!("reads as {read:?}"));
        }
    }
    goldens.finish();
}

#[test]
fn every_reply_keeps_its_form_on_the_servers_disk() {
    let mut goldens = Goldens::new("kept");
    for (name, reply) in replies::samples() {
        let kept = !replies::NEVER_KEPT.contains(&name);
        let Ok(json) = serde_json::to_vec(&reply) else {
            if kept {
                goldens.fail(name, "cannot be kept");
            }
            continue;
        };
        if !kept {
            goldens.fail(name, "is kept, though it never is");
        }
        let golden = goldens.check(name, &json);
        let read = serde_json::from_slice::<Reply>(&golden).map_err(|error| error.to_string());
        if read.as_ref().ok() != Some(&reply) {
            goldens.fail(name, format!("reads as {read:?}"));
        }
    }
    goldens.finish();
}

#[test]
fn every_event_keeps_its_form_on_the_wire() {
    let mut goldens = Goldens::new("event");
    for (name, event) in events::samples() {
        let sent = events::NEVER_SENT.contains(&name);
        let Some(body) = written(&Message::Event(event.clone())) else {
            if !sent {
                goldens.fail(name, "cannot be written");
            }
            continue;
        };
        if sent {
            goldens.fail(name, "is written, though it never travels");
        }
        let golden = goldens.check(name, &body);
        match Incoming::read(&golden) {
            Incoming::Event(read) if read == event => {}
            other => goldens.fail(name, format!("reads as {other:?}")),
        }
    }
    goldens.finish();
}

#[test]
fn the_refusal_of_a_frame_keeps_its_form_on_the_wire() {
    let mut goldens = Goldens::new("refused");
    let refusal = Refusal::coded(refusal::INVALID, "a frame holds one message").with("frame", 3);
    match written(&Message::Refused(refusal.clone())) {
        Some(body) => {
            let golden = goldens.check("invalid", &body);
            match Incoming::read(&golden) {
                Incoming::Refused(read) if read == refusal => {}
                other => goldens.fail("invalid", format!("reads as {other:?}")),
            }
        }
        None => goldens.fail("invalid", "cannot be written"),
    }
    goldens.finish();
}
