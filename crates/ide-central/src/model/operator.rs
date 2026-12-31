//! Who may answer in the conversation, as the two menus offer it: an agent and one of the models it can work with.

use crate::wire::{Operator, OperatorChoice, Operators};

/// An entry of the menu of agents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentLine {
    pub id: String,
    pub name: String,
    /// Why it cannot be picked, or not with its sign-in; one the server offers without a model has none it can work
    /// with.
    pub refused: Option<String>,
    pub can: bool,
}

/// What the menus offer, and what is picked in them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offered {
    pub agents: Vec<AgentLine>,
    /// Those the picked agent works with, by id and name.
    pub models: Vec<(String, String)>,
    /// None while no agent can answer.
    pub picked: Option<Operator>,
}

fn can(agent: &OperatorChoice) -> bool {
    agent.refused.is_none() && !agent.models.is_empty()
}

/// `agent` with `model` where it has that one, else with its first.
fn with_model(agent: &OperatorChoice, model: Option<&str>) -> Option<Operator> {
    let kept = model.filter(|model| agent.models.iter().any(|id| id == model));
    let model = kept.map(str::to_owned).or_else(|| agent.models.first().cloned())?;
    can(agent).then(|| Operator {
        agent: agent.id.clone(),
        model,
    })
}

impl Offered {
    /// What `operators` offer; `pending` is what the user picked and has not confirmed yet.
    pub fn of(operators: &Operators, pending: Option<&Operator>) -> Offered {
        let fits = |wanted: Option<&Operator>| {
            let wanted = wanted?;
            let agent = operators.agents.iter().find(|agent| agent.id == wanted.agent)?;
            with_model(agent, Some(&wanted.model))
        };
        let first = || operators.agents.iter().find_map(|agent| with_model(agent, None));
        let picked = fits(pending)
            .or_else(|| fits(operators.chosen.as_ref()))
            .or_else(|| fits(operators.suggested.as_ref()))
            .or_else(first);
        let agent = picked.as_ref().and_then(|picked| find(operators, &picked.agent));
        let models = agent.map(|agent| {
            let named = |id: &String| operators.models.iter().find(|model| model.id == *id);
            let known = agent.models.iter().filter_map(named);
            known
                .map(|model| (model.id.clone(), title(&model.name, &model.model)))
                .collect()
        });
        Offered {
            agents: (operators.agents.iter())
                .map(|agent| AgentLine {
                    id: agent.id.clone(),
                    name: agent.name.clone(),
                    refused: agent.refused.clone().or_else(|| agent.hint.clone()),
                    can: can(agent),
                })
                .collect(),
            models: models.unwrap_or_default(),
            picked,
        }
    }

    /// The place of the picked agent in its menu, and of its model in the other one.
    pub fn places(&self) -> (Option<usize>, Option<usize>) {
        let Some(picked) = &self.picked else {
            return (None, None);
        };
        (
            self.agents.iter().position(|agent| agent.id == picked.agent),
            self.models.iter().position(|(id, _)| *id == picked.model),
        )
    }
}

fn find<'a>(operators: &'a Operators, id: &str) -> Option<&'a OperatorChoice> {
    operators.agents.iter().find(|agent| agent.id == id)
}

/// The agent at `place` of the menu with the model of `now` where it has that one.
pub fn turned(operators: &Operators, place: usize, now: Option<&Operator>) -> Option<Operator> {
    let agent = operators.agents.get(place)?;
    with_model(agent, now.map(|now| now.model.as_str()))
}

/// The service and its model, unless the service's name says it already.
fn title(service: &str, model: &str) -> String {
    if model.is_empty() || service.contains(model) {
        service.to_owned()
    } else {
        format!("{service} · {model}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::OfferedModel;

    fn operator(agent: &str, model: &str) -> Operator {
        Operator {
            agent: agent.into(),
            model: model.into(),
        }
    }

    fn operators() -> Operators {
        let agent = |id: &str, refused: Option<&str>, models: &[&str]| OperatorChoice {
            id: id.into(),
            name: id.to_uppercase(),
            refused: refused.map(str::to_owned),
            models: models.iter().map(|id| (*id).to_owned()).collect(),
            subscription: None,
            hint: None,
        };
        let model = |id: &str| OfferedModel {
            id: id.into(),
            name: "Local".into(),
            model: id.into(),
        };
        Operators {
            chosen: None,
            suggested: None,
            agents: vec![
                agent("own", None, &["a", "b"]),
                agent("claude", None, &["b"]),
                agent("codex", Some("too old"), &["a"]),
                agent("bare", None, &[]),
            ],
            models: vec![model("a"), model("b")],
        }
    }

    #[test]
    fn the_suggestion_comes_first_and_the_users_pick_before_it() {
        let mut offers = operators();
        assert_eq!(Offered::of(&offers, None).picked, Some(operator("own", "a")));
        offers.suggested = Some(operator("claude", "b"));
        let offered = Offered::of(&offers, None);
        assert_eq!(offered.places(), (Some(1), Some(0)));
        assert_eq!(offered.models, [("b".to_owned(), "Local · b".to_owned())]);
        let picked = operator("own", "b");
        assert_eq!(Offered::of(&offers, Some(&picked)).picked, Some(picked));
    }

    #[test]
    fn what_cannot_answer_is_never_picked() {
        let mut offers = operators();
        offers.chosen = Some(operator("codex", "a"));
        assert_eq!(Offered::of(&offers, None).picked, Some(operator("own", "a")));
        assert_eq!(turned(&offers, 2, None), None);
        assert_eq!(turned(&offers, 3, None), None);
        let can: Vec<bool> = Offered::of(&offers, None)
            .agents
            .iter()
            .map(|agent| agent.can)
            .collect();
        assert_eq!(can, [true, true, false, false]);
        offers.agents.iter_mut().for_each(|agent| agent.models.clear());
        assert_eq!(Offered::of(&offers, None).places(), (None, None));
    }

    #[test]
    fn another_agent_keeps_the_model_where_it_can() {
        let offers = operators();
        assert_eq!(
            turned(&offers, 1, Some(&operator("own", "b"))),
            Some(operator("claude", "b"))
        );
        assert_eq!(
            turned(&offers, 1, Some(&operator("own", "a"))),
            Some(operator("claude", "b"))
        );
    }
}
