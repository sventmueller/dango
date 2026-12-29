//! The servers this one is connected with (docs/phase-44.md, E634, E635), in a file of their own beside the devices': a
//! server from before it finds only devices, and a device's opening never looks in here.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_peering::rights;
use ide_peering::wire::{Invitation, ServerGrant};
use ide_wire_net::PublicKey;
use serde::{Deserialize, Serialize};

use crate::devices::{now, read_list};

const FILE: &str = "servers.json";
/// How long neither may reach the other before they have to be connected anew, as for a device.
const ABSENCE: Duration = Duration::from_secs(180 * 24 * 60 * 60);
/// How old the last contact gets before it is written anew.
const SIGHT: Duration = Duration::from_secs(60 * 60);
const LONGEST_NAME: usize = 80;
const MOST_ADDRESSES: usize = 8;

/// A server this one is connected with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Linked {
    /// The fingerprint of its certificate.
    #[serde(rename = "server")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub mac: bool,
    /// The text of the public key it proves itself with.
    key: String,
    /// The one that takes its place once it was proven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next: Option<String>,
    pub addresses: Vec<String>,
    /// What it may do here.
    #[serde(default)]
    pub allowed: Vec<ServerGrant>,
    since: u64,
    /// When either side last reached the other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<u64>,
    /// What the file says of `seen`.
    #[serde(skip)]
    noted: Option<u64>,
    /// What a newer version keeps of it, written back as it was.
    #[serde(flatten)]
    more: serde_json::Map<String, serde_json::Value>,
}

impl Linked {
    fn holds(&self, public: PublicKey) -> bool {
        let text = public.to_text();
        self.key == text || self.next.as_ref() == Some(&text)
    }

    fn has_lapsed_at(&self, now: u64) -> bool {
        now > self
            .seen
            .unwrap_or_default()
            .max(self.since)
            .saturating_add(ABSENCE.as_secs())
    }

    /// Whether neither side may reach the other any more, as they stayed apart for too long.
    pub fn has_lapsed(&self) -> bool {
        self.has_lapsed_at(now())
    }
}

/// What the file holds.
#[derive(Debug)]
pub struct Directory {
    dir: PathBuf,
    servers: Vec<Linked>,
    /// The file is there but could not be read, so nobody gets in and nothing is written over it.
    unread: bool,
}

fn gone(id: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("this server is not connected with {id}"),
    )
}

impl Directory {
    pub fn load(dir: &Path) -> Directory {
        let mut directory = Directory {
            dir: dir.to_path_buf(),
            servers: Vec::new(),
            unread: true,
        };
        if let Err(error) = directory.read_again() {
            ide_core::diag::report("server", error);
        }
        directory
    }

    fn read_again(&mut self) -> io::Result<()> {
        if self.unread {
            (self.servers, _) = read_list(&self.dir.join(FILE)).map_err(|error| {
                let why = format!("the list of servers cannot be read and stays as it is: {error}");
                io::Error::new(error.kind(), why)
            })?;
            self.unread = false;
        }
        Ok(())
    }

    pub fn all(&self) -> &[Linked] {
        &self.servers
    }

    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
    }

    /// The server `id`, unless it is not connected or lapsed.
    pub fn get(&self, id: &str) -> Option<&Linked> {
        let now = now();
        (self.servers.iter()).find(|server| server.id == id && !server.has_lapsed_at(now))
    }

    /// Enters the server that `invitation` names, in place of what was kept of it.
    pub fn link(&mut self, invitation: &Invitation, allowed: Vec<ServerGrant>) -> io::Result<()> {
        let Some(public) = PublicKey::from_text(&invitation.public) else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a public key"));
        };
        self.read_again()?;
        if (self.servers.iter()).any(|server| server.id != invitation.server && server.holds(public)) {
            let why = "another server has the key";
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, why));
        }
        let entry = Linked {
            id: invitation.server.clone(),
            name: invitation.name.chars().take(LONGEST_NAME).collect(),
            mac: invitation.mac,
            key: public.to_text(),
            next: None,
            addresses: (invitation.addresses.iter()).take(MOST_ADDRESSES).cloned().collect(),
            allowed: rights::tidy(allowed),
            since: now(),
            seen: None,
            noted: None,
            more: serde_json::Map::new(),
        };
        self.change(|servers| {
            servers.retain(|server| server.id != entry.id);
            servers.push(entry);
        })
    }

    /// What `id` may do from now on.
    pub fn allow(&mut self, id: &str, allowed: Vec<ServerGrant>) -> io::Result<()> {
        self.change_one(id, |server| server.allowed = rights::tidy(allowed))
    }

    /// Forgets `id`, in memory even when the file cannot be written; whether it was there.
    pub fn unlink(&mut self, id: &str) -> io::Result<bool> {
        self.read_again()?;
        let before = self.servers.len();
        self.servers.retain(|server| server.id != id);
        let was_there = self.servers.len() < before;
        if was_there {
            self.write(&self.servers)?;
        }
        Ok(was_there)
    }

    /// The server whose present or next key `public` is.
    pub fn holder(&self, public: PublicKey) -> Option<String> {
        let now = now();
        (self.servers.iter())
            .find(|server| server.holds(public) && !server.has_lapsed_at(now))
            .map(|server| server.id.clone())
    }

    /// Keeps `next` beside the present key of `id`, for good once this returns.
    pub fn enroll(&mut self, id: &str, next: PublicKey) -> io::Result<()> {
        if self.servers.iter().any(|server| server.id != id && server.holds(next)) {
            let why = "another server has the key";
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, why));
        }
        self.change_one(id, |server| {
            let next = next.to_text();
            server.next = (server.key != next).then_some(next);
        })
    }

    /// Notes that `id` connected by `key`, which is its only one from now on if it was the next.
    pub fn admitted(&mut self, id: &str, key: PublicKey) {
        let key = key.to_text();
        self.see(id, |server| {
            let moves = server.next.as_ref() == Some(&key);
            if moves {
                server.key = key;
                server.next = None;
            }
            moves
        });
    }

    /// Notes that `id` was reached or still is.
    pub fn reached(&mut self, id: &str) {
        self.see(id, |_| false);
    }

    /// Notes the contact with `id` and what `change` does, which tells whether that has to be written at once.
    fn see(&mut self, id: &str, change: impl FnOnce(&mut Linked) -> bool) {
        let now = now();
        let Some(server) = self.servers.iter_mut().find(|server| server.id == id) else {
            return;
        };
        // A clock set back takes nothing from it.
        server.seen = Some(server.seen.unwrap_or_default().max(now));
        let is_old = server
            .noted
            .is_none_or(|noted| now > noted.saturating_add(SIGHT.as_secs()));
        if change(server) || is_old {
            server.noted = server.seen;
            // Unwritten, the file still holds both keys, so the server gets in after a restart as well.
            if let Err(error) = self.write(&self.servers) {
                ide_core::diag::report("server", format!("cannot keep the servers: {error}"));
            }
        }
    }

    fn change_one(&mut self, id: &str, change: impl FnOnce(&mut Linked)) -> io::Result<()> {
        if self.get(id).is_none() {
            return Err(gone(id));
        }
        self.change(|servers| {
            if let Some(server) = servers.iter_mut().find(|server| server.id == id) {
                change(server);
            }
        })
    }

    /// Changes the servers on disk first, so nobody is told of what a restart would undo.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Linked>)) -> io::Result<()> {
        self.read_again()?;
        let mut servers = self.servers.clone();
        change(&mut servers);
        self.write(&servers)?;
        self.servers = servers;
        Ok(())
    }

    fn write(&self, servers: &[Linked]) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        std::fs::set_permissions(&self.dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        let bytes = serde_json::to_vec_pretty(servers).unwrap_or_default();
        ide_wire_net::write_private(&self.dir.join(FILE), &bytes)
    }
}

#[cfg(test)]
mod tests {
    use ide_core::testing::Scratch;
    use ide_peering::wire::Right;
    use ide_wire_net::KeyPair;

    use super::*;

    fn invitation(id: &str, public: PublicKey) -> Invitation {
        Invitation {
            server: id.into(),
            name: id.to_uppercase(),
            mac: false,
            public: public.to_text(),
            addresses: vec!["100.64.0.1:7341".into()],
        }
    }

    fn grants() -> Vec<ServerGrant> {
        vec![ServerGrant {
            project: "p".into(),
            rights: vec![Right::State],
        }]
    }

    #[test]
    fn a_server_and_what_it_may_do_are_there_after_a_restart_until_it_is_disconnected() {
        let dir = Scratch::new("directory-kept");
        let key = KeyPair::new().unwrap().public();
        let mut directory = Directory::load(dir.path());
        directory.link(&invitation("a", key), grants()).unwrap();
        let mut again = Directory::load(dir.path());
        assert_eq!(again.holder(key).as_deref(), Some("a"));
        assert_eq!(again.get("a").unwrap().allowed, grants());
        assert!(again.unlink("a").unwrap() && !again.unlink("a").unwrap());
        assert_eq!(again.holder(key), None);
        assert!(Directory::load(dir.path()).is_empty());
        let error = again.allow("a", grants()).unwrap_err();
        assert_eq!(
            error.kind(),
            io::ErrorKind::NotFound,
            "no right comes back without a connection"
        );
    }

    #[test]
    fn a_renewed_key_takes_the_place_of_the_old_one_once_it_is_proven() {
        let dir = Scratch::new("directory-renewed");
        let (old, new) = (KeyPair::new().unwrap().public(), KeyPair::new().unwrap().public());
        let mut directory = Directory::load(dir.path());
        directory.link(&invitation("a", old), Vec::new()).unwrap();
        directory.enroll("a", new).unwrap();
        assert_eq!(directory.holder(old).as_deref(), Some("a"));
        assert_eq!(directory.holder(new).as_deref(), Some("a"));
        directory.admitted("a", new);
        let again = Directory::load(dir.path());
        assert_eq!(again.holder(old), None);
        assert_eq!(again.holder(new).as_deref(), Some("a"));
    }

    #[test]
    fn a_key_belongs_to_one_server() {
        let dir = Scratch::new("directory-one-key");
        let (key, other) = (KeyPair::new().unwrap().public(), KeyPair::new().unwrap().public());
        let mut directory = Directory::load(dir.path());
        directory.link(&invitation("a", key), Vec::new()).unwrap();
        assert!(directory.link(&invitation("b", key), Vec::new()).is_err());
        directory.link(&invitation("b", other), Vec::new()).unwrap();
        assert!(directory.enroll("b", key).is_err());
    }

    #[test]
    fn a_server_that_stayed_away_for_half_a_year_gets_in_no_more_and_neither_does_a_right() {
        let dir = Scratch::new("directory-lapsed");
        let key = KeyPair::new().unwrap().public();
        let mut directory = Directory::load(dir.path());
        directory.link(&invitation("a", key), grants()).unwrap();
        let long_ago = now() - ABSENCE.as_secs() - 1;
        directory.servers[0].since = long_ago;
        directory.servers[0].seen = Some(long_ago);
        assert_eq!(directory.holder(key), None);
        assert!(directory.get("a").is_none() && directory.all()[0].has_lapsed());
        directory.servers[0].seen = Some(now() - ABSENCE.as_secs() + 60);
        assert_eq!(directory.holder(key).as_deref(), Some("a"));
    }

    #[test]
    fn a_damaged_file_lets_nobody_in_and_is_kept() {
        let dir = Scratch::new("directory-damaged");
        std::fs::write(dir.path().join(FILE), "[{\"server\":").unwrap();
        let directory = Directory::load(dir.path());
        assert!(directory.is_empty());
        assert!(dir.path().join("servers.json.bad").exists());
    }
}
