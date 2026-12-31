//! The central agent with the normal sign-in of its agent: it is offered once there is one, and the conversation and the
//! reader work with it. The agent is a stand-in in a real hull, which macOS always has.

use ide_central::wire::{Operator, OperatorChoice, Operators};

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

/// Puts stand-ins for all agents in place, which answer every prompt with `answer`, and say that they are signed in
/// while the file of their name in `signed-in` is there.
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
        let signed = match agent {
            Agent::Claude => r#"{"loggedIn": true, "authMethod": "claude.ai"}"#,
            Agent::Codex => "Logged in using ChatGPT",
            Agent::OpenCode => r#"[{"id": "openai", "connections": [{"type": "credential", "method": "oauth"}]}]"#,
        };
        let mark = mark(talking, agent);
        let script = format!(
            "#!/bin/sh\ncase \"$*\" in\n\
             --version) echo '{said}'; exit;;\n\
             'auth status' | 'login status' | auth\\ list*) [ -f '{}' ] && echo '{signed}'; exit;;\n\
             esac\ncat >/dev/null\necho '{answer}'\n",
            mark.display()
        );
        ide_core::testing::script(&bin, agent.command(), &script);
    }
    talking.served.hub.connectors().agents.assume(&bin);
}

fn mark(talking: &Talking, agent: Agent) -> std::path::PathBuf {
    let folder = talking.served.dir.path().join("signed-in");
    std::fs::create_dir_all(&folder).expect("a folder");
    folder.join(agent.command())
}

/// As if the user had signed `agent` in, for threads as well.
fn signed_in(talking: &Talking, agent: Agent) {
    std::fs::write(mark(talking, agent), "").expect("a mark");
}

fn with(agent: Agent) -> Operator {
    Operator {
        agent: agent.command().into(),
        model: format!("subscription/{}/", agent.command()),
    }
}

#[test]
fn every_agent_is_chosen_once_it_is_signed_in_as_for_threads() {
    let talking = Talking::new("ctr-logins");
    stand_ins(&talking, "Hello.");
    for agent in [Agent::Claude, Agent::Codex, Agent::OpenCode] {
        let operators: Operators = talking.ask(&Call::Operators {});
        let offered = choice(&operators, agent);
        assert_eq!(offered.subscription, Some(false));
        assert!(offered.hint.expect("what to do").contains(" login"));
        let operator = with(agent);
        let choose = Call::ChooseOperator {
            operator: operator.clone(),
        };
        assert!(talking.app.addon(CENTRAL, &choose, WAIT).is_err(), "not signed in");

        signed_in(&talking, agent);
        let operators: Operators = talking.ask(&Call::Operators {});
        let offered = choice(&operators, agent);
        assert_eq!(
            (offered.subscription, &offered.refused, &offered.hint),
            (Some(true), &None, &None)
        );
        assert_eq!(offered.models[0], operator.model);
        assert!(operators.models.iter().any(|model| model.id == operator.model));
        let chosen: Operators = talking.ask(&choose);
        assert_eq!(chosen.chosen, Some(operator));
    }
    // An app of before still asks for these.
    let agent = || "claude".to_owned();
    for call in [
        Call::SignInOperator { agent: agent() },
        Call::SignOutOperator { agent: agent() },
        Call::SignInOperator { agent: "own".into() },
    ] {
        assert!(talking.app.addon(CENTRAL, &call, WAIT).is_err());
    }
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
