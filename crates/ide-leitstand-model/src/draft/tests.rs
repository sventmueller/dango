use ide_factory::intake::IssueOrigin;
use ide_factory::options::OptionProblem;
use ide_factory::routing::{Agent, AgentStatus, Readiness};
use ide_factory::workflow::UserDefaults;
use ide_factory::workflow::rules::{Confirmations, Rules};

use super::*;

fn agents(codex: Readiness) -> BTreeMap<Agent, AgentStatus> {
    let mut agents: BTreeMap<Agent, AgentStatus> = [Agent::Claude, Agent::Codex]
        .iter()
        .map(|a| (a.clone(), AgentStatus::ready(a)))
        .collect();
    if let Some(status) = agents.get_mut(&Agent::Codex) {
        status.readiness = codex;
    }
    agents
}

fn rules() -> Rules {
    Rules::new(&UserDefaults::default(), None, &Confirmations::default())
}

fn context(codex: Readiness) -> DraftContext {
    let stage = if codex == Readiness::Ready {
        Stage::Three
    } else {
        Stage::One
    };
    DraftContext::new(stage, rules(), false, agents(codex))
}

#[test]
fn a_direct_order_needs_criteria_and_a_planned_one_does_not() {
    let cx = context(Readiness::Ready);
    let mut draft = Draft::new("d-1", 1);
    draft.set_texts("CSV export", "Export the table.");
    assert_eq!(draft.flow(&cx), Flow::Planned);
    assert!(draft.can_start(&cx), "{:?}", draft.messages(&cx));
    draft.set_flow(Flow::Direct);
    assert!(!draft.can_start(&cx));
    draft.set_criteria(vec!["exports CSV".into(), "  ".into()]);
    assert!(draft.can_start(&cx));
    let order = draft.order(&cx, Vec::new());
    assert_eq!(order.criteria, "- exports CSV\n");
    assert_eq!(order.flow, Flow::Direct);
}

#[test]
fn a_draft_says_what_keeps_it_back() {
    let cx = context(Readiness::NotInstalled);
    let lacks = |draft: &Draft, line: &str| {
        let said = draft.messages(&cx).iter().any(|l| l == line);
        assert_eq!(said, !draft.can_start(&cx), "{line}: {:?}", draft.messages(&cx));
        said
    };
    let (title, criteria) = (
        words::problem(&OptionProblem::MissingTitle),
        words::problem(&OptionProblem::MissingCriteria),
    );
    let mut draft = Draft::new("d-1", 1);
    assert!(lacks(&draft, &title));
    draft.set_texts("CSV export", "Export the table.");
    assert!(lacks(&draft, &criteria));
    draft.set_criteria(vec!["exports CSV".into()]);
    draft.set_options(0, "", "zwei", false);
    assert!(lacks(&draft, t("Das Budget ist kein Betrag in Dollar.")));
    draft.set_options(0, "", "2,50", false);
    assert!(!lacks(&draft, &title), "nothing keeps it back");
}

#[test]
fn without_a_second_vendor_planning_is_off_and_says_why() {
    let cx = context(Readiness::SignInFailed("expired".into()));
    let mut draft = Draft::new("d-2", 1);
    draft.set_flow(Flow::Planned);
    assert_eq!(
        draft.flow(&cx),
        Flow::Direct,
        "planning cannot run, so the order goes directly"
    );
    let why = cx.why_no_planning().unwrap_or_default();
    assert!(why.contains(&agent_name(&Agent::Codex)), "{why}");
    let chain = cx.chain(Flow::Planned).unwrap_or_default();
    assert!(!chain.contains(t("Planer")), "{chain}");
    assert!(context(Readiness::Ready).why_no_planning().is_none());
}

#[test]
fn the_chain_names_planner_builder_and_a_reviewer_of_another_vendor() {
    let cx = context(Readiness::Ready);
    let planned = cx.chain(Flow::Planned).unwrap_or_default();
    let direct = cx.chain(Flow::Direct).unwrap_or_default();
    assert_eq!(planned.matches(" → ").count(), 2, "{planned}");
    assert_eq!(direct.matches(" → ").count(), 1, "{direct}");
    assert!(
        direct.ends_with(&tf("Prüfer {}", &[&agent_name(&Agent::Codex)])),
        "{direct}"
    );
}

#[test]
fn an_issue_fills_the_draft_and_its_tasks_become_criteria() {
    let origin = IssueOrigin::freeze("https://x/issues/4", 4, Some("octo"), "Text.\n\n- [ ] one\n- [ ] two\n");
    let draft = Draft::prefilled("d-3", 1, &Prefill::new(" Bug ", origin));
    assert_eq!(draft.title(), "Bug");
    assert_eq!(draft.criteria(), ["one", "two"]);
    assert_eq!(draft.issue(), Some(4));
    let mut skipping = draft.clone();
    skipping.set_options(1, "", "", true);
    assert!(!skipping.order(&DraftContext::default(), Vec::new()).skip_spec_approval);
}

#[test]
fn a_draft_survives_its_file_and_keeps_project_files_by_their_path() {
    let root = Path::new("/p/app");
    let inside = DraftFile::of(Path::new("/p/app/docs/spec.md"), root, || None);
    assert_eq!(
        inside,
        Some(DraftFile::Project {
            path: "docs/spec.md".into()
        })
    );
    let outside = DraftFile::of(Path::new("/tmp/x.pdf"), root, || Some(PathBuf::from("/d/x.pdf")));
    assert_eq!(
        outside,
        Some(DraftFile::Copy {
            path: "/d/x.pdf".into()
        })
    );
    let mut draft = Draft::new("d-4", 7);
    draft.set_files(vec![inside.unwrap_or(DraftFile::Project { path: String::new() })]);
    draft.set_options(2, "src/**", "2,50", false);
    let text = serde_json::to_string(&draft).unwrap_or_default();
    let back: Draft = serde_json::from_str(&text).unwrap_or_default();
    assert_eq!(back, draft);
    assert_eq!(
        back.order(&DraftContext::default(), Vec::new())
            .budget
            .and_then(|b| b.dollars()),
        Some(2.5)
    );
}

#[test]
fn a_pdf_goes_along_only_when_every_agent_of_the_course_reads_it_and_pictures_are_named_unchecked() {
    let mut draft = Draft::new("d-4", 1);
    draft.set_texts("Import", "Read the format.");
    draft.set_criteria(vec!["reads the header".into()]);
    draft.set_files(vec![
        DraftFile::Copy {
            path: PathBuf::from("/d/spec.PDF"),
        },
        DraftFile::Project {
            path: "docs/screen.png".into(),
        },
    ]);
    let reviewed = context(Readiness::Ready);
    assert!(!draft.can_start(&reviewed), "Codex reviews and reads no PDF");
    let lines = draft.messages(&reviewed);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("spec.PDF") && l.contains(&agent_name(&Agent::Codex))),
        "{lines:?}"
    );
    let alone = context(Readiness::NotInstalled);
    assert!(draft.can_start(&alone), "{:?}", draft.messages(&alone));
    let unchecked = draft.messages(&alone);
    assert!(unchecked.iter().any(|l| l.contains("docs/screen.png")), "{unchecked:?}");
    assert!(unchecked.iter().any(|l| l.contains("spec.PDF")), "{unchecked:?}");
}

#[test]
fn a_single_agent_s_draft_needs_no_criteria_and_names_no_other_agent() {
    for codex in [Readiness::Ready, Readiness::NotInstalled] {
        let cx = context(codex);
        let mut draft = Draft::new("d-5", 1);
        draft.set_texts("CSV export", "Export the table.");
        draft.set_flow(Flow::Single);
        assert!(draft.can_start(&cx), "{:?}", draft.messages(&cx));
        assert_eq!(draft.order(&cx, Vec::new()).flow, Flow::Single);
        let chain = cx.chain(Flow::Single).unwrap_or_default();
        assert!(
            chain.ends_with(t("ohne Prüfer")) && !chain.contains(t("Planer")),
            "{chain}"
        );
        draft.set_files(vec![DraftFile::Copy {
            path: PathBuf::from("/d/spec.pdf"),
        }]);
        assert!(draft.can_start(&cx), "no reviewer has to read the PDF");
    }
}

#[test]
fn an_older_client_reads_a_single_agent_s_draft_as_a_direct_one() {
    let mut draft = Draft::new("d-6", 1);
    draft.set_flow(Flow::Single);
    let mut kept = serde_json::to_value(&draft).unwrap();
    assert_eq!((&kept["flow"], &kept["single"]), (&"direct".into(), &true.into()));
    assert_eq!(serde_json::from_value::<Draft>(kept.clone()).unwrap(), draft);
    kept.as_object_mut().unwrap().remove("single");
    let read: Draft = serde_json::from_value(kept).unwrap();
    assert_eq!(read.flow(&context(Readiness::Ready)), Flow::Direct);
    draft.set_flow(Flow::Planned);
    assert_eq!(draft.flow(&context(Readiness::Ready)), Flow::Planned);
}

#[test]
fn starting_a_single_agent_s_draft_from_an_issue_releases_it() {
    let cx = context(Readiness::Ready);
    let origin = IssueOrigin::freeze("https://x/issues/4", 4, Some("octo"), "Text.");
    let mut draft = Draft::prefilled("d-7", 1, &Prefill::new("Bug", origin));
    assert!(!draft.releases(&cx));
    draft.set_flow(Flow::Single);
    assert!(draft.releases(&cx));
    let order = draft.released(Some("maya"), 9).order(&cx, Vec::new());
    let origin = order.issue.unwrap();
    assert_eq!(origin.release().and_then(|r| r.by.as_deref()), Some("maya"));
}

fn services() -> OrderServices {
    OrderServices {
        agent: "codex".into(),
        model: "m1".into(),
        uses: vec![crate::services::ServiceUse {
            connection: "c1".into(),
            action: "list".into(),
        }],
        agreed: "made up".into(),
    }
}

#[test]
fn only_a_single_agent_s_order_takes_the_chosen_services_along() {
    let cx = context(Readiness::Ready);
    let mut draft = Draft::new("d-8", 1);
    draft.set_texts("CSV export", "Export the table.");
    draft.set_services(Some(services()));
    for flow in [Flow::Planned, Flow::Direct] {
        draft.set_flow(flow);
        assert!(draft.order(&cx, Vec::new()).services.is_none());
        assert_eq!(draft.chain(&cx), cx.chain(flow));
    }
    draft.set_flow(Flow::Single);
    assert_eq!(draft.order(&cx, Vec::new()).services.as_deref(), Some(&services()));
    assert!(draft.can_start(&cx), "{:?}", draft.messages(&cx));
    assert!(draft.chain(&cx).unwrap().contains("Codex"));
    draft.set_services(Some(OrderServices {
        uses: Vec::new(),
        ..services()
    }));
    assert!(draft.services().is_none(), "nothing chosen is no choice");
}

#[test]
fn a_draft_from_an_issue_gets_no_services_even_where_a_client_leaves_the_issue_out() {
    let cx = context(Readiness::Ready);
    let origin = IssueOrigin::freeze("https://x/issues/4", 4, Some("octo"), "Text.");
    let kept = Draft::prefilled("d-9", 1, &Prefill::new("Bug", origin));
    let mut sent = Draft::new("d-9", 1);
    sent.set_texts("Bug", "Text.");
    sent.set_flow(Flow::Single);
    sent.set_services(Some(services()));
    assert!(sent.can_start(&cx));
    let sent = sent.with_origin_of(Some(&kept)).released(Some("maya"), 9);
    assert_eq!(sent.issue(), Some(4));
    assert!(!sent.can_start(&cx), "not even once it is released");
}
