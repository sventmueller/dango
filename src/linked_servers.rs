//! The app's side of the servers that are connected with each other (docs/phase-44.md, E634): it is signed in at both,
//! so it carries each one's invitation to the other; after that they need no app.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use ide_core::explain::Explained;
use ide_peering::wire::{Call, CentralPlace, CentralStep, Invitation, ServerGrant, Servers};
use ide_servers::failure::Failure;
use ide_ui_settings::model::links::{Introduction, Place, Untold, link_call};
use ide_ui_settings::model::whereabouts::Told as Seen;
use ide_ui_settings::{LinksHost, Told, ToldPlace};
use ide_wire::Reply;
use ide_wire::capability::SERVERS;
use serde::de::DeserializeOwned;
use splat_i18n::t;

use crate::app_host::AppHost;
use crate::window::AppContext;

/// How long a server may take, which looks for its addresses in the tailnet for an invitation.
const PATIENCE: Duration = Duration::from_secs(30);

type Key = Option<String>;

/// What the server's `reply` holds.
fn read<T: DeserializeOwned>(reply: Result<Reply, Failure>) -> Result<T, Explained> {
    let said = |why: &dyn std::fmt::Display| Explained(why.to_string());
    match reply {
        Ok(Reply::Answer(Some(content))) => content.read().map_err(|why| said(&why)),
        Ok(other) => Err(said(&Failure::unexpected(&other))),
        Err(why) => Err(said(&why)),
    }
}

/// Asks the server `key`, this Mac's without one.
fn ask<T: DeserializeOwned>(
    cx: &AppContext,
    key: Key,
    call: &Call,
    then: impl FnOnce(&Rc<AppContext>, Result<T, Explained>) + 'static,
) {
    match ide_wire::Call::addon(SERVERS, call) {
        Ok(call) => {
            let answered = move |cx: &Rc<AppContext>, reply| then(cx, read(reply));
            crate::server_workspaces::ask_patiently(cx, key, call, PATIENCE, answered);
        }
        Err(why) => drop(cx.back().with(|cx| then(cx, Err(Explained(why.to_string()))))),
    }
}

/// Asks the server `key` which servers it knows and how its central workspace stands; one of before a move could happen
/// says nothing of the latter.
pub(crate) fn look(cx: &AppContext, key: Key, then: impl FnOnce(&Rc<AppContext>, Result<Seen, Explained>) + 'static) {
    ask(cx, key.clone(), &Call::List {}, move |cx, servers| match servers {
        Err(why) => then(cx, Err(why)),
        Ok(servers) => {
            let step = CentralStep::Look {};
            ask(cx, key, &Call::Central { step }, move |cx, central: Result<_, _>| {
                then(cx, Ok((servers, central.ok())));
            });
        }
    });
}

/// The servers the app knows, this Mac's first, each with what the user calls it.
pub(crate) fn names(cx: &AppContext) -> Vec<(Key, String)> {
    let keys: Vec<String> = cx.servers().sections().into_iter().map(|(key, ..)| key).collect();
    let host = |key: &str| cx.servers().target(key).map(|target| target.host);
    let hosts: Vec<_> = keys.iter().map(|key| host(key)).collect();
    let added = keys.iter().zip(&hosts).map(|(key, host)| {
        let is_only = hosts.iter().filter(|other| *other == host).count() == 1;
        let name = host.clone().filter(|_| is_only).unwrap_or_else(|| key.clone());
        (Some(key.clone()), name)
    });
    std::iter::once((None, t("Dieser Mac").to_owned()))
        .chain(added)
        .collect()
}

/// Why the server `key` cannot be asked, if it cannot.
fn untold(cx: &AppContext, key: Option<&str>) -> Option<Untold> {
    let client = match key {
        Some(key) => cx.servers().client(key),
        None => cx.server().client(),
    };
    match client {
        Some(client) if client.can(SERVERS) => None,
        Some(_) => Some(Untold::TooOld),
        None => {
            let mismatch = match key {
                Some(key) => cx.servers().mismatch(key),
                None => cx.server().outdated().map(|why| why.0),
            };
            Some(Untold::Because(
                mismatch.unwrap_or_else(|| Failure::Unreachable.to_string()),
            ))
        }
    }
}

/// Undoes what became of a connection that only one of the two servers has, and says `why` it failed.
fn undo(cx: &Rc<AppContext>, ends: [(Key, String); 2], why: Explained, then: Told) {
    for (key, server) in ends {
        // The one that has no connection refuses, which is as good.
        ask(cx, key, &Call::Unlink { server }, |_, _: Result<Servers, Explained>| {});
    }
    then(Err(why));
}

impl LinksHost for AppHost {
    fn read_links(&self, then: Box<dyn FnOnce(Vec<Place>)>) {
        let cx = self.context();
        let names = names(&cx);
        let told: Rc<RefCell<Vec<Option<Place>>>> = Rc::new(RefCell::new(vec![None; names.len()]));
        let then = Rc::new(Cell::new(Some(then)));
        for (at, (key, name)) in names.into_iter().enumerate() {
            let untold = untold(&cx, key.as_deref());
            let (told, then, of) = (Rc::clone(&told), Rc::clone(&then), key.clone());
            let take = move |answer: Result<Servers, Untold>, central: Option<CentralPlace>| {
                told.borrow_mut()[at] = Some(Place {
                    key: of,
                    name,
                    told: answer,
                    central,
                });
                let all: Option<Vec<Place>> = told.borrow().iter().cloned().collect();
                if let Some(all) = all
                    && let Some(then) = then.take()
                {
                    then(all);
                }
            };
            match untold {
                Some(why) => take(Err(why), None),
                None => look(&cx, key, move |_, told| match told {
                    Err(Explained(why)) => take(Err(Untold::Because(why)), None),
                    Ok((servers, central)) => take(Ok(servers), central),
                }),
            }
        }
    }

    fn introduce_servers(&self, introduction: Introduction, then: Told) {
        let Introduction {
            places: [one, other],
            allowed: [at_one, at_other],
        } = introduction;
        let first = one.clone();
        ask(
            &self.context(),
            first,
            &Call::Invite {},
            move |cx, invited: Result<Invitation, _>| {
                let of_one = match invited {
                    Ok(invitation) => invitation,
                    Err(why) => return then(Err(why)),
                };
                let second = other.clone();
                ask(
                    cx,
                    second,
                    &Call::Invite {},
                    move |cx, invited: Result<Invitation, _>| {
                        let of_other = match invited {
                            Ok(invitation) => invitation,
                            Err(why) => return then(Err(why)),
                        };
                        let ends = [
                            (one.clone(), of_other.server.clone()),
                            (other.clone(), of_one.server.clone()),
                        ];
                        let to_other = link_call(&of_other, &of_one, at_other);
                        let call = link_call(&of_one, &of_other, at_one);
                        ask(cx, one, &call, move |cx, linked: Result<Servers, _>| match linked {
                            Err(why) => undo(cx, ends, why, then),
                            Ok(_) => ask(
                                cx,
                                other,
                                &to_other,
                                move |cx, linked: Result<Servers, _>| match linked {
                                    Err(why) => undo(cx, ends, why, then),
                                    Ok(_) => then(Ok(())),
                                },
                            ),
                        });
                    },
                );
            },
        );
    }

    fn allow_server(&self, place: Option<&str>, server: &str, allowed: Vec<ServerGrant>, then: Told) {
        let call = Call::Allow {
            server: server.to_owned(),
            allowed,
        };
        let answered = move |_: &_, answer: Result<Servers, _>| then(answer.map(drop));
        ask(&self.context(), place.map(str::to_owned), &call, answered);
    }

    fn part_servers(&self, ends: Vec<(Option<String>, String)>, then: Told) {
        let left = Rc::new(Cell::new(ends.len()));
        let parted = Rc::new(RefCell::new(None::<Result<(), Explained>>));
        let then = Rc::new(Cell::new(Some(then)));
        for (key, server) in ends {
            let (left, parted, then) = (Rc::clone(&left), Rc::clone(&parted), Rc::clone(&then));
            let answered = move |_: &_, answer: Result<Servers, Explained>| {
                left.set(left.get() - 1);
                // One of the two is enough, as the other gets in there no more.
                if answer.is_ok() || parted.borrow().is_none() {
                    *parted.borrow_mut() = Some(answer.map(drop));
                }
                if left.get() == 0
                    && let (Some(then), Some(parted)) = (then.take(), parted.borrow_mut().take())
                {
                    then(parted);
                }
            };
            ask(&self.context(), key, &Call::Unlink { server }, answered);
        }
    }

    fn central_step(&self, place: Option<&str>, step: CentralStep, then: ToldPlace) {
        let answered = move |_: &_, answer| then(answer);
        ask(
            &self.context(),
            place.map(str::to_owned),
            &Call::Central { step },
            answered,
        );
    }
}
