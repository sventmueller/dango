//! A fault says after the log what the error it was made of says, in the language of the moment, and what the log
//! keeps is not translated.

use std::path::PathBuf;

use super::*;

/// `fault` as the log gives it back.
fn logged(fault: &Fault) -> Fault {
    serde_json::from_str(&serde_json::to_string(fault).unwrap()).unwrap()
}

#[test]
fn every_error_of_git_says_the_same_after_the_log() {
    use ide_git::Error;
    let output = || "details\n".to_string();
    let (path, name) = (PathBuf::from("src/a.rs"), "topic".to_string());
    let many = |count: usize| (0..count).map(|n| PathBuf::from(format!("{n}.rs"))).collect::<Vec<_>>();
    let mut errors = vec![
        Error::GitMissing,
        Error::NotARepository { path: path.clone() },
        Error::BareRepository { path: path.clone() },
        Error::UnsafeRepository {
            path: path.clone(),
            output: output(),
        },
        Error::AuthFailed { output: output() },
        Error::NoCredentialsThere { output: output() },
        Error::Network { output: output() },
        Error::NothingToCommit,
        Error::EmptyMessage,
        Error::HookFailed {
            hook: "pre-commit".into(),
            output: output(),
        },
        Error::NotFastForward { output: output() },
        Error::NoUpstream { output: output() },
        Error::PushRejected {
            refs: Vec::new(),
            output: output(),
        },
        Error::OffBranch { branch: name.clone() },
        Error::NotMerged {
            branch: name.clone(),
            output: output(),
        },
        Error::PatchDoesNotApply { output: output() },
        Error::Binary { path: path.clone() },
        Error::Untracked { paths: many(1) },
        Error::InvalidName { name },
        Error::OutsideFolder { path },
        Error::StashMoved,
        Error::Cancelled,
        Error::TimedOut,
        Error::OutputTooLarge,
        Error::Failed {
            command: "git commit".into(),
            code: Some(128),
            output: output(),
        },
        Error::Unexpected { what: "a line".into() },
        Error::UncheckedConfig {
            path: "config".into(),
            why: "too large",
        },
        Error::Io(io::Error::from(io::ErrorKind::PermissionDenied)),
    ];
    for count in [0, 1, 3, 4, 9] {
        errors.push(Error::LocalChanges {
            paths: many(count),
            output: output(),
        });
    }
    for error in errors {
        let fault = logged(&of_git(&error));
        assert_eq!(words(&fault), error.explain(), "{error:?}");
        assert_eq!(fault.detail(), error.to_string(), "the log keeps git's own words");
    }
}

#[test]
fn conflicts_are_counted_after_the_log() {
    for count in [1, 2, 12] {
        let error = ide_git::Error::Conflicts {
            paths: (0..count).map(|n| PathBuf::from(format!("{n}.rs"))).collect(),
            output: String::new(),
        };
        assert_eq!(words(&logged(&of_git(&error))), error.explain(), "{count}");
    }
}

#[test]
fn a_held_lock_and_a_timeout_go_away_by_themselves_and_a_refused_sign_in_does_not() {
    let failed = |output: &str| ide_git::Error::Failed {
        command: "git commit".into(),
        code: Some(128),
        output: output.into(),
    };
    let held = failed("fatal: Unable to create '/w/.git/index.lock': File exists.\n\nAnother git process seems to be");
    assert!(of_git(&held).transient());
    assert!(of_git(&ide_git::Error::TimedOut).transient());
    assert_eq!(of_git(&failed("fatal: bad object")).kind(), Some(FaultKind::Permanent));
    let denied = failed("fatal: Unable to create '/w/.git/index.lock': Permission denied");
    assert!(!of_git(&denied).transient());
    let refused = ide_git::Error::AuthFailed { output: String::new() };
    assert_eq!(of_git(&refused).kind(), Some(FaultKind::NeedsUser));
}

#[test]
fn every_file_error_says_the_same_after_the_log() {
    let raw = io::Error::from_raw_os_error(19);
    for error in IO_KINDS.iter().map(|(kind, _)| io::Error::from(*kind)).chain([raw]) {
        assert_eq!(words(&logged(&of_io(&error))), error.explain(), "{error:?}");
    }
}

#[test]
fn every_refusal_of_the_service_is_said_in_the_ci_panels_words() {
    use ide_ci::Error;
    let host = || "a.example".to_string();
    let scope = |scope: &str| Error::MissingScope {
        host: host(),
        scope: scope.into(),
    };
    let message = "bad gateway".to_string();
    let said = [
        (
            Error::Unauthorized { host: host() },
            "a.example nimmt den Token nicht an.",
        ),
        (
            Error::Forbidden {
                message: "read-only".into(),
            },
            "Der Token darf das nicht: read-only",
        ),
        (scope("api"), "Dem Token von a.example fehlt das Recht „api“."),
        (
            scope(""),
            "Dem Token von a.example fehlen Schreibrechte: bei GitHub für Pull Requests und Issues, bei GitLab der Bereich „api“.",
        ),
        (
            Error::NotFound { what: "run".into() },
            "Das Repository gibt es dort nicht, oder der Token sieht es nicht.",
        ),
        (
            Error::RateLimited { until: Some(7) },
            "Zu viele Anfragen; versuch es gleich noch einmal.",
        ),
        (
            Error::Http { status: 502, message },
            "Der Dienst meldet 502: bad gateway",
        ),
        (
            Error::Network("refused".into()),
            "Der Dienst ist nicht erreichbar: refused",
        ),
        (Error::Decode("no json".into()), "Unerwartete Antwort: no json"),
        (
            Error::Git("no HEAD".into()),
            "Git konnte das Repository nicht lesen. no HEAD",
        ),
    ];
    for (error, sentence) in said {
        let fault = logged(&of_ci(&error));
        assert_eq!(words(&fault), sentence, "{error:?}");
        assert_eq!(fault.detail(), error.to_string());
    }
}

#[test]
fn what_stops_a_step_reads_back_with_the_fault_it_comes_from() {
    let of = || Box::new(of_io(&io::Error::from(io::ErrorKind::NotFound)));
    let all = [
        Stopped::Lost,
        Stopped::NoRefsBefore,
        Stopped::NoBranch("main".into()),
        Stopped::BranchTaken("order/o-1".into()),
        Stopped::OtherCommit,
        Stopped::NoWorktree,
        Stopped::NoBase,
        Stopped::NotFrozen,
        Stopped::UnexpectedResult,
        Stopped::NotACommit,
        Stopped::BranchMoved,
        Stopped::Untrusted,
        Stopped::NoLogin,
        Stopped::OutgoingScan(of()),
        Stopped::DayAccount(of()),
        Stopped::Template {
            place: "build.md".into(),
            of: of(),
        },
    ];
    for stopped in all {
        let fault = logged(&stopped.clone().fault());
        assert_eq!(Stopped::read(&fault), Some(stopped.clone()));
        assert_eq!(words(&fault), stopped.words());
        assert_ne!(words(&fault), fault.detail(), "{stopped:?} has a sentence");
    }
}

#[test]
fn an_old_entry_and_the_code_of_a_newer_build_show_their_detail() {
    assert_eq!(
        words(&Fault::said("Git ist fehlgeschlagen.")),
        "Git ist fehlgeschlagen."
    );
    let newer = Fault::new(FaultKind::Permanent, "git.of_the_future", "a new fault");
    assert_eq!(words(&newer), "a new fault");
    let short = Fault::new(FaultKind::Permanent, "ci.http", "HTTP 500: x");
    assert_eq!(words(&short), "HTTP 500: x", "a code without its arguments");
}
