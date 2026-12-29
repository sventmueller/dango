//! What a server offers an order from its connected services (docs/phase-42.md, E617), asked one call after another off
//! the main thread.

use std::path::Path;

use ide_connectors::wire::{ActionView, Call, Listed};
use ide_core::explain::Explained;
use ide_ui_automation::{Place, ServerHost, ServicesAnswer, ServicesHost};
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_factory::Then;
use ide_ui_factory::services::Offer;
use splat_i18n::t;

use super::Orders;
use crate::app_host::AppHost;
use crate::window::Back;

type Offered = Then<Result<Offer, Explained>>;

fn unexpected() -> Explained {
    Explained(t("Der Server hat etwas anderes geantwortet als erwartet.").to_owned())
}

impl ide_ui_factory::ServicesHost for Orders {
    fn offer(&self, window: WorkspaceId, root: &Path, then: Offered) {
        let host = AppHost::new(self.0.clone());
        let served = self.0.with(|cx| crate::leitstand::remote::served_at(cx, root));
        let place = host.place(window).filter(|_| served == Some(true));
        let Some(place) = place else {
            let why = t("Aufträge mit verbundenen Diensten laufen nur auf dem Server.");
            return then(Err(Explained(why.to_owned())));
        };
        if let Some(why) = host.refuses_services(&place) {
            return then(Err(Explained(why)));
        }
        let project = host.project(&place);
        let back = self.0.clone();
        let next = place.clone();
        let listed = move |answer| match answer {
            Ok(ServicesAnswer::List(list)) => {
                let is_for = |listed: &Listed| match (&listed.projects, &project) {
                    (Some(projects), Some(project)) => projects.contains(project),
                    (Some(_), None) => false,
                    (None, _) => true,
                };
                let connections = list.connections.into_iter().filter(is_for).collect();
                agents(&back, next, connections, then);
            }
            Ok(_) => then(Err(unexpected())),
            Err(why) => then(Err(why)),
        };
        host.ask_services(&place, Call::List {}, Box::new(listed));
    }

    fn show_services(&self, window: WorkspaceId) {
        let host = AppHost::new(self.0.clone());
        let server = host.place(window).and_then(|place| place.server);
        ServicesHost::show_services(&host, server.as_deref());
    }
}

fn agents(back: &Back, place: Place, connections: Vec<Listed>, then: Offered) {
    let (next, on) = (back.clone(), place.clone());
    let answered = move |answer| match answer {
        Ok(ServicesAnswer::Models(models)) => {
            let offer = Offer {
                agents: models.agents,
                models: models.models,
                connections: Vec::new(),
            };
            actions(&next, place, connections.into_iter(), offer, then);
        }
        Ok(_) => then(Err(unexpected())),
        Err(why) => then(Err(why)),
    };
    AppHost::new(back.clone()).ask_services(&on, Call::Agents {}, Box::new(answered));
}

/// Looks at the connections `left` one after another; one that is gone or fails is left out.
fn actions(back: &Back, place: Place, mut left: std::vec::IntoIter<Listed>, mut offer: Offer, then: Offered) {
    let Some(listed) = left.next() else {
        return then(Ok(offer));
    };
    let (next, on, id) = (back.clone(), place.clone(), listed.id.clone());
    let looked = move |answer: Result<ServicesAnswer, Explained>| {
        match answer {
            Ok(ServicesAnswer::Look(looked)) => {
                let actions: Vec<ActionView> = looked.actions;
                offer.connections.push((looked.listed, actions));
            }
            Ok(_) => ide_core::diag::report("a connection for an order", unexpected().0),
            Err(why) => ide_core::diag::report("a connection for an order", why.0),
        }
        actions(&next, place, left, offer, then);
    };
    AppHost::new(back.clone()).ask_services(&on, Call::Look { id }, Box::new(looked));
}
