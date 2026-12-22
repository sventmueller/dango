//! The goldens of what crosses to the server as JSON (docs/phase-22.md, E291): the commands and calls on a session, its
//! answers and its control events, each compared byte for byte with the file checked in for it and read back, since
//! `ide-wire` carries them as they are serialised here (crates/ide-wire/README.md § Goldens).

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Samples of every variant of an enum, each with the name of its golden: the match over the patterns does not compile
/// without an entry for a new variant, and each sample must be of its entry's variant. The patterns after `elsewhere`
/// are variants that have no golden here, each for the reason its comment gives.
macro_rules! samples {
    ($ty:ty {
        $($(#[$meta:meta])* $name:literal: $pattern:pat => $sample:expr),+ $(,)?
    } $(elsewhere { $($(#[$other_meta:meta])* $other:pat),+ $(,)? })?) => {{
        fn variant(value: &$ty) {
            match value {
                $($(#[$meta])* $pattern => {})+
                $($($(#[$other_meta])* $other => {})+)?
            }
        }
        let mut samples: Vec<(&'static str, $ty)> = Vec::new();
        $(
            $(#[$meta])*
            samples.push({
                let sample: $ty = $sample;
                assert!(matches!(sample, $pattern), "the sample `{}` is of another variant", $name);
                ($name, sample)
            });
        )+
        samples.iter().for_each(|(_, sample)| variant(sample));
        samples
    }};
}

mod golden {
    pub(crate) mod handle;
    pub(crate) mod manage;
    pub(crate) mod session;
    pub(crate) mod values;
}

use golden::{handle, manage, session, values};

/// Set to `1`, the tests write the goldens anew instead of comparing with them.
const UPDATE: &str = "GOLDEN_UPDATE";

/// Whether this build has a feature whose goldens carry its name behind a `+`, in which case the goldens of the build
/// without it are not this build's.
const FEATURED: bool = cfg!(any(feature = "checkpoints", feature = "own-agent", feature = "orders"));

/// Compares every sample with its golden in `tests/golden/<kind>`, or writes the goldens anew in the update mode, and
/// reads each golden back; `never` names the samples that never travel, which cannot be written.
fn check<T: Serialize + DeserializeOwned>(kind: &str, samples: Vec<(&'static str, T)>, never: &[&str]) {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(kind);
    let update = std::env::var(UPDATE).is_ok_and(|update| update == "1");
    let mut failures = Vec::new();
    let mut seen = Vec::new();
    for (name, sample) in samples {
        seen.push(name.to_owned());
        let travels = !never.contains(&name);
        let written = match serde_json::to_vec(&sample) {
            Ok(_) if !travels => {
                failures.push(format!("`{name}` is written, though it never travels"));
                continue;
            }
            Ok(written) => written,
            Err(_) if !travels => continue,
            Err(error) => {
                failures.push(format!("`{name}` cannot be written: {error}"));
                continue;
            }
        };
        let path = folder.join(format!("{name}.json"));
        let mut file = written.clone();
        file.push(b'\n');
        let golden = std::fs::read(&path).ok();
        if update {
            if golden.as_deref() != Some(&file[..]) {
                let wrote = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, &file));
                wrote.unwrap_or_else(|error| panic!("{} cannot be written: {error}", path.display()));
            }
            continue;
        }
        let Some(mut golden) = golden else {
            failures.push(format!("`{name}` has no golden at {}", path.display()));
            continue;
        };
        if golden != file {
            let (was, is) = (String::from_utf8_lossy(&golden), String::from_utf8_lossy(&written));
            let was = was.trim_end();
            failures.push(format!(
                "`{name}` differs from {}\n  golden:  {was}\n  written: {is}",
                path.display()
            ));
        }
        if golden.last() == Some(&b'\n') {
            golden.pop();
        }
        let again = serde_json::from_slice::<T>(&golden).and_then(|read| serde_json::to_vec(&read));
        match again {
            Ok(again) if again == golden => {}
            Ok(again) => failures.push(format!(
                "`{name}` is written otherwise once read: {}",
                String::from_utf8_lossy(&again)
            )),
            Err(error) => failures.push(format!("`{name}` cannot be read back: {error}")),
        }
    }
    failures.extend(stale(&folder, &seen));
    assert!(
        failures.is_empty(),
        "the format of what crosses to the server changed in {}:\n{}\n\nA change of the format needs a protocol \
         decision (docs/phase-32.md, E481, E488): peers from protocol 6 on read each other both ways. Where it is \
         decided, write the goldens anew with `{UPDATE}=1 cargo test -p ide-session --test golden`, and once more with \
         `--features orders,own-agent`, and review their diff.",
        folder.display(),
        failures.join("\n")
    );
}

/// The goldens in `folder` that no sample of this build has any more.
fn stale(folder: &std::path::Path, seen: &[String]) -> Vec<String> {
    if FEATURED {
        return Vec::new();
    }
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut stale: Vec<String> = (files.map(|file| file.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
        .filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
        .filter(|name| !name.contains('+') && !seen.contains(name))
        .collect();
    stale.sort();
    (stale.into_iter())
        .map(|name| format!("`{name}` has a golden but no sample: a variant that went away breaks older peers"))
        .collect()
}

#[test]
fn every_command_keeps_its_form() {
    check("command", session::commands(), &session::COMMANDS_NEVER_SENT);
}

#[test]
fn every_reply_to_a_command_keeps_its_form() {
    check("reply", session::replies(), &session::REPLIES_NEVER_SENT);
}

#[test]
fn every_control_event_keeps_its_form() {
    check("signal", session::signals(), &[]);
}

#[test]
fn every_launch_keeps_its_form() {
    check("launch", session::launches(), &[]);
}

#[test]
fn every_call_on_a_handle_keeps_its_form() {
    check("handle_call", handle::calls(), &[]);
}

#[test]
fn every_reply_of_a_handle_keeps_its_form() {
    check("handle_reply", handle::replies(), &[]);
}

#[test]
fn every_action_keeps_its_form() {
    check("act_call", handle::actions(), &[]);
}

#[test]
fn every_call_of_the_management_keeps_its_form() {
    check("manage_call", manage::calls(), &[]);
}

#[test]
fn every_reply_of_the_management_keeps_its_form() {
    check("manage_reply", manage::replies(), &[]);
}

#[test]
fn every_value_inside_them_keeps_its_form() {
    check("permission_reply", values::permission_replies(), &[]);
    check("delivery", values::deliveries(), &[]);
    check("send_error", values::send_errors(), &[]);
    check("answer_error", values::answer_errors(), &[]);
    check("remote_control", values::remote_controls(), &[]);
    check("outcome", values::outcomes(), &[]);
    check("review_target", values::review_targets(), &[]);
    check("plugin_step", values::plugin_steps(), &[]);
}

#[cfg(feature = "own-agent")]
#[test]
fn every_command_of_the_own_agent_keeps_its_form() {
    check("own_command", session::own_commands(), &[]);
}
