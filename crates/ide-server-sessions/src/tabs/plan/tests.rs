use super::*;

fn entry(id: &str, kind: TabKind) -> TabEntry {
    TabEntry {
        id: id.into(),
        title: id.into(),
        agent: (kind == TabKind::Agent).then(|| "claude".into()),
        kind,
        conversation: None,
        session: None,
        terminal: None,
        trusted: true,
        once: None,
        led: false,
    }
}

fn list(tabs: Vec<TabEntry>) -> TabList {
    TabList {
        workspace: "w1".into(),
        revision: 7,
        tabs,
        epoch: String::new(),
    }
}

fn agent(thread: &str, title: &str) -> Shown {
    Shown {
        local: Local::Agent(thread.into()),
        title: title.into(),
        conversation: None,
        agent: Some("claude".into()),
        terminal: None,
        started: true,
    }
}

fn terminal(view: u64, runs: Option<u64>, started: bool) -> Shown {
    Shown {
        local: Local::Terminal(view),
        title: "zsh".into(),
        conversation: None,
        agent: None,
        terminal: runs,
        started,
    }
}

/// The plan of a list of the app's own server.
fn plan_in(list: &TabList, shown: &[Shown], kept: &mut Kept) -> Vec<Step> {
    plan(list, None, shown, kept)
}

fn bound(pairs: &[(&str, Local)]) -> Kept {
    let mut kept = Kept::default();
    for (id, local) in pairs {
        kept.bound.insert((*id).into(), local.clone());
        kept.titles.insert((*id).into(), (*id).into());
    }
    kept
}

#[test]
fn a_tab_of_a_kind_this_app_does_not_know_is_left_alone() {
    let mut newer = entry("t1", TabKind::Unknown(ide_core::unknown::Unknown::named("hologram")));
    newer.terminal = Some(4);
    let shown = [terminal(1, Some(5), true)];
    let steps = plan_in(
        &list(vec![newer, entry("t2", TabKind::Agent)]),
        &shown,
        &mut Kept::default(),
    );
    let opens: Vec<_> = (steps.iter())
        .filter(|step| matches!(step, Step::Open(_) | Step::Bind(..)))
        .collect();
    assert_eq!(opens, [&Step::Open(entry("t2", TabKind::Agent))], "{steps:?}");
}

#[test]
fn a_tab_the_iphone_opened_opens_on_the_mac_and_one_it_closed_closes() {
    let mut kept = bound(&[("t1", Local::Agent("a".into()))]);
    let shown = [agent("a", "t1")];
    let steps = plan_in(
        &list(vec![entry("t1", TabKind::Agent), entry("t2", TabKind::Agent)]),
        &shown,
        &mut kept,
    );
    assert_eq!(steps, [Step::Open(entry("t2", TabKind::Agent))]);
    let steps = plan_in(&list(Vec::new()), &shown, &mut kept);
    assert_eq!(steps, [Step::Close(Local::Agent("a".into()))]);
    let mut kept = bound(&[("t3", Local::Terminal(4))]);
    let steps = plan_in(&list(Vec::new()), &[terminal(4, Some(9), true)], &mut kept);
    assert_eq!(
        steps,
        [Step::Close(Local::Terminal(4))],
        "the closing tab is not registered anew"
    );
    assert!(kept.bound.is_empty(), "the closed tab is no longer the server's");
}

#[test]
fn a_tab_closed_before_a_list_showed_it_does_not_open_again_either() {
    let mut kept = Kept::default();
    kept.closing.insert(Closing {
        server: None,
        workspace: String::new(),
        id: "t1".into(),
    });
    let listed = list(vec![entry("t1", TabKind::Terminal)]);
    assert!(plan_in(&listed, &[], &mut kept).is_empty());
    assert_eq!(kept.closing.len(), 1, "until the server took it");
}

#[test]
fn a_tab_the_mac_closed_does_not_open_again_while_the_server_still_lists_it() {
    let closing = |workspace: &str| Closing {
        server: None,
        workspace: workspace.into(),
        id: "t1".into(),
    };
    let mut kept = Kept::default();
    kept.closing.insert(closing("w1"));
    kept.closing.insert(closing("w2"));
    assert!(plan_in(&list(vec![entry("t1", TabKind::Agent)]), &[], &mut kept).is_empty());
    assert_eq!(kept.forget_closed(None, &[list(Vec::new())]), vec![closing("w1")]);
    assert_eq!(
        kept.closing,
        HashSet::from([closing("w2")]),
        "forgotten once the server let it go, but only in the workspace its list is of (C12)"
    );
    let mut remote = list(Vec::new());
    remote.workspace = "w2".into();
    assert!(kept.forget_closed(Some(Path::new("/bin/m")), &[remote]).is_empty());
    assert_eq!(
        kept.closing.len(),
        1,
        "another server's list of the same workspace id leaves it"
    );
}

#[test]
fn the_macs_tabs_bind_by_conversation_and_terminal_instead_of_doubling() {
    let mut with_conversation = entry("t1", TabKind::Agent);
    with_conversation.conversation = Some("c1".into());
    let mut running = entry("t2", TabKind::Terminal);
    running.terminal = Some(9);
    let mut restored = agent("a", "t1");
    restored.conversation = Some("c1".into());
    let shown = [restored, terminal(4, Some(9), true)];
    let mut kept = Kept::default();
    let steps = plan_in(&list(vec![with_conversation, running]), &shown, &mut kept);
    assert_eq!(
        steps,
        [
            Step::Bind("t1".into(), Local::Agent("a".into())),
            Step::Bind("t2".into(), Local::Terminal(4)),
        ]
    );
}

#[test]
fn a_restored_terminal_that_did_not_start_takes_the_servers_stopped_one() {
    let mut kept = Kept::default();
    let steps = plan_in(
        &list(vec![entry("t1", TabKind::Terminal)]),
        &[terminal(4, None, false)],
        &mut kept,
    );
    assert_eq!(steps, [Step::Bind("t1".into(), Local::Terminal(4))]);
    let mut kept = Kept::default();
    let steps = plan_in(
        &list(vec![entry("t1", TabKind::Terminal)]),
        &[terminal(4, None, true)],
        &mut kept,
    );
    assert_eq!(
        steps,
        [Step::Open(entry("t1", TabKind::Terminal))],
        "a terminal that runs on its own is not the server's"
    );
}

#[test]
fn what_the_mac_opened_without_the_server_is_registered_once() {
    let mut named = agent("a", "Fix");
    named.conversation = Some("c1".into());
    let shown = [
        named,
        agent("b", "New"),
        terminal(4, Some(9), true),
        terminal(5, None, true),
    ];
    let mut kept = Kept::default();
    let steps = plan_in(&list(Vec::new()), &shown, &mut kept);
    let registered: Vec<&Local> = (steps.iter())
        .filter_map(|step| match step {
            Step::Register(local, known) => {
                assert_eq!(known.workspace, "w1");
                Some(local)
            }
            _ => None,
        })
        .collect();
    assert_eq!(registered, [&Local::Agent("a".into()), &Local::Terminal(4)]);
    kept.registering.insert(Local::Agent("a".into()));
    kept.registering.insert(Local::Terminal(4));
    assert!(
        plan_in(&list(Vec::new()), &shown, &mut kept).is_empty(),
        "not twice while it runs"
    );
}

#[test]
fn tabs_in_an_untrusted_folder_open_to_show_locked() {
    let mut locked = entry("t1", TabKind::Terminal);
    locked.trusted = false;
    locked.terminal = None;
    let mut agent_locked = entry("t2", TabKind::Agent);
    agent_locked.trusted = false;
    let steps = plan_in(
        &list(vec![locked.clone(), agent_locked.clone()]),
        &[],
        &mut Kept::default(),
    );
    assert_eq!(steps, [Step::Open(locked), Step::Open(agent_locked)]);
}

#[test]
fn a_title_goes_from_the_side_that_changed_it() {
    let mut kept = bound(&[("t1", Local::Agent("a".into()))]);
    let mut renamed = entry("t1", TabKind::Agent);
    renamed.title = "On the phone".into();
    let steps = plan_in(&list(vec![renamed.clone()]), &[agent("a", "t1")], &mut kept);
    assert_eq!(steps, [Step::Retitle(Local::Agent("a".into()), "On the phone".into())]);
    let steps = plan_in(&list(vec![renamed]), &[agent("a", "On the Mac")], &mut kept);
    assert_eq!(steps, [Step::Rename("t1".into(), "On the Mac".into(), 7)]);
}

#[test]
fn the_order_comes_from_the_server_unless_the_mac_moved_a_tab() {
    let locals = [
        Local::Agent("a".into()),
        Local::Agent("b".into()),
        Local::Agent("c".into()),
    ];
    let mut kept = bound(&[
        ("t1", locals[0].clone()),
        ("t2", locals[1].clone()),
        ("t3", locals[2].clone()),
    ]);
    let tabs = |ids: &[&str]| list(ids.iter().map(|id| entry(id, TabKind::Agent)).collect());
    let shown = |threads: &[&str]| -> Vec<Shown> {
        let title = |thread: &str| format!("t{}", u32::from(thread.as_bytes()[0] - b'a') + 1);
        threads.iter().map(|thread| agent(thread, &title(thread))).collect()
    };
    assert!(plan_in(&tabs(&["t1", "t2", "t3"]), &shown(&["a", "b", "c"]), &mut kept).is_empty());
    let steps = plan_in(&tabs(&["t3", "t1", "t2"]), &shown(&["a", "b", "c"]), &mut kept);
    assert_eq!(
        steps,
        [Step::Reorder(vec![
            locals[2].clone(),
            locals[0].clone(),
            locals[1].clone()
        ])],
        "the iPhone moved one"
    );
    let steps = plan_in(&tabs(&["t3", "t1", "t2"]), &shown(&["a", "b", "c"]), &mut kept);
    assert!(
        matches!(&steps[..], [Step::Reorder(_)]),
        "a window that could not take the order yet is asked again, not the server: {steps:?}"
    );
    kept.ordered(&tabs(&["t3", "t1", "t2"]));
    let steps = plan_in(&tabs(&["t3", "t1", "t2"]), &shown(&["a", "c", "b"]), &mut kept);
    assert_eq!(steps, [Step::Move("t1".into(), 0, 7)], "the Mac moved them");
}

#[test]
fn a_tab_the_server_opened_on_the_mac_goes_to_its_place_there() {
    let (one, two, new) = (
        Local::Agent("one".into()),
        Local::Agent("two".into()),
        Local::Agent("new".into()),
    );
    let mut kept = bound(&[("t1", one.clone()), ("t2", two.clone())]);
    let tabs = list(vec![
        entry("t3", TabKind::Agent),
        entry("t1", TabKind::Agent),
        entry("t2", TabKind::Agent),
    ]);
    let steps = plan_in(&tabs, &[agent("one", "t1"), agent("two", "t2")], &mut kept);
    assert_eq!(steps, [Step::Open(entry("t3", TabKind::Agent))]);
    kept.bound.insert("t3".into(), new.clone());
    kept.titles.insert("t3".into(), "t3".into());
    let beside = [agent("one", "t1"), agent("new", "t3"), agent("two", "t2")];
    let steps = plan_in(&tabs, &beside, &mut kept);
    assert_eq!(steps, [Step::Reorder(vec![new, one, two])], "not a move the user made");
    kept.ordered(&tabs);
    let steps = plan_in(&tabs, &beside, &mut kept);
    assert!(matches!(&steps[..], [Step::Move(..)]), "one the user made: {steps:?}");
}

#[test]
fn a_tab_the_server_opens_on_the_mac_goes_beside_its_neighbour_there() {
    let (one, two) = (Local::Agent("one".into()), Local::Agent("two".into()));
    let kept = bound(&[("t2", one.clone()), ("t3", two.clone())]);
    let tabs = list(
        ["t1", "t2", "t3", "t4", "t5"]
            .map(|id| entry(id, TabKind::Agent))
            .to_vec(),
    );
    assert_eq!(kept.beside(&tabs, "t1"), Some((one, false)));
    assert_eq!(kept.beside(&tabs, "t5"), Some((two, true)));
    assert_eq!(Kept::default().beside(&tabs, "t1"), None);
}

#[test]
fn a_tab_bound_the_first_time_takes_the_servers_title_instead_of_sending_its_own() {
    let mut renamed = entry("t1", TabKind::Agent);
    renamed.conversation = Some("c1".into());
    renamed.title = "Renamed on the phone".into();
    let mut restored = agent("a", "Old title");
    restored.conversation = Some("c1".into());
    let mut kept = Kept::default();
    let steps = plan_in(&list(vec![renamed.clone()]), &[restored], &mut kept);
    assert_eq!(
        steps,
        [
            Step::Bind("t1".into(), Local::Agent("a".into())),
            Step::Retitle(Local::Agent("a".into()), "Renamed on the phone".into()),
        ],
        "no rename goes back with the old title (C21)"
    );
    let steps = plan_in(&list(vec![renamed]), &[agent("a", "Renamed on the Mac")], &mut kept);
    assert_eq!(steps, [Step::Rename("t1".into(), "Renamed on the Mac".into(), 7)]);
}

#[test]
fn a_tab_whose_open_got_no_answer_binds_to_the_tab_opened_under_its_key() {
    let mut opened = entry("t1", TabKind::Terminal);
    opened.once = Some("terminal-k".into());
    opened.terminal = Some(9);
    let mut kept = Kept::default();
    kept.keys.insert(Local::Terminal(4), "terminal-k".into());
    let steps = plan_in(&list(vec![opened]), &[terminal(4, None, false)], &mut kept);
    assert_eq!(
        steps,
        [Step::Bind("t1".into(), Local::Terminal(4))],
        "not opened a second time (F4)"
    );
    assert!(kept.keys.is_empty(), "the key is done with");
    let mut agent_tab = entry("t2", TabKind::Agent);
    agent_tab.once = Some(agent_key("a"));
    let steps = plan_in(&list(vec![agent_tab]), &[agent("a", "t2")], &mut Kept::default());
    assert_eq!(
        steps,
        [Step::Bind("t2".into(), Local::Agent("a".into()))],
        "an agent tab finds its key from its thread, also after the app started again"
    );
}

#[test]
fn a_server_that_lost_its_state_has_its_tabs_registered_instead_of_closed() {
    let mut kept = Kept::default();
    assert!(!kept.new_epoch(None, ""), "a server that names no generation");
    assert!(!kept.new_epoch(None, "e1"), "the first generation is no change");
    assert!(!kept.new_epoch(None, "e1"));
    assert!(!kept.new_epoch(Some(Path::new("/bin/m")), "e9"), "each server apart");
    assert!(kept.new_epoch(None, "e2"), "a new generation (C16)");
}

#[test]
fn a_close_the_server_did_not_take_is_sent_again_while_its_list_shows_the_tab() {
    let close = |server: Option<&str>, workspace: &str, id: &str| Closing {
        server: server.map(PathBuf::from),
        workspace: workspace.into(),
        id: id.into(),
    };
    let mut kept = Kept::default();
    kept.closing.extend([
        close(None, "w1", "t1"),
        close(None, "w1", "t2"),
        close(None, "", "t3"),
        close(Some("/bin/m"), "w1", "t1"),
    ]);
    let mut due = kept.due_closes(None, &[list(vec![entry("t1", TabKind::Agent)])]);
    due.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(
        due,
        [close(None, "w1", "t1"), close(None, "", "t3")],
        "the shown one and the one whose workspace is unknown, of this server only (C11)"
    );
    let json = serde_json::to_string(&due).unwrap();
    let back: Vec<Closing> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, due, "kept on disk over a relaunch");
}

#[test]
fn the_list_says_which_threads_agents_started() {
    let mut led = entry("t2", TabKind::Agent);
    led.led = true;
    let mut kept = bound(&[
        ("t1", Local::Agent("mine".into())),
        ("t2", Local::Agent("theirs".into())),
    ]);
    let tabs = list(vec![entry("t1", TabKind::Agent), led]);
    plan_in(&tabs, &[agent("mine", "t1"), agent("theirs", "t2")], &mut kept);
    assert_eq!(kept.led.iter().collect::<Vec<_>>(), ["t2"]);
}
