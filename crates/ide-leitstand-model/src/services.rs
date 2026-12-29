//! The connected services of a single agent's order (docs/phase-42.md, E617) as its views show them: what it may read,
//! what was read over which connection, and why an order gets none.

use ide_factory::Order;
use ide_factory::services::{NoServices, OrderServices, ServiceRead};
use serde::{Deserialize, Serialize};
use splat_i18n::{t, tf};

pub use ide_factory::services::{MOST_USES, ServiceUse};

/// The connected services of an order that has any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Services {
    /// The agent that works, by the name of its program.
    pub agent: String,
    /// What was read, by connection in the order they were first read.
    #[serde(default)]
    pub reads: Vec<ReadOver>,
    /// The name of the other server the order came from, which may read none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<String>,
}

/// What was read over one connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadOver {
    pub connection: String,
    pub actions: Vec<ReadWith>,
}

/// How often one action of a connection was read with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadWith {
    pub action: String,
    pub times: usize,
    /// How many of them the service did not answer.
    #[serde(default, skip_serializing_if = "is_none")]
    pub failed: usize,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde hands the field by reference")]
fn is_none(count: &usize) -> bool {
    *count == 0
}

impl Services {
    pub(crate) fn of(order: &Order) -> Option<Services> {
        let services = order.options().services.as_deref()?;
        Some(Services {
            agent: services.agent.clone(),
            reads: grouped(order.reads()),
            elsewhere: (order.options().elsewhere.as_ref()).map(|elsewhere| elsewhere.name.clone()),
        })
    }

    /// What was read, a line for each connection; one line that says so where nothing was.
    pub fn lines(&self) -> Vec<String> {
        if let Some(server) = &self.elsewhere {
            return vec![tf(
                "Der Auftrag kommt von {}. Der Agent arbeitet in abgeschotteter Umgebung und ohne verbundene Dienste.",
                &[server],
            )];
        }
        if self.reads.is_empty() {
            return vec![t("Der Agent hat nichts aus den verbundenen Diensten gelesen.").into()];
        }
        self.reads.iter().map(ReadOver::line).collect()
    }
}

impl ReadOver {
    /// As "Zammad: Tickets auflisten (3-mal), Ticket lesen".
    fn line(&self) -> String {
        let actions: Vec<String> = self.actions.iter().map(ReadWith::words).collect();
        format!("{}: {}", self.connection, actions.join(", "))
    }
}

impl ReadWith {
    fn words(&self) -> String {
        let times = self.times.to_string();
        match (self.times, self.failed) {
            (1, 0) => self.action.clone(),
            (1, _) => tf("{} (ohne Antwort)", &[&self.action]),
            (_, 0) => tf("{} ({}-mal)", &[&self.action, &times]),
            (_, failed) => tf(
                "{} ({}-mal, davon {} ohne Antwort)",
                &[&self.action, &times, &failed.to_string()],
            ),
        }
    }
}

fn grouped(reads: &[ServiceRead]) -> Vec<ReadOver> {
    let mut over: Vec<ReadOver> = Vec::new();
    for read in reads {
        let at = over.iter().position(|one| one.connection == read.connection);
        let at = at.unwrap_or_else(|| {
            over.push(ReadOver {
                connection: read.connection.clone(),
                actions: Vec::new(),
            });
            over.len() - 1
        });
        let actions = &mut over[at].actions;
        let failed = usize::from(read.failed);
        match actions.iter_mut().find(|one| one.action == read.action) {
            Some(with) => {
                with.times += 1;
                with.failed += failed;
            }
            None => actions.push(ReadWith {
                action: read.action.clone(),
                times: 1,
                failed,
            }),
        }
    }
    over
}

/// Why an order gets no connected services, as the user reads it.
pub fn refusal(why: NoServices) -> &'static str {
    match why {
        NoServices::NotSingle => t("Verbundene Dienste liest nur ein Auftrag für einen einzelnen Agenten."),
        NoServices::ForeignText => {
            t("Dieser Auftrag stammt nicht von dir allein und bekommt deshalb keine verbundenen Dienste.")
        }
        NoServices::Elsewhere => t("Ein Auftrag von einem anderen Server bekommt keine verbundenen Dienste."),
        NoServices::Incomplete => {
            t("Wähle für die verbundenen Dienste einen Agenten, ein Modell und höchstens zwölf Aktionen.")
        }
        NoServices::NotAgreed => t("Du hast die verbundenen Dienste dieses Auftrags noch nicht bestätigt."),
    }
}

/// The name of an agent the user knows by its program.
pub fn agent_title(agent: &str) -> String {
    match agent {
        "claude" => "Claude Code".into(),
        "codex" => "Codex".into(),
        "opencode" => "OpenCode".into(),
        other => other.into(),
    }
}

/// `services` where something was chosen; one without any action counts as none.
pub(crate) fn chosen(services: Option<OrderServices>) -> Option<OrderServices> {
    services.filter(|services| !services.uses.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(connection: &str, action: &str, failed: bool) -> ServiceRead {
        ServiceRead {
            connection: connection.into(),
            action: action.into(),
            failed,
        }
    }

    #[test]
    fn what_was_read_is_grouped_by_connection_and_counted() {
        let services = Services {
            agent: "claude".into(),
            reads: grouped(&[
                read("Zammad", "Tickets", false),
                read("Sentry", "Fehler", true),
                read("Zammad", "Tickets", true),
                read("Zammad", "Ticket", false),
            ]),
            elsewhere: None,
        };
        let lines = services.lines();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].starts_with("Zammad: Tickets (2") && lines[0].ends_with(", Ticket"),
            "{lines:?}"
        );
        assert!(lines[1].starts_with("Sentry: Fehler ("), "{lines:?}");
        let none = Services {
            reads: Vec::new(),
            ..services
        };
        assert_eq!(none.lines().len(), 1, "nothing read is said too");
        let given = Services {
            elsewhere: Some("evo".into()),
            ..none
        };
        assert!(given.lines()[0].contains("evo"), "the user sees whose order it is");
    }
}
