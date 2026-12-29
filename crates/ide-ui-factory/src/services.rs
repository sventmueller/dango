//! What a single agent's order can read from connected services (docs/phase-42.md, E617), as its draft offers it: only
//! actions that read and take neither free text nor an address, and only agents that proved their closed environment.

use ide_connectors::recipe::{Class, Field};
use ide_connectors::rights::{Marks, Setting, Use, in_order};
use ide_connectors::wire::{ActionView, Kind, LimitedAgent, Listed, ServerModel, State};
use ide_connectors::{address, own};
use ide_factory::services::{MOST_USES, OrderServices, ServiceUse};
use splat_i18n::{t, tf};

use crate::model::services::agent_title;

/// What the server offers the project's orders.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Offer {
    pub agents: Vec<LimitedAgent>,
    pub models: Vec<ServerModel>,
    /// The connections of the project, each with its actions.
    pub connections: Vec<(Listed, Vec<ActionView>)>,
}

/// An action of a connection, as the sheet lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Choice {
    pub(crate) action: ServiceUse,
    pub(crate) title: String,
    pub(crate) about: String,
    /// Why an order cannot use it; none where it can.
    pub(crate) refused: Option<&'static str>,
}

/// The most of a service's description a choice shows.
const ABOUT: usize = 160;

fn fits(action: &ActionView) -> bool {
    let used = Use {
        class: action.class,
        reach: Field::Plain,
        target: String::new(),
        setting: action.setting,
        context: Marks::default(),
    };
    action.wordless && in_order(&used).is_ok()
}

/// Why no order can use `action` of a connection of `kind`; none where one can.
fn refusal(kind: &Kind, action: &ActionView) -> Option<&'static str> {
    if fits(action) {
        return None;
    }
    Some(match (action.setting, action.class) {
        (Setting::Off, _) => t("In den Einstellungen ausgeschaltet."),
        (Setting::Asks, _) => t("Fragt dich vor jeder Nutzung. Darauf kann ein Auftrag nicht warten."),
        (Setting::Usual, Class::Write | Class::Delete) => t("Ändert oder sendet etwas. Aufträge lesen nur."),
        _ if own::statement(kind, &action.name).is_some() => {
            t("Braucht eine SQL-Anweisung. In einem Auftrag darf der Agent keine schreiben.")
        }
        _ => t("Braucht freien Text oder eine Adresse. In einem Auftrag darf der Agent beides nicht senden."),
    })
}

fn title<'a>(kind: &Kind, action: &'a ActionView) -> &'a str {
    own::title(kind, &action.name, action.title.as_deref())
}

fn start(about: &str) -> String {
    let line = about.trim().lines().next().unwrap_or_default();
    match line.char_indices().nth(ABOUT) {
        Some((end, _)) => format!("{} …", line.get(..end).unwrap_or_default().trim_end()),
        None => line.to_owned(),
    }
}

impl Offer {
    /// The connections by name with their actions, those an order can use first.
    pub(crate) fn choices(&self) -> Vec<(&str, Vec<Choice>)> {
        let connections = self.connections.iter().map(|(listed, actions)| {
            let choices = actions.iter().map(|action| Choice {
                action: ServiceUse {
                    connection: listed.id.clone(),
                    action: action.name.clone(),
                },
                title: title(&listed.kind, action).to_owned(),
                about: start(own::about(&listed.kind, &action.name, &action.description)),
                refused: refusal(&listed.kind, action),
            });
            let mut choices: Vec<_> = choices.collect();
            choices.sort_by_key(|choice| choice.refused.is_some());
            (listed.name.as_str(), choices)
        });
        connections.filter(|(_, choices)| !choices.is_empty()).collect()
    }

    pub(crate) fn agent(&self, id: &str) -> Option<&LimitedAgent> {
        self.agents.iter().find(|agent| agent.id == id)
    }

    /// Why `agent` cannot take an order now; `None` where it can.
    pub(crate) fn refused(agent: &LimitedAgent) -> Option<String> {
        let models =
            || t("Auf dem Server ist kein Modell eingerichtet, mit dem dieser Agent arbeiten kann.").to_owned();
        (agent.refused.clone()).or_else(|| agent.models.is_empty().then(models))
    }

    /// The models `agent` can work with.
    pub(crate) fn models_of(&self, agent: &str) -> Vec<&ServerModel> {
        let fits = self
            .agent(agent)
            .map(|agent| agent.models.as_slice())
            .unwrap_or_default();
        self.models.iter().filter(|model| fits.contains(&model.id)).collect()
    }

    /// The first agent that can take an order, with its first model.
    pub(crate) fn usual(&self) -> OrderServices {
        let able = self.agents.iter().find(|agent| Offer::refused(agent).is_none());
        let agent = able.map(|agent| agent.id.clone()).unwrap_or_default();
        let model = self.models_of(&agent).first().map(|model| model.id.clone());
        OrderServices {
            model: model.unwrap_or_default(),
            agent,
            ..OrderServices::default()
        }
    }

    /// What keeps an order with `services` from starting; `None` where nothing does.
    pub(crate) fn problem(&self, services: &OrderServices) -> Option<String> {
        let Some(agent) = self.agent(&services.agent) else {
            return Some(t("Wähle einen Agenten.").to_owned());
        };
        if let Some(why) = Offer::refused(agent) {
            return Some(format!("{}: {why}", agent_title(&agent.id)));
        }
        if !agent.models.contains(&services.model) {
            return Some(t("Wähle ein Modell.").to_owned());
        }
        if services.uses.is_empty() {
            return Some(t("Wähle mindestens eine Aktion.").to_owned());
        }
        if services.uses.len() > MOST_USES {
            return Some(tf("Wähle höchstens {} Aktionen.", &[&MOST_USES.to_string()]));
        }
        services.uses.iter().find_map(|one| self.trouble(one))
    }

    fn trouble(&self, used: &ServiceUse) -> Option<String> {
        let found = self.connections.iter().find(|(listed, _)| listed.id == used.connection);
        let Some((listed, actions)) = found else {
            return Some(t("Eine gewählte Verbindung gibt es auf dem Server nicht mehr.").to_owned());
        };
        if listed.state == State::SignIn {
            return Some(tf("Bei „{}“ ist die Anmeldung abgelaufen.", &[&listed.name]));
        }
        let action = actions.iter().find(|action| action.name == used.action);
        (!action.is_some_and(fits)).then(|| {
            let title = action.map_or(used.action.as_str(), |action| title(&listed.kind, action));
            tf(
                "„{}“ von „{}“ steht Aufträgen nicht mehr offen.",
                &[title, &listed.name],
            )
        })
    }

    /// What `services` read, a line for each connection, as "Zammad: Tickets auflisten, Ticket lesen".
    pub(crate) fn lines(&self, services: &OrderServices) -> Vec<String> {
        let mut lines: Vec<(&str, String)> = Vec::new();
        for used in &services.uses {
            let found = self.connections.iter().find(|(listed, _)| listed.id == used.connection);
            let named = found.and_then(|(listed, actions)| {
                let action = actions.iter().find(|action| action.name == used.action)?;
                Some(title(&listed.kind, action))
            });
            let action = named.unwrap_or(&used.action);
            match lines.iter_mut().find(|(id, _)| *id == used.connection) {
                Some((_, line)) => {
                    line.push_str(", ");
                    line.push_str(action);
                }
                None => {
                    let name = found.map_or(t("Unbekannte Verbindung"), |(listed, _)| listed.name.as_str());
                    lines.push((&used.connection, format!("{name}: {action}")));
                }
            }
        }
        lines.into_iter().map(|(_, line)| line).collect()
    }

    /// Who works and who gets what is read.
    pub(crate) fn worker(&self, services: &OrderServices) -> String {
        let agent = agent_title(&services.agent);
        match self.models.iter().find(|model| model.id == services.model) {
            Some(model) => tf(
                "{} arbeitet mit {}. Was er liest, geht an {}.",
                &[&agent, &model.model, address::host_of(&model.address)],
            ),
            None => agent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(name: &str, class: Class, setting: Setting, wordless: bool) -> ActionView {
        ActionView {
            name: name.into(),
            title: None,
            description: "Lists what is open.\nMore.".into(),
            class,
            judged: true,
            setting,
            schema: Default::default(),
            foreign: false,
            trigger: None,
            wordless,
            wordings: std::collections::BTreeMap::new(),
        }
    }

    fn offer() -> Offer {
        let listed = Listed {
            id: "c1".into(),
            name: "Tracker".into(),
            address: "https://tracker.example".into(),
            kind: ide_connectors::wire::Kind::default(),
            recipe: None,
            checked: false,
            state: State::Connected,
            projects: None,
            hold: None,
        };
        let model = ServerModel {
            id: "m1".into(),
            name: "Local".into(),
            kind: "ollama".into(),
            address: "http://localhost:1/v1".into(),
            model: "small".into(),
        };
        let agent = |id: &str, refused: Option<&str>, models: &[&str]| LimitedAgent {
            id: id.into(),
            name: id.into(),
            refused: refused.map(str::to_owned),
            models: models.iter().map(|&id| id.to_owned()).collect(),
        };
        Offer {
            agents: vec![
                agent("claude", None, &[]),
                agent("codex", Some("not measured"), &["m1"]),
                agent("opencode", None, &["m1"]),
            ],
            models: vec![model],
            connections: vec![(
                listed,
                vec![
                    action("list", Class::Read, Setting::Usual, true),
                    action("search", Class::Read, Setting::Usual, false),
                    action("post", Class::Write, Setting::Usual, true),
                    action("own", Class::Write, Setting::Reads, true),
                    action("asks", Class::Read, Setting::Asks, true),
                    action("off", Class::Read, Setting::Off, true),
                ],
            )],
        }
    }

    fn chosen(agent: &str, action: &str) -> OrderServices {
        OrderServices {
            agent: agent.into(),
            model: "m1".into(),
            uses: vec![ServiceUse {
                connection: "c1".into(),
                action: action.into(),
            }],
            agreed: String::new(),
        }
    }

    #[test]
    fn only_what_reads_without_free_text_and_without_a_question_can_be_chosen() {
        let offer = offer();
        let choices = offer.choices();
        let (open, refused): (Vec<_>, Vec<_>) = choices[0].1.iter().partition(|choice| choice.refused.is_none());
        let names = |choices: &[&Choice]| {
            let names = choices.iter().map(|choice| choice.action.action.clone());
            names.collect::<Vec<_>>()
        };
        assert_eq!((choices.len(), names(&open)), (1, vec!["list".into(), "own".into()]));
        assert_eq!(names(&refused), ["search", "post", "asks", "off"]);
        assert_eq!(names(&choices[0].1.iter().take(2).collect::<Vec<_>>()), names(&open));
        let mut reasons: Vec<_> = refused.iter().filter_map(|choice| choice.refused).collect();
        reasons.dedup();
        assert_eq!(reasons.len(), 4, "each has a reason of its own");
        assert_eq!(choices[0].1[0].about, "Lists what is open.");
    }

    #[test]
    fn a_database_offers_what_needs_no_statement_and_says_so_of_the_rest() {
        let mut offer = offer();
        let (listed, actions) = &mut offer.connections[0];
        listed.kind = Kind::Database;
        *actions = vec![
            action("query", Class::Read, Setting::Usual, false),
            action("list_tables", Class::Read, Setting::Usual, true),
        ];
        let choices = offer.choices().remove(0).1;
        assert!(choices[0].refused.is_none() && choices[0].title != "list_tables");
        assert!(choices[1].refused.unwrap().contains("SQL"));
        assert!(!offer.lines(&chosen("opencode", "list_tables"))[0].contains("list_tables"));
    }

    #[test]
    fn an_agent_that_cannot_take_the_order_says_why() {
        let offer = offer();
        assert_eq!(offer.usual().agent, "opencode");
        assert_eq!(offer.problem(&chosen("opencode", "list")), None);
        let refused = offer.problem(&chosen("codex", "list")).unwrap();
        assert!(refused.contains("not measured"), "{refused}");
        assert!(offer.problem(&chosen("claude", "list")).is_some(), "no model fits it");
    }

    #[test]
    fn what_is_gone_or_closed_to_orders_keeps_the_draft_back() {
        let offer = offer();
        for action in ["search", "post", "asks", "off", "gone"] {
            assert!(offer.problem(&chosen("opencode", action)).is_some(), "{action}");
        }
        let mut other = chosen("opencode", "list");
        other.uses[0].connection = "c2".into();
        assert!(offer.problem(&other).is_some());
        let mut much = chosen("opencode", "list");
        much.uses = vec![much.uses[0].clone(); MOST_USES + 1];
        assert!(offer.problem(&much).is_some());
    }

    #[test]
    fn the_choice_reads_by_connection_and_names_who_gets_it() {
        let offer = offer();
        let mut services = chosen("opencode", "list");
        services.uses.push(chosen("opencode", "own").uses.remove(0));
        assert_eq!(offer.lines(&services), ["Tracker: list, own"]);
        let worker = offer.worker(&services);
        assert!(worker.contains("localhost:1") && !worker.contains("/v1"), "{worker}");
    }
}
