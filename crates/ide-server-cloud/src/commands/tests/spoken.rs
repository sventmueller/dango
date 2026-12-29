//! Commands that came by speech: only those of the fixed list are carried out or handed on.

use ide_companion::OrderAct;

use super::*;

/// How `hub` ends `action` that came by speech.
fn by_voice(hub: &Server, agents: &[Agent], action: &Action) -> Handled {
    let by = By {
        key: None,
        actor: Actor::of(ide_thread::actor::PHONE),
        sent: None,
        spoken: true,
    };
    carry_out_keyed(hub, &mac(), agents, action, Vec::new(), &by)
}

#[test]
fn every_critical_step_is_refused_before_anything_looks_at_it() {
    let hub = shown_hub();
    let ids = mac().ids();
    let agents = vec![agent(5, "claude", "/w/app", Some("conv-1"), "Fix")];
    let (workspace, session) = (ids.workspace(Path::new("/w/app")), ids.agent(5));
    let order = |act| Action::Order {
        session: session.clone(),
        act,
    };
    let critical = [
        Action::Push {
            workspace: workspace.clone(),
            head: "h".into(),
        },
        Action::Commit {
            workspace: workspace.clone(),
            message: "m".into(),
            head: "h".into(),
        },
        set_mode(&session, "bypassPermissions"),
        order(OrderAct::Accept {
            fingerprint: "f".into(),
        }),
        order(OrderAct::Approve),
        order(OrderAct::Decide {
            request: "p".into(),
            allow: true,
        }),
        Action::Close {
            session: ids.terminal(999),
        },
        Action::UseAccount {
            target: mac().prefix,
            agent: "claude".into(),
            account: "a".into(),
        },
    ];
    for action in critical {
        assert_eq!(
            by_voice(&hub, &agents, &action),
            crate::outcome::on_screen(),
            "{action:?}"
        );
    }
    assert_eq!(hub.tabs().kept().workspaces[0].tabs.len(), 2, "nothing was closed");
}

#[test]
fn what_is_harmless_goes_on_to_the_client_but_no_answer_it_alone_could_judge() {
    let hub = shown_hub();
    let session = mac().ids().agent(5);
    let agents = vec![agent(5, "claude", "/w/app", Some("conv-1"), "Fix")];
    let configure = Action::Configure {
        session: session.clone(),
        model: Some("opus".into()),
        effort: None,
    };
    let forwarded = by_voice(&hub, &agents, &configure);
    assert!(matches!(forwarded, Handled::Forward { .. }), "{forwarded:?}");
    let shown = crate::snapshot::shown_id(&*hub, &[], &mac().ids(), "a-1").expect("a tab");
    let answer = Action::Answer {
        session: shown,
        entry: 1,
        choice: "p0".into(),
        text: None,
        answers: Vec::new(),
        token: "x".into(),
    };
    assert!(matches!(carry(&hub, &mac(), &[], &answer), Handled::Forward { .. }));
    assert_eq!(by_voice(&hub, &[], &answer), crate::outcome::on_screen());
}
