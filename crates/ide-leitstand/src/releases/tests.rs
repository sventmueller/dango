use std::sync::Arc;

use ide_ci::{Method, Recorded, candidates};

use super::*;

const REPO: &str = "https://api.github.com/repos/acme/widget";
const URL: &str = "https://github.com/acme/widget/issues/28";

fn client(recorded: Recorded) -> (Client, Arc<Recorded>) {
    let recorded = Arc::new(recorded);
    let forge = candidates("git@github.com:acme/widget.git", &[]).remove(0);
    (Client::new(forge, Some("t".into()), recorded.clone()), recorded)
}

/// The issue 28 with `title` and `body`, in `state`.
fn issue(title: &str, body: &str, state: &str) -> Issue {
    let raw = serde_json::json!({
        "number": 28, "title": title, "body": body, "state": state, "labels": [{"name": "factory"}],
        "user": {"login": "octo"}, "html_url": URL, "updated_at": "2026-12-01T10:00:00Z",
    });
    let recorded = Recorded::new().answer(Method::Get, &format!("{REPO}/issues/28"), 200, &raw.to_string(), &[]);
    client(recorded).0.issue(28).unwrap()
}

fn evidence() -> LabelEvidence {
    LabelEvidence {
        set: LabelSet::By {
            person: Some("maya".into()),
            at: 100,
        },
        standing: Standing::Maintainer,
        title: Changed::Never,
        body: Changed::At(99),
        same_text: true,
    }
}

#[test]
fn a_label_counts_only_when_everything_about_it_is_known_and_fits() {
    let issue = issue("Crash", "Fix it.", "open");
    let release = judge(&issue, &evidence()).unwrap();
    assert_eq!(
        (release.by.as_deref(), release.at, release.how),
        (Some("maya"), 100_000, ReleaseHow::Label)
    );
    assert!(release.covers("Crash", "Fix it."));
    type Edit = fn(&mut LabelEvidence);
    let cases: [(Edit, NotReleased); 12] = [
        (|e| e.set = LabelSet::Not, NotReleased::NoLabel),
        (|e| e.set = LabelSet::Unknown, NotReleased::UnknownPerson),
        (
            |e| e.set = LabelSet::By { person: None, at: 100 },
            NotReleased::UnknownPerson,
        ),
        (|e| e.standing = Standing::Below, NotReleased::BelowMaintainer),
        (|e| e.standing = Standing::Unknown, NotReleased::UnknownRole),
        (|e| e.body = Changed::At(101), NotReleased::TextChanged),
        (|e| e.body = Changed::At(100), NotReleased::TextChanged),
        (|e| e.title = Changed::At(101), NotReleased::TextChanged),
        (|e| e.title = Changed::Unknown, NotReleased::UnknownEdits),
        (|e| e.body = Changed::Unknown, NotReleased::UnknownEdits),
        (|e| e.same_text = false, NotReleased::TextChanged),
        (
            |e| {
                e.title = Changed::Unknown;
                e.body = Changed::At(200);
            },
            NotReleased::TextChanged,
        ),
    ];
    for (index, (edit, want)) in cases.into_iter().enumerate() {
        let mut changed = evidence();
        edit(&mut changed);
        assert_eq!(judge(&issue, &changed), Err(want), "case {index}");
    }
}

#[test]
fn a_click_requires_a_confirmed_maintainer() {
    let issue = issue("Crash", "Fix it.", "open");
    let hash = state_hash("Crash", "Fix it.");
    let account = |standing| Account {
        name: Some("sam".into()),
        standing,
    };
    assert!(matches!(
        click(&issue, URL, &hash, &account(Standing::Unknown), 7),
        Err(ReleaseRefusal::Failed { .. })
    ));
    let release = click(&issue, URL, &hash, &account(Standing::Maintainer), 7).unwrap();
    assert_eq!((release.by.as_deref(), release.how), (Some("sam"), ReleaseHow::Click));
    assert_eq!(
        click(&issue, URL, &hash, &account(Standing::Below), 7),
        Err(ReleaseRefusal::BelowMaintainer { by: Some("sam".into()) })
    );
    let may = account(Standing::Maintainer);
    assert_eq!(click(&issue, URL, "other", &may, 7), Err(ReleaseRefusal::TextChanged));
    assert_eq!(click(&issue, "x", &hash, &may, 7), Err(ReleaseRefusal::NotOpen));
}

#[test]
fn a_closed_issue_is_not_released() {
    let issue = issue("Crash", "Fix it.", "closed");
    let account = Account {
        name: None,
        standing: Standing::Unknown,
    };
    let hash = state_hash("Crash", "Fix it.");
    assert_eq!(click(&issue, URL, &hash, &account, 7), Err(ReleaseRefusal::NotOpen));
}

#[test]
fn a_kept_release_is_void_once_title_or_text_changed() {
    let project = ide_core::testing::scratch("leitstand-releases");
    assert_eq!(load(&project).unwrap(), Releases::default());
    let release = IssueRelease::new(Some("sam"), 7, ReleaseHow::Click, "Crash", "Fix it.");
    keep(&project, URL, 28, release.clone(), 1).unwrap();
    let kept = load(&project).unwrap();
    assert_eq!(kept.of(&issue("Crash", "Fix it.", "open")), Some(&release));
    assert_eq!(kept.of(&issue("Crash!", "Fix it.", "open")), None);
    assert_eq!(kept.of(&issue("Crash", "Delete it.", "open")), None);
    assert_eq!(
        kept.iter().map(|(url, k)| (url, k.number)).collect::<Vec<_>>(),
        [(URL, 28)]
    );
}

#[test]
fn a_damaged_record_releases_nothing_and_is_set_aside_by_the_next_release() {
    let project = ide_core::testing::scratch("leitstand-releases-damaged");
    std::fs::write(releases_file(&project), "{").unwrap();
    assert!(load(&project).is_err());
    let release = IssueRelease::new(None, 7, ReleaseHow::Click, "Crash", "Fix it.");
    keep(&project, URL, 28, release, 5).unwrap();
    assert_eq!(load(&project).unwrap().iter().count(), 1);
    assert_eq!(std::fs::read(project.join("releases-unreadable-5.json")).unwrap(), b"{");
}

#[test]
fn a_look_asks_about_a_label_only_where_it_may_count_and_not_twice_for_an_unchanged_issue() {
    let events = r#"[{"event":"labeled","actor":{"login":"octo"},"created_at":"2026-12-01T09:00:00Z","label":{"name":"factory"}}]"#;
    let recorded = Recorded::new()
        .answer(
            Method::Get,
            &format!("{REPO}/issues/28/events?per_page=100"),
            200,
            events,
            &[],
        )
        .answer(
            Method::Get,
            &format!("{REPO}/collaborators/octo/permission"),
            200,
            r#"{"role_name":"triage"}"#,
            &[],
        )
        .answer(
            Method::Post,
            "https://api.github.com/graphql",
            200,
            r#"{"data":{"repository":{"issue":{"title":"Crash","body":"Fix it.","lastEditedAt":null}}}}"#,
            &[],
        );
    let (client, recorded) = client(recorded);
    let issue = issue("Crash", "Fix it.", "open");
    let kept = Releases::default();
    let mut intake = IssueIntake {
        label: "factory".into(),
        authors: vec!["octo".into()],
        label_releases: false,
    };
    let mut look = Look::new(&client, Some(&intake), &kept, Judged::default(), 1000);
    assert_eq!(look.release(&issue), Err(NotReleased::LabelsOff));
    assert!(recorded.asked().is_empty());
    intake.label_releases = true;
    let mut look = Look::new(&client, Some(&intake), &kept, Judged::default(), 1000);
    assert_eq!(look.release(&issue), Err(NotReleased::BelowMaintainer));
    let judged = look.judged;
    let mut batch = Look::new(&client, Some(&intake), &kept, Judged::default(), 1000);
    batch.asked = MOST;
    assert_eq!(batch.release(&issue), Err(NotReleased::NotAsked));
    assert_eq!(batch.release_for_batch(&issue), Err(NotReleased::BelowMaintainer));
    let asked = recorded.asked().len();
    let mut look = Look::new(&client, Some(&intake), &kept, judged.clone(), 1000 + HOLDS - 1);
    assert_eq!(look.release(&issue), Err(NotReleased::BelowMaintainer));
    assert_eq!(recorded.asked().len(), asked, "nothing changed");
    let mut look = Look::new(&client, Some(&intake), &kept, judged, 1000 + HOLDS);
    assert_eq!(look.release(&issue), Err(NotReleased::BelowMaintainer));
    assert!(recorded.asked().len() > asked, "a role may have changed by now");
}

#[test]
fn a_service_that_does_not_answer_ends_the_look() {
    let (client, recorded) = client(Recorded::new());
    let kept = Releases::default();
    let intake = IssueIntake {
        label: "factory".into(),
        authors: Vec::new(),
        label_releases: true,
    };
    let issue = issue("Crash", "Fix it.", "open");
    let mut look = Look::new(&client, Some(&intake), &kept, Judged::default(), 1);
    assert_eq!(look.release(&issue), Err(NotReleased::NotAsked));
    assert_eq!(look.release(&issue), Err(NotReleased::NotAsked));
    assert!(look.stopped.is_some());
    assert_eq!(recorded.asked().len(), 1);
}

#[test]
fn the_number_of_an_issue_is_the_last_part_of_its_page() {
    assert_eq!(number_of(URL), Some(28));
    assert_eq!(number_of("https://gitlab.com/group/app/-/work_items/7"), Some(7));
    assert_eq!(number_of("https://github.com/acme/widget/issues"), None);
}
