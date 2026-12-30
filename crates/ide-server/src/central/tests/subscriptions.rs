//! The central agent with a subscription: it is offered once its agent is signed in, and the conversation and the
//! reader work with it. The agent is a stand-in in a real hull, which macOS always has.

use ide_central::wire::{Operator, OperatorChoice, Operators, SignInLine};

use super::talking::Talking;
use super::*;
use crate::limited::agents::Agent;

fn choice(operators: &Operators, agent: Agent) -> OperatorChoice {
    let mut agents = operators.agents.iter();
    agents
        .find(|choice| choice.id == agent.command())
        .expect("is offered")
        .clone()
}

/// Puts stand-ins for all agents in place, which answer every prompt with `answer`.
fn stand_ins(talking: &Talking, answer: &str) {
    let bin = talking.served.dir.path().join("bin");
    std::fs::create_dir_all(&bin).expect("a folder");
    for agent in [Agent::Claude, Agent::Codex, Agent::OpenCode] {
        let version = agent.versions()[0];
        let said = match agent {
            Agent::Claude => format!("{version} (Claude Code)"),
            Agent::Codex => format!("codex-cli {version}"),
            Agent::OpenCode => version.to_owned(),
        };
        let script =
            format!("if [ \"$1\" = --version ]; then echo '{said}'; exit; fi\ncat >/dev/null\necho '{answer}'\n");
        ide_core::testing::script(&bin, agent.command(), &script);
    }
    talking.served.hub.connectors().agents.assume(&bin);
}

/// As if the user had signed `agent` in.
fn signed_in(talking: &Talking, agent: Agent) {
    let folder = talking
        .served
        .dir
        .path()
        .join("data/limited-logins")
        .join(agent.command());
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join("signed-in"), "").expect("a mark");
}

fn with(agent: Agent) -> Operator {
    Operator {
        agent: agent.command().into(),
        model: format!("subscription/{}/", agent.command()),
    }
}

#[test]
fn every_agent_can_be_signed_in_and_out_and_is_chosen_only_in_between() {
    let talking = Talking::new("ctr-logins");
    stand_ins(&talking, "Hello.");
    for agent in [Agent::Claude, Agent::Codex, Agent::OpenCode] {
        let operators: Operators = talking.ask(&Call::Operators {});
        assert_eq!(choice(&operators, agent).subscription, Some(false));
        let operator = with(agent);
        let choose = Call::ChooseOperator {
            operator: operator.clone(),
        };
        assert!(talking.app.addon(CENTRAL, &choose, WAIT).is_err(), "not signed in");
        let id = || agent.command().to_owned();
        let signs: SignInLine = talking.ask(&Call::SignInOperator { agent: id() });
        assert!(
            signs.line.contains(&format!("limited-sign-in {}", id())),
            "{}",
            signs.line
        );

        signed_in(&talking, agent);
        let operators: Operators = talking.ask(&Call::Operators {});
        let offered = choice(&operators, agent);
        assert_eq!((offered.subscription, &offered.refused), (Some(true), &None));
        assert_eq!(offered.models[0], operator.model);
        assert!(operators.models.iter().any(|model| model.id == operator.model));
        let chosen: Operators = talking.ask(&choose);
        assert_eq!(chosen.chosen, Some(operator));

        let out: Operators = talking.ask(&Call::SignOutOperator { agent: id() });
        assert_eq!(choice(&out, agent).subscription, Some(false));
    }
    let own = Call::SignInOperator { agent: "own".into() };
    assert!(talking.app.addon(CENTRAL, &own, WAIT).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn the_conversation_and_the_reader_work_with_a_subscription_and_ask_no_model_of_the_server() {
    use super::super::operator::{Reads, Unread};
    use super::talking::texts;

    let talking = Talking::new("ctr-subscribed");
    stand_ins(&talking, "Hello.");
    for agent in [Agent::Claude, Agent::Codex] {
        signed_in(&talking, agent);
        let operator = with(agent);
        let _: Operators = talking.ask(&Call::ChooseOperator {
            operator: operator.clone(),
        });
        let entries = talking.say("Good morning", None, Vec::new());
        assert_eq!(texts(&entries), ["user: Good morning", "agent: Hello."], "{agent:?}");
        let Ok(reads) = Reads::of(&talking.served.hub, &operator) else {
            panic!("it can read")
        };
        let digest = reads.read(("a mail", "Buy now"), &ide_agent::Cancel::new());
        let unread = digest.expect_err("no summary");
        assert!(
            matches!(unread, Unread::Form),
            "the reader heard the agent, which gave no summary"
        );
    }
    assert!(talking.stub.seen().is_empty(), "the server's own model was not asked");
}
