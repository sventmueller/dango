//! What the `central` scenario lets the overview show where the server itself has nothing of the kind.

use std::time::{SystemTime, UNIX_EPOCH};

use ide_central::wire::{
    AutomationPlace, CentralOverview, EntryPlace, NextEntry, RunningEntry, RunningKind, WaitingEntry, WaitsFor,
};

pub(super) const QUESTION: &str = "Checkout umbauen";
/// Longer than a line of the narrowest window.
pub(super) const LONG: &str =
    "Fehlerbehandlung der Zahlungsabwicklung für wiederkehrende Rechnungen vereinheitlichen und dokumentieren";
pub(super) const RUNNING: &str = "Suche beschleunigen";

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map(|since| since.as_secs()).unwrap_or_default()
}

fn place(workspace: &str) -> EntryPlace {
    EntryPlace {
        workspace: workspace.to_owned(),
        project: "central-a".to_owned(),
        ..EntryPlace::default()
    }
}

/// An overview without entries that sees `projects`.
pub(super) fn empty(projects: usize) -> CentralOverview {
    CentralOverview {
        central: "stand-in".to_owned(),
        on: true,
        revision: 1,
        projects,
        waiting: Vec::new(),
        running: Vec::new(),
        next: Vec::new(),
    }
}

/// One entry of each kind in the project `workspace`; the one that runs is its tab `tab`.
pub(super) fn filled(workspace: &str, tab: &str) -> CentralOverview {
    let now = now();
    let waits = |id: &str, why, title: &str, detail: &str, since: Option<u64>| WaitingEntry {
        id: id.to_owned(),
        why,
        title: title.to_owned(),
        detail: detail.to_owned(),
        agent: Some("claude".to_owned()),
        since: since.map(|since| now - since),
        place: place(workspace),
    };
    let runs = |id: &str, what, title: &str, since: u64, place| RunningEntry {
        id: id.to_owned(),
        what,
        title: title.to_owned(),
        detail: String::new(),
        agent: None,
        since: Some(now - since),
        place,
    };
    let of_tab = EntryPlace {
        tab: Some(tab.to_owned()),
        ..place(workspace)
    };
    let of_automation = EntryPlace {
        automation: Some(AutomationPlace {
            automation: "stand-in".to_owned(),
            name: "Abhängigkeiten prüfen".to_owned(),
            run: None,
        }),
        ..place(workspace)
    };
    CentralOverview {
        waiting: vec![
            waits("q", WaitsFor::Question, QUESTION, "Welche Währung gilt?", Some(240)),
            waits("p", WaitsFor::Approval, LONG, "cargo publish", Some(5400)),
            waits("a", WaitsFor::Acceptance, "Rechnungen als PDF", "", None),
            waits(
                "f",
                WaitsFor::Finding,
                "Sicherheitsprüfung",
                "Eine Abhängigkeit ist veraltet.",
                None,
            ),
            waits("x", WaitsFor::Failure, "Nächtlicher Test", "exit 101", Some(28_800)),
            waits("s", WaitsFor::SignIn, "GitLab", "", None),
        ],
        running: vec![
            runs("t", RunningKind::Thread, RUNNING, 720, of_tab),
            runs("o", RunningKind::Order, "Export als CSV", 60, place(workspace)),
        ],
        next: vec![NextEntry {
            id: "n".to_owned(),
            title: "Abhängigkeiten prüfen".to_owned(),
            due: now + 7200,
            place: of_automation,
        }],
        ..empty(2)
    }
}
