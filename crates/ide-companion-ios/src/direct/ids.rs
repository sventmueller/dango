//! Which server's ids start with what: such a prefix belongs to the server whose certificate a Mac's hand-over names for
//! it, never to whoever says it first, so no server takes another one's place in the list.

use ide_companion::{Grant, KeyGrant, Snapshot, from_json, granted_fingerprint, mac_prefix, tailnet_only};
use serde::{Deserialize, Serialize};

use super::Server;
use super::known::may_answer_as;

/// What iCloud said of the servers when it was last read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Ids {
    /// The servers Macs handed on, to this iPhone or not; `None` before the first read.
    handed: Option<Vec<Handed>>,
    /// The prefixes of the Macs that write their snapshots there; `None` before the first read.
    macs: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Handed {
    /// The SHA-256 of its certificate in hexadecimal.
    fingerprint: String,
    /// What the Mac says its ids start with; `None` where it could not vouch for it, or from an older Mac.
    prefix: Option<String>,
    addresses: Vec<String>,
}

impl Handed {
    fn of(record: &str, text: &str) -> Option<Handed> {
        let fingerprint = granted_fingerprint(record)?.to_owned();
        let (said, prefix, addresses) = if let Some(grant) = from_json::<KeyGrant>(text) {
            (grant.fingerprint, grant.prefix, grant.addresses)
        } else {
            let grant = from_json::<Grant>(text)?;
            (grant.credentials.fingerprint, grant.prefix, grant.addresses)
        };
        (said == fingerprint).then(|| Handed {
            fingerprint,
            prefix,
            addresses: tailnet_only(addresses),
        })
    }

    fn is(&self, server: &Server) -> bool {
        self.fingerprint == server.fingerprint().to_hex()
    }
}

impl Ids {
    /// These with the servers the `records`, the names and texts of all there are, hand on.
    #[cfg(any(target_os = "ios", test))]
    pub(super) fn with_records(&self, records: &[(String, String)]) -> Ids {
        let handed = records.iter().filter_map(|(name, text)| Handed::of(name, text));
        Ids {
            handed: Some(handed.collect()),
            macs: self.macs.clone(),
        }
    }

    /// These with the Macs of `snapshots`, the names of their records: all there are, or with `more` some beside those
    /// known.
    #[cfg(any(target_os = "ios", test))]
    pub(super) fn with_macs<'a>(&self, snapshots: impl Iterator<Item = &'a str>, more: bool) -> Ids {
        let mut macs = self.macs.clone().filter(|_| more).unwrap_or_default();
        for prefix in snapshots.filter_map(|name| name.strip_prefix("mac-")) {
            if !macs.iter().any(|known| known == prefix) {
                macs.push(prefix.to_owned());
            }
        }
        macs.sort();
        Ids {
            handed: self.handed.clone(),
            macs: (!more || self.macs.is_some()).then_some(macs),
        }
    }

    /// The servers a Mac says have the ids that start with `prefix`.
    fn owners(&self, prefix: &str) -> impl Iterator<Item = &Handed> {
        let handed = self.handed.as_deref().unwrap_or_default().iter();
        handed.filter(move |handed| handed.prefix.as_deref() == Some(prefix))
    }

    /// Whether `server`, which answered at `address`, may answer under ids that start with `prefix`, which `holders`
    /// had so far. Where a Mac names their server, only that one may, or the one at its address, whose machine then has
    /// a new certificate. Where none does, they stay with their holder, and those of a Mac that writes to
    /// iCloud go to no server that did not have them. A server whose Mac names no ids, as one of before protocol 6 never
    /// does, is held to no more than that, since a Linux server has no other way to the iPhone.
    pub(super) fn may_use<'a>(
        &self,
        holders: impl Iterator<Item = &'a Server>,
        server: &Server,
        address: &str,
        prefix: &str,
    ) -> bool {
        let mut owners = self.owners(prefix).peekable();
        if owners.peek().is_some() {
            return owners.any(|owner| owner.is(server) || owner.addresses.iter().any(|known| known == address));
        }
        let own = (self.handed.iter().flatten()).find(|handed| handed.is(server));
        if own.is_some_and(|own| own.prefix.is_some()) {
            return false;
        }
        let macs = self.macs.as_deref().unwrap_or_default();
        let is_new = server.prefix.as_deref() != Some(prefix);
        if is_new && macs.iter().any(|mac| mac == prefix) {
            return false;
        }
        may_answer_as(holders, server, address)
    }

    /// Whether iCloud holds the snapshot of a Mac with ids that start with `prefix`; `false` too before it was read.
    pub(super) fn has_mac(&self, prefix: &str) -> bool {
        self.macs.iter().flatten().any(|mac| mac == prefix)
    }

    /// The `sessions` of Macs that read iCloud, whose ids may stand there (E304).
    pub(super) fn of_macs(&self, mut sessions: Vec<String>) -> Vec<String> {
        sessions.retain(|session| self.has_mac(mac_prefix(session)));
        sessions
    }

    /// Whether what they say of a server can be kept with it, as iCloud was read.
    pub(super) fn are_read(&self) -> bool {
        self.handed.is_some() && self.macs.is_some()
    }

    /// `servers` without the prefixes a Mac says belong to others, `None` when there is none.
    #[cfg(any(target_os = "ios", test))]
    pub(super) fn without_others(&self, servers: &[Server]) -> Option<Vec<Server>> {
        let mut changed = servers.to_vec();
        for server in &mut changed {
            if !self.leaves(server, server.prefix.as_deref()) {
                server.prefix = None;
            }
        }
        (changed != servers).then_some(changed)
    }

    /// Whether `server` keeps `prefix`, which it has, by what the Macs say.
    #[cfg(any(target_os = "ios", test))]
    pub(super) fn leaves(&self, server: &Server, prefix: Option<&str>) -> bool {
        let Some(prefix) = prefix else { return true };
        let mut owners = self.owners(prefix).peekable();
        owners.peek().is_none()
            || owners.any(|owner| {
                owner.is(server) || (server.addresses.iter()).any(|address| owner.addresses.contains(address))
            })
    }
}

/// `snapshot` without workspaces and sessions whose ids do not start as the server's own do, which would stand among
/// another one's.
pub(super) fn own_only(mut snapshot: Snapshot) -> Snapshot {
    if let Some(prefix) = snapshot.prefix() {
        snapshot
            .workspaces
            .retain(|workspace| mac_prefix(&workspace.id) == prefix);
        snapshot.sessions.retain(|session| mac_prefix(&session.id) == prefix);
    }
    snapshot
}

#[cfg(test)]
mod tests;
