//! What an automation's agent may do with the connected services without a question (docs/phase-42.md, E665): what the
//! user chose for it beforehand, and what they allowed it for good.

use ide_automations::{Automation, Source};
use ide_connectors::desk::{Desk, Wanted};
use ide_connectors::recipe::Class;
use ide_connectors::rights::{Ask, Automated, Role, Setting, ask};

/// An automation as its agent works for it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Own {
    /// None where nothing can be allowed it for good.
    pub(crate) automation: Option<Automated>,
    /// The sources the user chose, each with the mark they agreed to.
    pub(crate) sources: Vec<(Source, String)>,
    /// Whether it only shows what it would do, so the user is asked again for what they allowed for good.
    pub(crate) trial: bool,
}

impl Own {
    pub(crate) fn of(automation: &Automation, chosen: &[String], trial: bool) -> Own {
        let sources = automation
            .work
            .services()
            .map(|services| services.sources.iter().cloned());
        Own {
            automation: automated(automation),
            sources: sources.into_iter().flatten().zip(chosen.iter().cloned()).collect(),
            trial,
        }
    }

    /// Whether the user chose `wanted` for it beforehand: a source called with what they fixed. Text that could carry
    /// something private to others is asked for unless they fixed all of it.
    pub(crate) fn chose(&self, wanted: &Wanted) -> bool {
        let used = &wanted.used;
        if used.class != Class::Read && used.setting != Setting::Reads {
            return false;
        }
        let mark = wanted.mark();
        let is_fixed = |source: &Source| {
            let mut fixed = source.arguments.iter();
            fixed.all(|(name, value)| wanted.arguments.get(name) == Some(value))
        };
        let mut chosen = (self.sources.iter()).filter(|(source, chosen)| {
            source.connection == wanted.connection.id && *chosen == mark && is_fixed(source)
        });
        match ask(Role::Automation, used) {
            Ask::Never | Ask::Once(_) => chosen.next().is_some(),
            Ask::EveryTime if used.setting != Setting::Asks => {
                let count = wanted.arguments.as_object().map_or(0, serde_json::Map::len);
                chosen.any(|(source, _)| source.arguments.len() == count)
            }
            Ask::EveryTime | Ask::Refused(_) => false,
        }
    }

    /// Whether the user allowed it `wanted` for good.
    pub(crate) fn may(&self, desk: &Desk, wanted: &Wanted) -> bool {
        !self.trial && (self.automation.as_ref()).is_some_and(|one| desk.allows(&wanted.permit_automation(one)))
    }
}

/// `automation` as a permit names it, which ends with any change of what it does and where.
pub(crate) fn automated(automation: &Automation) -> Option<Automated> {
    let whole = serde_json::to_string(&(&automation.workspace, &automation.work)).ok()?;
    Some(Automated {
        id: automation.id.clone(),
        name: automation.name.clone(),
        mark: ide_connectors::recipe::mark(&whole),
    })
}
