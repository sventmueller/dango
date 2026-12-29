//! The services connected here, as agents of another server use them (E644): nothing but reading without a word of
//! their own lasts, everything else is the user's to allow each time, in a [card](super::cards) of this server.

use std::sync::{Arc, Weak};

use ide_connectors::desk::{Desk, NotUsed, Wanted};
use ide_connectors::mcp;
use ide_connectors::recipe::Class;
use ide_connectors::rights::{self, Ask, Marks, Role, Setting};
use ide_core::Cancel;
use ide_peering::wire::{Action, Claim, Offer, Offers, Part, Right, Served, Services};
use ide_server_cloud::catalogue;
use ide_wire::capability::CONNECTORS;
use ide_wire::{Refusal, refusal};
use splat_i18n::{t, tf};

use super::cards::{self, Card, Said};
use super::talk::not_allowed;
use super::{granted, name_of, projects_of, still_may};
use crate::hub::Hub;
use crate::linked::works;

/// The most bytes of an answer that go to another server.
const LARGEST: usize = 8 * 1024 * 1024;

/// What `server` may have done here, with what it needs to ask for it.
pub(super) fn offers(hub: &Hub, server: &str, claim: Option<&Claim>) -> Result<Offers, Refusal> {
    let of = |right: Right| granted(hub, server, &right, claim);
    let (work, unasked, connectors) = (of(Right::Work)?, of(Right::Orders)?, of(Right::Connectors)?);
    let agents: Vec<String> = if work.is_empty() {
        Vec::new()
    } else {
        let offered = catalogue::offers(hub.agents(), hub.companion().agents()).into_iter();
        offered.map(|agent| agent.id).collect()
    };
    let projects = projects_of(hub).into_iter().filter_map(|project| {
        let [works, connects, orders] = [&work, &connectors, &unasked].map(|projects| projects.contains(&project.id));
        (works || connects).then(|| Offer {
            agents: if works { agents.clone() } else { Vec::new() },
            orders: works && hub.factory().may_run() && project.runs(),
            unasked: orders,
            connectors: connects
                && hub
                    .connectors()
                    .desk()
                    .is_some_and(|desk| !desk.of_project(&project.folder).is_empty()),
            project: project.id,
            name: cards::plain(&project.name),
        })
    });
    Ok(Offers {
        projects: projects.collect(),
    })
}

fn desk(hub: &Hub) -> Result<&Arc<Desk>, Refusal> {
    hub.connectors()
        .desk()
        .ok_or_else(|| crate::calls::no_addon(CONNECTORS))
}

fn may(hub: &Hub, server: &str, claim: Option<&Claim>, project: &str) -> Result<(), Refusal> {
    if granted(hub, server, &Right::Connectors, claim)?
        .iter()
        .any(|allowed| allowed == project)
    {
        Ok(())
    } else {
        Err(not_allowed(
            "the user did not allow this server the connectors of this project",
        ))
    }
}

/// The actions that fit `query`, as [`Desk::search`] finds them.
pub(super) fn find(
    hub: &Hub,
    server: &str,
    claim: Option<&Claim>,
    (project, query, connection): (&str, &str, Option<&str>),
) -> Result<Services, Refusal> {
    may(hub, server, claim, project)?;
    let (workspace, _) = works::place_of(hub, project)?;
    let desk = desk(hub)?;
    let found = desk.search(&workspace.folder, query, connection);
    Ok(Services {
        connections: (desk.of_project(&workspace.folder).into_iter())
            .map(|connection| connection.name)
            .collect(),
        actions: (found.into_iter())
            .map(|found| Action {
                connection: found.connection,
                only_reads: found.action.class == Class::Read,
                action: found.action.name,
                description: found.action.description,
                arguments: found.action.schema,
            })
            .collect(),
    })
}

/// One use of a connector as another server asks for it.
pub(super) struct Used {
    pub(super) claim: Option<Claim>,
    pub(super) project: String,
    pub(super) connection: String,
    pub(super) action: String,
    pub(super) arguments: serde_json::Value,
}

fn failed(why: &str) -> Refusal {
    Refusal::coded(refusal::FAILED, why)
}

/// Carries `used` out for `server` once it may; blocks while the user is asked, until `cancel` ends that.
pub(super) fn carry_out(hub: &Weak<Hub>, server: &str, used: Used, cancel: &Cancel) -> Result<Served, Refusal> {
    let gone = || failed("the server ends");
    let claim = used.claim.as_ref();
    let named = (used.connection.as_str(), used.action.as_str());
    let (wanted, card, name) = {
        let hub = hub.upgrade().ok_or_else(gone)?;
        may(&hub, server, claim, &used.project)?;
        let (workspace, _) = works::place_of(&hub, &used.project)?;
        let caller = (Role::Server, workspace.folder.as_path(), Marks::BOTH);
        let wanted = desk(&hub)?.want(caller, named, used.arguments);
        let wanted = wanted.map_err(|why| failed(&why.to_string()))?;
        let (lasts, is_free) = match rights::elsewhere(&wanted.used, wanted.lasts_elsewhere()) {
            Ask::Refused(why) => return Err(not_allowed(why)),
            Ask::Once(_) => (true, desk(&hub)?.allows(&wanted.permit_from(server))),
            Ask::EveryTime | Ask::Never => (false, false),
        };
        let name = name_of(&hub, server);
        let project = cards::plain(&workspace.name);
        let card = if is_free {
            None
        } else {
            Some(card((&name, &project), &wanted, lasts)?)
        };
        (wanted, card, name)
    };
    if let Some(card) = card {
        if claim.is_some_and(|claim| claim.automation) {
            let why = "an automation may only read there what the user allowed this server for good";
            return Err(not_allowed(why));
        }
        let lasts = card.always.is_some();
        let is_wanted =
            |hub: &Hub| !cancel.is_cancelled() && still_may(hub, server, (&Right::Connectors, claim), &used.project);
        let said = cards::ask(hub, (server, &name), card, &is_wanted);
        let hub = hub.upgrade().ok_or_else(gone)?;
        match said {
            Said::Once => {}
            Said::Always if lasts => {
                let kept = desk(&hub)?.allow(wanted.permit_from(server));
                kept.unwrap_or_else(|why| ide_core::diag::report("keeping what another server may do", why));
            }
            Said::Always => {}
            Said::No => {
                desk(&hub)?.decline(&wanted, &name);
                return Err(not_allowed("the user did not allow this"));
            }
            Said::Lapsed => return Err(not_allowed("nobody allowed this in time")),
        }
    }
    let desk = {
        let hub = hub.upgrade().ok_or_else(gone)?;
        may(&hub, server, claim, &used.project)?;
        Arc::clone(desk(&hub)?)
    };
    if cancel.is_cancelled() {
        return Err(failed("cancelled"));
    }
    match desk.carry_out(&wanted, &name) {
        Ok(outcome) => Ok(served(outcome)),
        // Words of the service, which only an answer may carry.
        Err(NotUsed::Refused(said)) => Ok(Served {
            parts: vec![Part::Text(said)],
            failed: true,
        }),
        Err(NotUsed::Unclear(why)) => Err(Refusal::coded(refusal::UNCLEAR, NotUsed::Unclear(why).to_string())),
        Err(why) => Err(failed(&why.to_string())),
    }
}

fn served(outcome: mcp::Outcome) -> Served {
    let mut room = LARGEST;
    let mut parts = Vec::new();
    for part in outcome.parts {
        let part = match part {
            mcp::Part::Text(text) => Part::Text(text),
            mcp::Part::Picture { media_type, base64 } => Part::Picture { media_type, base64 },
        };
        let size = match &part {
            Part::Text(text) => text.len(),
            Part::Picture { base64, .. } => base64.len(),
        };
        if size > room {
            parts.push(Part::Text(
                "(The rest of the answer is too large to pass on.)".to_owned(),
            ));
            break;
        }
        room -= size;
        parts.push(part);
    }
    Served {
        parts,
        failed: outcome.failed,
    }
}

/// The question before `wanted` runs for an agent of `server`, with all that is sent.
fn card((server, project): (&str, &str), wanted: &Wanted, lasts: bool) -> Result<Card, Refusal> {
    let sent = serde_json::to_string_pretty(&wanted.arguments).unwrap_or_default();
    let command = format!("{}\n{sent}", wanted.action.name);
    if command.chars().count() > cards::MOST {
        return Err(failed(
            "the arguments are longer than the user can be asked about; send less at once",
        ));
    }
    if !cards::is_readable(&command) {
        return Err(failed(
            "the arguments have hidden characters, which the user could not see",
        ));
    }
    let only_reads = wanted.used.class == Class::Read || wanted.used.setting == Setting::Reads;
    let words = [server, &cards::plain(&wanted.connection.name), project];
    let target = cards::plain(&wanted.used.target);
    let detail = if lasts {
        tf(
            "Das geht an {}, das Ergebnis geht an {}. „Immer erlauben“ gilt nur für diese Aktion, aber für jeden Agenten auf {}, auch nachts für Automationen, bis du es in den Einstellungen unter „Konnektoren“ zurücknimmst.",
            &[&target, server, server],
        )
    } else {
        tf(
            "Das geht an {}, das Ergebnis geht an {}. Du wirst jedes Mal gefragt.",
            &[&target, server],
        )
    };
    Ok(Card {
        folder: wanted.project.clone(),
        agent: ide_session::agents::CLAUDE.to_owned(),
        tool: "use_connector",
        title: title(only_reads, wanted.used.class == Class::Delete, &words),
        detail,
        command,
        always: lasts.then(|| t("diese Aktion, für jeden Agenten dort").to_owned()),
    })
}

fn title(only_reads: bool, deletes: bool, words: &[&str; 3]) -> String {
    let on_a_mac = cfg!(target_os = "macos");
    match (only_reads, deletes) {
        (true, _) if on_a_mac => tf("{} möchte auf diesem Mac aus „{}“ im Projekt „{}“ lesen.", words),
        (true, _) => tf("{} möchte auf diesem Server aus „{}“ im Projekt „{}“ lesen.", words),
        (_, true) if on_a_mac => tf(
            "{} möchte auf diesem Mac in „{}“ im Projekt „{}“ etwas löschen, bezahlen oder freigeben.",
            words,
        ),
        (_, true) => tf(
            "{} möchte auf diesem Server in „{}“ im Projekt „{}“ etwas löschen, bezahlen oder freigeben.",
            words,
        ),
        _ if on_a_mac => tf(
            "{} möchte auf diesem Mac in „{}“ im Projekt „{}“ etwas ändern oder senden.",
            words,
        ),
        _ => tf(
            "{} möchte auf diesem Server in „{}“ im Projekt „{}“ etwas ändern oder senden.",
            words,
        ),
    }
}
