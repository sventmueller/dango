//! Who set an issue's label last, what they may do, and what changed since (E600), answered from recordings made after
//! GitHub's and GitLab's published descriptions.

#![expect(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use std::sync::Arc;

use ide_ci::{
    Account, Changed, Client, Error, HostRule, Issue, LabelEvidence, LabelSet, Method, Recorded, Standing, candidates,
    seconds,
};

const GITHUB: &str = "https://api.github.com/repos/acme/widget";
const GITLAB: &str = "https://gitlab.com/api/v4/projects/group%2Fapp";
const HUB_ISSUE: &str = r#"{"number":28,"title":"Crash","body":"Fix it.\r\nSoon.","state":"open",
    "labels":[{"name":"Factory"}],"user":{"login":"octo"},"html_url":"https://github.com/acme/widget/issues/28"}"#;
const LAB_ISSUE: &str = r#"{"iid":7,"title":"Crash","description":"Fix it.","state":"opened","labels":["factory"],
    "author":{"username":"ops"},"web_url":"https://gitlab.com/group/app/-/issues/7"}"#;

fn client(remote: &str, recorded: Recorded) -> (Client, Arc<Recorded>) {
    let recorded = Arc::new(recorded);
    let rules = [HostRule::parse("git.example.com=gitea").unwrap()];
    let forge = candidates(remote, &rules).remove(0);
    (Client::new(forge, Some("t".into()), recorded.clone()), recorded)
}

fn time(text: &str) -> i64 {
    seconds(text).unwrap()
}

fn hub_events(events: &str) -> Recorded {
    Recorded::new()
        .answer(Method::Get, &format!("{GITHUB}/issues/28"), 200, HUB_ISSUE, &[])
        .answer(
            Method::Get,
            &format!("{GITHUB}/issues/28/events?per_page=100"),
            200,
            events,
            &[],
        )
}

fn hub_role(recorded: Recorded, status: u16, answer: &str) -> Recorded {
    let url = format!("{GITHUB}/collaborators/maya/permission");
    recorded.answer(Method::Get, &url, status, answer, &[])
}

fn hub_text(recorded: Recorded, title: &str, edited: &str) -> Recorded {
    let answer = format!(
        r#"{{"data":{{"repository":{{"issue":{{"title":"{title}","body":"Fix it.\nSoon.","lastEditedAt":{edited}}}}}}}}}"#
    );
    recorded.answer(Method::Post, "https://api.github.com/graphql", 200, &answer, &[])
}

fn hub(recorded: Recorded) -> LabelEvidence {
    let (client, _) = client("git@github.com:acme/widget.git", recorded);
    let issue: Issue = client.issue(28).unwrap();
    assert!(issue.is_open());
    client.label_evidence(&issue, "factory").unwrap()
}

const SET: &str = r#"[
  {"event":"renamed","actor":{"login":"octo"},"created_at":"2026-12-01T08:00:00Z","rename":{"from":"a","to":"b"}},
  {"event":"labeled","actor":{"login":"octo"},"created_at":"2026-12-01T09:00:00Z","label":{"name":"factory"}},
  {"event":"unlabeled","actor":{"login":"octo"},"created_at":"2026-12-01T09:30:00Z","label":{"name":"factory"}},
  {"event":"labeled","actor":{"login":"maya"},"created_at":"2026-12-01T10:00:00Z","label":{"name":"factory"}},
  {"event":"labeled","actor":{"login":"octo"},"created_at":"2026-12-01T11:00:00Z","label":{"name":"bug"}},
  {"event":"closed","actor":null,"created_at":"2026-12-01T12:00:00Z"}
]"#;

#[test]
fn github_names_who_set_the_label_last_and_what_changed() {
    let recorded = hub_role(hub_events(SET), 200, r#"{"permission":"write","role_name":"maintain"}"#);
    let got = hub(hub_text(recorded, "Crash", "\"2026-12-01T08:30:00Z\""));
    assert_eq!(
        got,
        LabelEvidence {
            set: LabelSet::By {
                person: Some("maya".into()),
                at: time("2026-12-01T10:00:00Z"),
            },
            standing: Standing::Maintainer,
            title: Changed::At(time("2026-12-01T08:00:00Z")),
            body: Changed::At(time("2026-12-01T08:30:00Z")),
            same_text: true,
        }
    );
}

#[test]
fn github_roles_below_maintainer_and_untold_ones_are_told_apart() {
    for (status, answer, want) in [
        (200, r#"{"role_name":"admin"}"#, Standing::Maintainer),
        (200, r#"{"role_name":"write"}"#, Standing::Below),
        (
            200,
            r#"{"role_name":"release crew","user":{"login":"maya","permissions":{"push":true,"maintain":true}}}"#,
            Standing::Maintainer,
        ),
        (200, r#"{"role_name":"release crew"}"#, Standing::Unknown),
        (403, r#"{"message":"Must have push access"}"#, Standing::Unknown),
        (404, r#"{"message":"Not Found"}"#, Standing::Unknown),
    ] {
        let got = hub(hub_text(hub_role(hub_events(SET), status, answer), "Crash", "null"));
        assert_eq!((got.standing, got.body), (want, Changed::Never), "{answer}");
    }
}

#[test]
fn a_text_that_reads_otherwise_by_now_and_an_untold_edit_time_are_noticed() {
    let role = r#"{"role_name":"admin"}"#;
    let got = hub(hub_text(hub_role(hub_events(SET), 200, role), "Crash!", "null"));
    assert!(!got.same_text);
    let errors = r#"{"data":null,"errors":[{"message":"no"}]}"#;
    let recorded =
        hub_role(hub_events(SET), 200, role).answer(Method::Post, "https://api.github.com/graphql", 200, errors, &[]);
    let got = hub(recorded);
    assert_eq!((got.title, got.body), (Changed::Unknown, Changed::Unknown));
}

#[test]
fn a_label_taken_off_or_of_a_deleted_account_names_nobody() {
    let off = r#"[{"event":"labeled","actor":{"login":"maya"},"created_at":"2026-12-01T09:00:00Z","label":{"name":"factory"}},
        {"event":"unlabeled","actor":{"login":"maya"},"created_at":"2026-12-01T10:00:00Z","label":{"name":"factory"}}]"#;
    assert_eq!(hub(hub_text(hub_events(off), "Crash", "null")).set, LabelSet::Not);
    let gone = r#"[{"event":"labeled","actor":null,"created_at":"2026-12-01T09:00:00Z","label":{"name":"factory"}}]"#;
    let got = hub(hub_text(hub_events(gone), "Crash", "null"));
    assert!(matches!(got.set, LabelSet::By { person: None, .. }));
    assert_eq!(got.standing, Standing::Unknown);
    assert_eq!(hub(hub_text(hub_events("[]"), "Crash", "null")).set, LabelSet::Unknown);
}

#[test]
fn a_rate_limit_is_an_error_and_no_missing_answer() {
    let recorded = Recorded::new()
        .answer(Method::Get, &format!("{GITHUB}/issues/28"), 200, HUB_ISSUE, &[])
        .answer(
            Method::Get,
            &format!("{GITHUB}/issues/28/events?per_page=100"),
            403,
            "{}",
            &[("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "99")],
        );
    let (client, _) = client("git@github.com:acme/widget.git", recorded);
    let issue = client.issue(28).unwrap();
    assert_eq!(
        client.label_evidence(&issue, "factory"),
        Err(Error::RateLimited { until: Some(99) })
    );
}

fn lab(notes: &str, member: (u16, &str), edited: &str) -> LabelEvidence {
    let events = r#"[
      {"action":"add","user":{"id":1,"username":"ops"},"created_at":"2026-12-01T09:00:00.000Z","label":{"name":"factory"}},
      {"action":"add","user":{"id":4,"username":"maya"},"created_at":"2026-12-01T10:00:00.120Z","label":{"name":"factory"}},
      {"action":"remove","user":{"id":4,"username":"maya"},"created_at":"2026-12-01T10:30:00Z","label":null}
    ]"#;
    let text = format!(
        r#"{{"data":{{"namespace":{{"workItem":{{"title":"Crash","features":{{"description":{{"description":"Fix it.","lastEditedAt":{edited}}}}}}}}}}}}}"#
    );
    let recorded = Recorded::new()
        .answer(Method::Get, &format!("{GITLAB}/issues/7"), 200, LAB_ISSUE, &[])
        .answer(
            Method::Get,
            &format!("{GITLAB}/issues/7/resource_label_events?per_page=100"),
            200,
            events,
            &[],
        )
        .answer(
            Method::Get,
            &format!("{GITLAB}/issues/7/notes?activity_filter=only_activity&sort=asc&per_page=100"),
            200,
            notes,
            &[],
        )
        .answer(Method::Get, &format!("{GITLAB}/members/all/4"), member.0, member.1, &[])
        .answer(Method::Post, "https://gitlab.com/api/graphql", 200, &text, &[]);
    let (client, _) = client("git@gitlab.com:group/app.git", recorded);
    let issue = client.issue(7).unwrap();
    client.label_evidence(&issue, "factory").unwrap()
}

#[test]
fn gitlab_names_the_member_the_title_s_system_note_and_the_description_s_edit() {
    let notes = r#"[
      {"system":false,"body":"changed title from here","created_at":"2026-12-01T11:00:00Z"},
      {"system":true,"body":"changed title from **{-a-}** to **{+Crash+}**","created_at":"2026-12-01T08:00:00Z"},
      {"system":true,"body":"assigned to @maya","created_at":"2026-12-01T12:00:00Z"}
    ]"#;
    let got = lab(
        notes,
        (200, r#"{"id":4,"access_level":40,"state":"active"}"#),
        "\"2026-12-01T07:00:00Z\"",
    );
    assert_eq!(
        got,
        LabelEvidence {
            set: LabelSet::By {
                person: Some("maya".into()),
                at: time("2026-12-01T10:00:00Z"),
            },
            standing: Standing::Maintainer,
            title: Changed::At(time("2026-12-01T08:00:00Z")),
            body: Changed::At(time("2026-12-01T07:00:00Z")),
            same_text: true,
        }
    );
}

#[test]
fn gitlab_members_below_maintainer_blocked_ones_and_strangers_do_not_count() {
    for member in [
        (200, r#"{"id":4,"access_level":30,"state":"active"}"#),
        (200, r#"{"id":4,"access_level":50,"state":"blocked"}"#),
        (404, r#"{"message":"404 Not found"}"#),
    ] {
        assert_eq!(lab("[]", member, "null").standing, Standing::Below, "{member:?}");
    }
    assert_eq!(lab("[]", (403, "{}"), "null").standing, Standing::Unknown);
}

#[test]
fn forgejo_and_gitea_tell_no_edit_time_so_nothing_is_asked() {
    let url = "https://git.example.com/api/v1/repos/acme/widget/issues/28";
    let (client, recorded) = client(
        "https://git.example.com/acme/widget.git",
        Recorded::new().answer(Method::Get, url, 200, HUB_ISSUE, &[]),
    );
    let issue = client.issue(28).unwrap();
    assert_eq!(client.label_evidence(&issue, "factory").unwrap().set, LabelSet::Unknown);
    assert_eq!(recorded.asked().len(), 1);
}

#[test]
fn an_issue_without_the_label_needs_no_question() {
    let (client, recorded) = client(
        "git@github.com:acme/widget.git",
        Recorded::new().answer(Method::Get, &format!("{GITHUB}/issues/28"), 200, HUB_ISSUE, &[]),
    );
    let issue = client.issue(28).unwrap();
    assert_eq!(client.label_evidence(&issue, "other").unwrap().set, LabelSet::Not);
    assert_eq!(recorded.asked().len(), 1);
}

#[test]
fn the_own_account_s_standing_is_told_or_unknown() {
    let user = "https://api.github.com/user";
    for (rights, want) in [
        (
            r#"{"permissions":{"admin":false,"maintain":true}}"#,
            Standing::Maintainer,
        ),
        (r#"{"permissions":{"admin":false,"push":true}}"#, Standing::Below),
        ("{}", Standing::Unknown),
    ] {
        let recorded = Recorded::new()
            .answer(Method::Get, user, 200, r#"{"login":"maya"}"#, &[])
            .answer(Method::Get, GITHUB, 200, rights, &[]);
        let (client, _) = client("git@github.com:acme/widget.git", recorded);
        let want = Account {
            name: Some("maya".into()),
            standing: want,
        };
        assert_eq!(client.own_account().unwrap(), want);
    }
    let recorded = Recorded::new()
        .answer(
            Method::Get,
            "https://gitlab.com/api/v4/user",
            200,
            r#"{"id":4,"username":"maya"}"#,
            &[],
        )
        .answer(
            Method::Get,
            &format!("{GITLAB}/members/all/4"),
            200,
            r#"{"access_level":30}"#,
            &[],
        );
    let (client, _) = client("git@gitlab.com:group/app.git", recorded);
    assert_eq!(client.own_account().unwrap().standing, Standing::Below);
}

#[test]
fn the_open_issues_come_with_their_text() {
    let url = format!("{GITHUB}/issues?state=open&sort=updated&direction=desc&per_page=50");
    let recorded = Recorded::new().answer(Method::Get, &url, 200, &format!("[{HUB_ISSUE}]"), &[]);
    let (client, _) = client("git@github.com:acme/widget.git", recorded);
    let issues = client.open_issues().unwrap();
    assert_eq!((issues.len(), issues[0].body()), (1, "Fix it.\r\nSoon."));
}
