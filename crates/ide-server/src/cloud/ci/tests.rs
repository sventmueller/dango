use std::path::Path;

use ide_companion::Device;
use ide_wire::HeldWorkspace;

use super::*;
use crate::cloud::snapshot::tests::identity;

#[test]
fn a_job_id_names_its_run_and_job() {
    assert_eq!(parse_job("12-34"), Some((12, 34)));
    assert_eq!(parse_job("12"), None);
    assert_eq!(parse_job("a-1"), None);
}

#[test]
fn ci_states_map_onto_what_the_iphone_shows() {
    assert_eq!(status(State::Failed), Status::Failed);
    assert_eq!(status(State::Running), Status::Running);
    assert_eq!(status(State::Manual), Status::Waiting);
    assert_eq!(status(State::Success), Status::Idle);
    assert_eq!(word(State::Failed), t("fehlgeschlagen"));
}

#[test]
fn a_skipped_run_or_job_reaches_the_iphone_as_skipped_rather_than_success() {
    assert_eq!(
        (status(State::Skipped), end(State::Skipped)),
        (Status::Idle, CiEnd::Skipped)
    );
    assert_eq!(end(State::Cancelled), CiEnd::Cancelled);
    assert_eq!(end(State::Neutral), CiEnd::Neutral);
    assert_eq!(end(State::Success), CiEnd::Success);
    let skipped = Job {
        id: 51,
        run: 5,
        name: "contract".into(),
        stage: None,
        state: State::Skipped,
        url: String::new(),
        started: None,
        finished: None,
        steps: Vec::new(),
    };
    let run = Run {
        id: 5,
        name: "Newest Claude CLI".into(),
        state: State::Skipped,
        url: String::new(),
        branch: Some("main".into()),
        sha: "d7a8b2f2a8c2".into(),
        event: None,
        number: 25,
        created: None,
        updated: None,
    };
    let view = run_view(&run, &[skipped]);
    assert_eq!(view.end, CiEnd::Skipped);
    assert_eq!(view.jobs[0].end, CiEnd::Skipped);
}

#[test]
fn an_untrusted_folder_does_not_talk_to_the_service() {
    let scratch = ide_core::testing::Scratch::new("server-ci-untrusted");
    let hub = Hub::new("9.9.9", |_| {});
    let held = HeldWorkspace {
        folder: scratch.path().to_path_buf(),
        name: "work".into(),
        trusted: false,
    };
    hub.tabs().hold("Mac", vec![held], Path::new("/"), false);
    let workspace = identity(Device::Linux).ids().workspace(scratch.path());
    let runs = Action::Fetch(Want::Ci { workspace });
    assert_eq!(
        carry_out(&hub, &identity(Device::Linux), &[], &runs),
        Some(refused(not_trusted()))
    );
}

#[test]
fn a_repository_without_a_remote_has_no_ci() {
    let scratch = ide_core::testing::Scratch::new("server-ci-no-remote");
    let work = scratch.path();
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .args(args)
            .current_dir(work)
            .output()
            .unwrap();
        assert!(done.status.success());
    };
    git(&["init", "-q", "-b", "main"]);
    let hub = Hub::new("9.9.9", |_| {});
    let held = HeldWorkspace {
        folder: work.to_path_buf(),
        name: "work".into(),
        trusted: true,
    };
    hub.tabs().hold("Mac", vec![held], Path::new("/"), false);
    let workspace = identity(Device::Linux).ids().workspace(work);
    let runs = Action::Fetch(Want::Ci { workspace });
    assert_eq!(
        carry_out(&hub, &identity(Device::Linux), &[], &runs),
        Some(refused(t("Das Repository hat kein Remote.")))
    );
    assert_eq!(summary(&hub, work), None);
}
