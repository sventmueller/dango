//! The connected services of an automation (docs/phase-42.md, E615, E616, E618, E665): what the user chose beforehand,
//! as nobody is there at night to be asked. In a session its agent works as in any thread and uses these sources
//! without a question; a model of the server reads them and its project and changes nothing. The fixed steps come after
//! either, which words their text alone.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The agents besides the app's own that can work in a limited session.
pub const LIMITED_AGENTS: [&str; 3] = ["claude", "codex", "opencode"];

/// The most sources and the most steps of one automation.
pub const MOST_USES: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connected {
    /// What its agent is asked to do.
    pub text: String,
    /// The agent that works. In a session any of the server's catalogue; else one of [`LIMITED_AGENTS`], which gets its
    /// sources beforehand, each called with the fixed arguments alone, or the app's own without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The permission mode of a session, as [`crate::Work::Prompt`] has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// The server's model that does it; empty for a session, whose agent has its own sign-in.
    pub model: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<Step>,
}

/// A reading action its agent may call. Outside a session one that brings strangers' text is called by the server
/// instead, with `arguments` alone, and the agent gets no more than a summary of each entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// The id of the connection.
    pub connection: String,
    pub action: String,
    /// The arguments the user fixed, which no agent changes.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub arguments: Map<String, Value>,
    /// Has the automation run only once this source has something new, which the run then gets.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub news: bool,
}

/// A writing action the server carries out once after the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// The id of the connection.
    pub connection: String,
    pub action: String,
    /// The arguments the user fixed, among them who gets it.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub arguments: Map<String, Value>,
    /// The argument that takes the text of the run.
    pub text: String,
    /// Carries it out even where the run found nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub always: bool,
}

/// What tells a step from others, wherever it stands among them: what it does with what the user fixed, and how many
/// alike stand before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepPrint {
    connection: String,
    action: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    arguments: Map<String, Value>,
    #[serde(default)]
    before: usize,
}

impl Connected {
    /// The prints of its steps, in their order.
    pub fn prints(&self) -> Vec<StepPrint> {
        let mut prints: Vec<StepPrint> = Vec::new();
        for step in &self.steps {
            let is_alike = |print: &&StepPrint| {
                (&print.connection, &print.action, &print.arguments)
                    == (&step.connection, &step.action, &step.arguments)
            };
            let before = prints.iter().filter(is_alike).count();
            prints.push(StepPrint {
                connection: step.connection.clone(),
                action: step.action.clone(),
                arguments: step.arguments.clone(),
                before,
            });
        }
        prints
    }

    /// Whether a model of the server can do it.
    pub fn is_valid(&self) -> bool {
        let known = (self.agent.as_deref()).is_none_or(|agent| LIMITED_AGENTS.contains(&agent));
        known && !self.model.trim().is_empty() && self.uses_fit()
    }

    /// Whether an agent can do it in a session.
    pub fn is_session(&self) -> bool {
        let named = (self.agent.as_deref()).is_some_and(|agent| !agent.trim().is_empty());
        named && self.model.is_empty() && self.uses_fit()
    }

    fn uses_fit(&self) -> bool {
        let named = |names: [&str; 2]| names.iter().all(|name| !name.trim().is_empty());
        let sources = self.sources.iter().all(|one| named([&one.connection, &one.action]));
        let steps = (self.steps.iter()).all(|step| {
            named([&step.connection, &step.action])
                && !step.text.trim().is_empty()
                && !step.arguments.contains_key(&step.text)
        });
        self.sources.iter().filter(|source| source.news).count() <= 1
            && !(self.sources.is_empty() && self.steps.is_empty())
            && self.sources.len() <= MOST_USES
            && self.steps.len() <= MOST_USES
            && sources
            && steps
    }

    /// The place of the source whose news it waits for.
    pub fn watched(&self) -> Option<usize> {
        self.sources.iter().position(|source| source.news)
    }

    /// Every action it uses, as connection and action.
    pub fn uses(&self) -> impl Iterator<Item = (&str, &str)> {
        let sources = self.sources.iter().map(|one| (&*one.connection, &*one.action));
        sources.chain(self.steps.iter().map(|one| (&*one.connection, &*one.action)))
    }
}

/// What became of a step of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sent {
    Done,
    /// It was a trial run, which only shows what would have left.
    Shown,
    /// The service refused it or was not reached, so nothing left.
    Failed,
    /// Nobody knows whether it arrived; it is never repeated by itself. Kept before each sending.
    #[serde(other)]
    Unclear,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SentStep {
    /// The name of the connection.
    pub connection: String,
    pub action: String,
    pub sent: Sent,
    /// What the service said against it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// What would have left, for a trial run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_step_never_lets_the_agent_word_what_the_user_fixed() {
        let step = Step {
            connection: "c".into(),
            action: "post".into(),
            arguments: Map::from_iter([("channel".into(), json!("#ops"))]),
            text: "body".into(),
            always: false,
        };
        let mut work = Connected {
            text: "Sum up".into(),
            agent: None,
            mode: None,
            model: "m".into(),
            sources: Vec::new(),
            steps: vec![step],
        };
        assert!(work.is_valid());
        work.steps[0].text = "channel".into();
        assert!(!work.is_valid());
        work.steps.clear();
        assert!(!work.is_valid(), "one without services is a plain prompt");
    }

    #[test]
    fn a_session_has_an_agent_and_no_model_of_the_server() {
        let source = Source {
            connection: "c".into(),
            action: "list".into(),
            arguments: Map::new(),
            news: true,
        };
        let session = Connected {
            text: "Sum up".into(),
            agent: Some("gemini".into()),
            mode: None,
            model: String::new(),
            sources: vec![source],
            steps: Vec::new(),
        };
        assert!(session.is_session() && !session.is_valid());
        let work = crate::Work::Session(session.clone());
        assert!(work.is_valid() && work.needs_consent() && !crate::Work::Connected(session.clone()).is_valid());
        let kept: crate::Work = serde_json::from_str(&serde_json::to_string(&work).unwrap()).unwrap();
        assert_eq!(kept, work);
        for unfit in [
            Connected {
                agent: None,
                ..session.clone()
            },
            Connected {
                model: "m".into(),
                ..session.clone()
            },
            Connected {
                sources: Vec::new(),
                ..session
            },
        ] {
            assert!(!unfit.is_session());
        }
    }
}
