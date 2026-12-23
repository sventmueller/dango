//! What the iPhones lack at a server this Mac is connected to, and the records that hand it on, worked out from what
//! iCloud holds and what the user said of each iPhone.

use ide_companion::{GrantedPhone, KeyGrant, from_json, handed_only, is_private, is_tailnet_name};
use ide_core::explain::Explained;
use ide_server::grant::{Again, Enroll, Lapsed, Reachable};

use crate::phones::{Asked, Phones, Standing};
use crate::records::{Found, Handed, Own};

/// What `ide-server grant` printed, `None` when it printed nothing of the kind.
pub(crate) fn parsed(printed: &str) -> Option<Reachable> {
    from_json(printed.trim())
}

/// What is to happen at a server for the iPhones.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    /// What it is asked for, `None` when nothing.
    pub(crate) wanted: Option<Enroll>,
    /// The server is asked where it is reached though nothing is wanted, as it may have moved, got a name in the
    /// tailnet or been let into the local network since.
    locate: bool,
    /// The iPhones that its record names after that: those that hold the server already, and those with a public key
    /// once the server registered that.
    names: Vec<(String, Option<String>)>,
    /// The iPhones that get access once the user said yes.
    pub(crate) ask: Vec<Asked>,
    /// Those the server refused, which are asked about unless the user revoked them there.
    refused: Vec<Asked>,
    /// Those the user let in before, each with its public key and when that was.
    known: Vec<(String, String, u64)>,
}

/// What came of a [`Plan`] for the iPhones it is about.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Answered {
    /// Those the user is to be asked about.
    pub(crate) ask: Vec<Asked>,
    /// Those the settings only list, as the user revoked them at the server.
    pub(crate) list: Vec<Asked>,
    /// Those the user let in, and when, that the server has no more and did not take again.
    pub(crate) withdrawn: Vec<(String, u64)>,
}

impl Plan {
    /// What the server is asked, `None` when nothing.
    pub(crate) fn asked(&self) -> Option<Enroll> {
        self.wanted.clone().or_else(|| self.locate.then(Enroll::default))
    }

    /// What comes of it where the server `made` this of what was wanted.
    pub(crate) fn answered(&self, made: Option<&Reachable>) -> Answered {
        let mut answered = Answered {
            ask: self.ask.clone(),
            ..Answered::default()
        };
        if let Some(reachable) = made {
            let lacks = |public: &String| !reachable.enrolled.contains(public);
            let (list, ask): (Vec<Asked>, Vec<Asked>) = (self.refused.iter())
                .filter(|asked| lacks(&asked.public))
                .cloned()
                .partition(|asked| reachable.revoked.contains(&asked.public));
            answered.ask.extend(ask);
            answered.list = list;
            let withdrawn = self.known.iter().filter(|(_, public, _)| lacks(public));
            answered.withdrawn = withdrawn.map(|(phone, _, since)| (phone.clone(), *since)).collect();
        }
        answered
    }
}

/// What the iPhones `found` lack at the server `own` at `now`, as far as the user lets them have it. What the records
/// say of them only ever asks for less: whether the user revoked one is the server's word and this Mac's.
pub(crate) fn plan(found: &Found, phones: &Phones, own: &Own, now: u64) -> Plan {
    let mut plan = Plan::default();
    if found.phones.is_empty() {
        return plan;
    }
    let grant = found.grant(&own.fingerprint);
    let shared = grant.and_then(Handed::shared);
    let (mut enroll, mut again) = (Enroll::default(), Vec::new());
    for phone in &found.phones {
        let listed = (grant.map(Handed::phones).unwrap_or_default().iter()).find(|listed| listed.phone == phone.phone);
        let claimed = (phone.refused.iter())
            .find(|refused| refused.fingerprint == own.fingerprint)
            .map(|refused| refused.device.as_str());
        let is_shared = claimed.is_some() && claimed == shared && listed.is_none_or(|listed| listed.public.is_none());
        let standing = phones.standing(phone);
        if standing == Standing::Refused || (claimed.is_none() && listed.is_some()) {
            continue;
        }
        if claimed.is_none() && phone.holds.contains(&own.fingerprint) {
            plan.names.push((phone.phone.clone(), None));
            continue;
        }
        let told = phones.told(phone, claimed);
        match standing {
            Standing::Refused => continue,
            Standing::Allowed => {
                if !phones.was_at(&phone.phone, &own.fingerprint) {
                    enroll.enroll.push(phone.public.clone());
                } else if is_shared {
                    again.push(phone.public.clone());
                } else {
                    let had = phones.told(phone, None).devices.into_iter();
                    enroll.lapsed.extend(had.map(|device| Lapsed {
                        device,
                        public: phone.public.clone(),
                    }));
                }
                plan.known
                    .push((phone.phone.clone(), phone.public.clone(), told.at_ms / 1000));
            }
            Standing::Unknown => {
                let moves = (claimed.filter(|_| is_shared))
                    .is_some_and(|device| phones.is_moving(&own.fingerprint, device, now));
                if moves {
                    again.push(phone.public.clone());
                } else if claimed.is_none() || is_shared {
                    plan.ask.push(Asked::of(phone));
                    continue;
                }
                plan.refused.push(Asked::of(phone));
            }
        }
        enroll.allowed.push(told);
        plan.names.push((phone.phone.clone(), Some(phone.public.clone())));
    }
    enroll.again = shared.filter(|_| !again.is_empty()).map(|shared| Again {
        shared: shared.to_owned(),
        enroll: again,
    });
    let handed_on = matches!(grant, Some(Handed::Keys(grant)) if !grant.addresses.is_empty());
    plan.locate = true;
    if !handed_on || enroll != Enroll::default() {
        plan.wanted = Some(enroll);
    }
    plan
}

/// Takes into `found` how the server `own` is handed on after it `made` what the `plan` wants; an error when that is
/// about another server or says where nobody reaches it.
pub(crate) fn take_in(found: &mut Found, own: &Own, plan: &Plan, made: Option<Reachable>) -> Result<(), Explained> {
    let before = found.grant(&own.fingerprint);
    let Some(made) = made else {
        if let Some(Handed::Keys(grant)) = before
            && !plan.names.is_empty()
        {
            let phones = named(&grant.phones, plan, &[]);
            let grant = KeyGrant {
                phones,
                ..grant.clone()
            };
            found.set(&own.fingerprint, Handed::Keys(grant));
        }
        return Ok(());
    };
    let addresses = reached(own, before, &made.fingerprint, made.addresses)?;
    let grant = KeyGrant {
        name: own.name.clone(),
        addresses,
        fingerprint: own.fingerprint.clone(),
        phones: named(before.map(Handed::phones).unwrap_or_default(), plan, &made.enrolled),
        shared: before.and_then(Handed::shared).map(str::to_owned),
        prefix: before.and_then(Handed::prefix).map(str::to_owned),
    };
    found.set(&own.fingerprint, Handed::Keys(grant));
    Ok(())
}

/// The iPhones `before` and those the `plan` names, one with a public key only where that is among `enrolled`.
fn named(before: &[GrantedPhone], plan: &Plan, enrolled: &[String]) -> Vec<GrantedPhone> {
    let new: Vec<GrantedPhone> = (plan.names.iter())
        .filter(|(_, public)| public.as_ref().is_none_or(|public| enrolled.contains(public)))
        .map(|(phone, public)| GrantedPhone {
            phone: phone.clone(),
            public: public.clone(),
        })
        .collect();
    (before.iter())
        .filter(|phone| new.iter().all(|new| new.phone != phone.phone))
        .cloned()
        .chain(new.iter().cloned())
        .collect()
}

/// Those of `addresses` the server `own` is handed on with, which it gave as the one with the certificate
/// `fingerprint`, after it was handed on as `before`.
fn reached(
    own: &Own,
    before: Option<&Handed>,
    fingerprint: &str,
    addresses: Vec<String>,
) -> Result<Vec<String>, Explained> {
    if fingerprint != own.fingerprint {
        return Err(Explained("it answered for another server".to_owned()));
    }
    let mut addresses = handed_only(addresses);
    if addresses.is_empty() {
        return Err(Explained(
            "it gave no address in the tailnet or a private network".to_owned(),
        ));
    }
    let before = before.map(Handed::addresses);
    if let Some(before) = before
        && !own.proven
        && !is_at_one_of(before, &addresses)
    {
        return Err(Explained(
            "its machine says it is a server handed on before, at other addresses".to_owned(),
        ));
    }
    let named = |address: &&String| host(address).is_some_and(is_tailnet_name);
    if !addresses.iter().any(|address| named(&address))
        && let Some(name) = before.unwrap_or_default().iter().find(named)
        && is_at_one_of(before.unwrap_or_default(), &addresses)
    {
        // The resolver did not answer this time.
        addresses.insert(0, name.clone());
    }
    Ok(addresses)
}

/// Whether a server handed on at `before` is still at one of those among `addresses`. An address in a private network
/// counts only where it had no other, as every network has the same ones.
fn is_at_one_of(before: &[String], addresses: &[String]) -> bool {
    let is_own = |address: &&String| !is_in_private_network(address);
    let only_private = !before.iter().any(|address| is_own(&address));
    (before.iter())
        .filter(|address| only_private || is_own(address))
        .any(|address| addresses.contains(address))
}

fn is_in_private_network(address: &str) -> bool {
    (address.parse::<std::net::SocketAddr>()).is_ok_and(|address| is_private(address.ip()))
}

/// The host of `address`, a name with a port.
fn host(address: &str) -> Option<&str> {
    address.rsplit_once(':').map(|(host, _)| host)
}

#[cfg(test)]
mod tests;
