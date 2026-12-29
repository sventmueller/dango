//! The devices paired with the server, the open pairing code, and the listener's settings, kept in the server's
//! network folder with rights for its user alone.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_wire::{Allowance, DeviceInfo, DeviceKind, Listen, NetworkSettings, PairingCode, RevokedDevice};
use ide_wire_net::{DeviceKey, DeviceKeys, PublicKey};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use ide_server_common::origin::Peer;

const DEVICES: &str = "devices.json";
const SETTINGS: &str = "network.json";
/// Beside the devices rather than among them, where an older server finds only devices.
const REVOKED: &str = "revoked.json";
/// Stands among the revoked ones for those a damaged file lost, so each enrollment needs a word given after that.
const LOST: &str = "";
/// How many revoked devices are remembered.
const REMEMBERED: usize = 200;

/// How long a pairing code works.
pub const CODE_LIFE: Duration = Duration::from_secs(10 * 60);
/// How many pairings a code allows before it is spent, right or wrong, since each one is a guess at it.
pub const CODE_ATTEMPTS: u32 = 5;

/// How long a device may stay away before it loses its access.
const ABSENCE: Duration = Duration::from_secs(180 * 24 * 60 * 60);
/// How old the last sight of a connected device gets before it is written anew.
const SIGHT: Duration = Duration::from_secs(24 * 60 * 60);
/// How long after the first look that found a device lapsed a second one has to, before its keys go: a clock that jumped
/// is set right by then.
const SECOND_LOOK: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Device {
    id: String,
    name: String,
    /// The text of its [`DeviceKey`], empty once it lapsed for good; a server from before key pairs finds no key in a
    /// public one and refuses it.
    key: String,
    /// The public key that takes the place of `key` once the device proved it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next: Option<String>,
    paired: u64,
    #[serde(default)]
    seen: Option<u64>,
    /// `None` for a device from before this was kept, until a local client registers it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<DeviceKind>,
    /// When a look first found it lapsed, while every look since did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lapsed: Option<u64>,
    /// What a newer version keeps of it, written back as it was.
    #[serde(flatten)]
    more: serde_json::Map<String, serde_json::Value>,
}

impl Device {
    fn keys(&self) -> Option<DeviceKeys> {
        Some(DeviceKeys {
            current: DeviceKey::from_text(&self.key)?,
            next: self.next.as_deref().and_then(PublicKey::from_text),
        })
    }

    fn holds(&self, public: PublicKey) -> bool {
        self.id == public.device_id()
            || (self.keys()).is_some_and(|keys| keys.current == DeviceKey::Public(public) || keys.next == Some(public))
    }

    /// Whether it has no access at `now`, since it stayed away for [`ABSENCE`].
    fn has_lapsed(&self, now: u64) -> bool {
        self.key.is_empty() || now > (self.seen.unwrap_or_default().max(self.paired)).saturating_add(ABSENCE.as_secs())
    }

    /// Takes its keys when a look at `now` finds it lapsed and an earlier one did; it stays in the list, which tells a
    /// device that stayed away from one the user revoked.
    fn lapse(&mut self, now: u64) {
        if !self.has_lapsed(now) {
            self.lapsed = None;
        } else if now >= (*self.lapsed.get_or_insert(now)).saturating_add(SECOND_LOOK.as_secs()) {
            self.key.clear();
            self.next = None;
        }
    }

    /// Notes it connected at `now`; a clock set back takes nothing from it.
    fn see(&mut self, now: u64) {
        self.seen = Some(self.seen.unwrap_or_default().max(now));
        self.lapsed = None;
    }
}

fn shortened(name: &str) -> String {
    name.chars().take(80).collect()
}

/// A device the user revoked, as the file keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Revoked {
    id: String,
    /// When, in seconds since 1970.
    at: u64,
}

/// `seconds` as the milliseconds clients get.
fn millis(seconds: u64) -> u64 {
    seconds.saturating_mul(1000)
}

/// An open pairing code.
#[derive(Debug, Clone)]
struct Window {
    code: String,
    until: u64,
    attempts: u32,
}

/// What the network folder holds, and the code open now.
#[derive(Debug)]
pub struct Book {
    dir: PathBuf,
    devices: Vec<Device>,
    /// The devices the user revoked, the oldest first.
    revoked: Vec<Revoked>,
    /// The files of both are there but could not be read, so nothing is written over them until they can.
    unread: bool,
    settings: NetworkSettings,
    window: Option<Window>,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The entries of the list in the file at `path`, and whether all of them read. A damaged file is kept beside it as
/// `<name>.bad` before anything is written over it; an error where it cannot be read or kept so.
pub(crate) fn read_list<T: DeserializeOwned>(path: &Path) -> io::Result<(Vec<T>, bool)> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) if ide_core::atomic_write::is_torn(&bytes) => return Ok((Vec::new(), false)),
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), true)),
        Err(error) => return Err(error),
    };
    let entries = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes);
    let found = entries.as_ref().map_or(0, Vec::len);
    let read: Vec<T> = (entries.unwrap_or_default().into_iter())
        .filter_map(|entry| serde_json::from_value(entry).ok())
        .collect();
    let is_whole = read.len() == found && serde_json::from_slice::<Vec<serde::de::IgnoredAny>>(&bytes).is_ok();
    if !is_whole {
        let mut name = path.file_name().unwrap_or_default().to_owned();
        name.push(".bad");
        let bad = path.with_file_name(name);
        ide_wire_net::write_private(&bad, &bytes)?;
        ide_core::diag::report(
            "server",
            format!("{} is damaged; a copy is in {}", path.display(), bad.display()),
        );
    }
    Ok((read, is_whole))
}

fn read_lists(dir: &Path) -> io::Result<(Vec<Device>, Vec<Revoked>)> {
    let (devices, _) = read_list(&dir.join(DEVICES))?;
    let (mut revoked, is_whole) = read_list(&dir.join(REVOKED))?;
    if !is_whole {
        revoked.push(Revoked {
            id: LOST.to_owned(),
            at: now(),
        });
        let bytes = serde_json::to_vec_pretty(&revoked).unwrap_or_default();
        ide_wire_net::write_private(&dir.join(REVOKED), &bytes)?;
    }
    Ok((devices, revoked))
}

impl Book {
    /// The book kept in `dir`; settings that cannot be read count as the listener turned off.
    pub fn load(dir: &Path) -> Book {
        let file = dir.join(SETTINGS);
        let read = std::fs::read(&file).map(|bytes| {
            serde_json::from_slice(&bytes)
                .inspect_err(|error| ide_core::diag::report("server", format!("{}: {error}", file.display())))
                .ok()
        });
        let settings = read.unwrap_or(Some(NetworkSettings {
            listen: Listen::Automatic,
            port: ide_wire_net::DEFAULT_PORT,
            local_network: false,
        }));
        let settings = settings.unwrap_or(NetworkSettings {
            listen: Listen::Off,
            port: ide_wire_net::DEFAULT_PORT,
            local_network: false,
        });
        let mut book = Book {
            dir: dir.to_path_buf(),
            devices: Vec::new(),
            revoked: Vec::new(),
            unread: true,
            settings,
            window: None,
        };
        if let Err(error) = book.read_again() {
            ide_core::diag::report("server", error);
        }
        book
    }

    /// Reads the devices where that failed before; an error while it still does, when nothing may change them.
    pub fn read_again(&mut self) -> io::Result<()> {
        if !self.unread {
            return Ok(());
        }
        let (devices, revoked) = read_lists(&self.dir).map_err(|error| {
            let why = format!("the list of devices cannot be read and stays as it is: {error}");
            io::Error::new(error.kind(), why)
        })?;
        (self.devices, self.revoked, self.unread) = (devices, revoked, false);
        Ok(())
    }

    pub fn settings(&self) -> NetworkSettings {
        self.settings.clone()
    }

    pub fn set_settings(&mut self, settings: NetworkSettings) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(&settings).unwrap_or_default();
        self.settings = settings;
        self.write(SETTINGS, &bytes)
    }

    /// Whether the listener should run: unless the user turned it off, while a device is paired, a code is open or
    /// other servers want it.
    pub fn wants_listener(&mut self, for_servers: bool) -> bool {
        self.settings.listen == Listen::Automatic
            && (for_servers || !self.devices.is_empty() || self.pairing().is_some())
    }

    pub fn devices(&self) -> Vec<DeviceInfo> {
        let now = now();
        (self.devices.iter())
            .map(|device| DeviceInfo {
                id: device.id.clone(),
                name: device.name.clone(),
                paired_ms: millis(device.paired),
                seen_ms: device.seen.map(millis),
                lapsed: device.has_lapsed(now),
            })
            .collect()
    }

    /// The devices the user revoked, as far as they are remembered.
    pub fn revoked(&self) -> Vec<RevokedDevice> {
        (self.revoked.iter().filter(|revoked| revoked.id != LOST))
            .map(|revoked| RevokedDevice {
                id: revoked.id.clone(),
                revoked_ms: millis(revoked.at),
            })
            .collect()
    }

    /// Opens a new code in place of any open one.
    pub fn open_pairing(&mut self) -> io::Result<PairingCode> {
        let window = Window {
            code: ide_wire_net::opening::new_code()?,
            until: now() + CODE_LIFE.as_secs(),
            attempts: 0,
        };
        let code = PairingCode {
            code: window.code.clone(),
            until_ms: millis(window.until),
        };
        self.window = Some(window);
        Ok(code)
    }

    /// The open code, after dropping one that expired or is spent.
    pub fn pairing(&mut self) -> Option<PairingCode> {
        if self
            .window
            .as_ref()
            .is_some_and(|window| window.until <= now() || window.attempts >= CODE_ATTEMPTS)
        {
            self.window = None;
        }
        self.window.as_ref().map(|window| PairingCode {
            code: window.code.clone(),
            until_ms: millis(window.until),
        })
    }

    /// The code for one more pairing attempt, counting it.
    pub fn attempt(&mut self) -> Option<String> {
        self.pairing()?;
        let window = self.window.as_mut()?;
        window.attempts += 1;
        Some(window.code.clone())
    }

    fn find(&self, id: &str) -> Option<&Device> {
        let now = now();
        (self.devices.iter()).find(|device| device.id == id && !device.has_lapsed(now))
    }

    /// The keys device `id` may prove itself with, `None` once it lost its access.
    pub fn keys(&self, id: &str) -> Option<DeviceKeys> {
        self.find(id)?.keys()
    }

    /// The device whose present or next key `public` is, unless it lost its access.
    pub fn holder(&self, public: PublicKey) -> Option<String> {
        let now = now();
        (self.devices.iter())
            .find(|device| !device.has_lapsed(now) && device.keys().is_some_and(|keys| keys.include(public)))
            .map(|device| device.id.clone())
    }

    /// Device `id`, as an iPhone where its kind was not kept, which may do less; `None` once it lost its access.
    pub fn peer(&self, id: &str) -> Option<Peer> {
        self.find(id).map(|device| Peer {
            id: device.id.clone(),
            name: device.name.clone(),
            kind: device.kind.clone().unwrap_or(DeviceKind::Phone),
        })
    }

    /// Keeps a new device called `name` with a key made here, as a server from before key pairs did.
    #[cfg(any(test, feature = "testing"))]
    pub fn add(&mut self, name: &str) -> io::Result<(String, ide_wire_net::Key)> {
        let id = ide_wire_net::opening::new_device_id()?;
        let key = ide_wire_net::Key::new()?;
        self.change(|devices| {
            devices.push(Device {
                id: id.clone(),
                name: shortened(name),
                key: DeviceKey::Shared(key).to_text(),
                next: None,
                paired: now(),
                seen: None,
                kind: None,
                lapsed: None,
                more: serde_json::Map::new(),
            });
        })?;
        Ok((id, key))
    }

    /// Keeps a new device called `name` with its own `public` key, unless a device has that key already, which then
    /// stays as it is but for a kind that was unknown; its id. A lapsed device with that key makes room for it, as do the lapsed ones among
    /// `replaces`.
    pub fn register(
        &mut self,
        name: &str,
        public: PublicKey,
        kind: DeviceKind,
        replaces: &[String],
    ) -> io::Result<String> {
        self.read_again()?;
        let now = now();
        let held = (self.devices.iter()).find(|device| device.holds(public) && !device.has_lapsed(now));
        if let Some(device) = held {
            let (id, known) = (device.id.clone(), device.kind.is_some());
            if !known {
                self.change(|devices| {
                    if let Some(device) = devices.iter_mut().find(|device| device.id == id) {
                        device.kind = Some(kind);
                    }
                })?;
            }
            return Ok(id);
        }
        let id = public.device_id();
        self.change(|devices| {
            let makes_room = |device: &Device| device.has_lapsed(now) && replaces.contains(&device.id);
            devices.retain(|device| device.id != id && !device.holds(public) && !makes_room(device));
            devices.push(Device {
                id: id.clone(),
                name: shortened(name),
                key: DeviceKey::Public(public).to_text(),
                next: None,
                paired: now,
                seen: None,
                kind: Some(kind),
                lapsed: None,
                more: serde_json::Map::new(),
            });
        })?;
        if let Some(place) = self.revoked.iter().position(|known| known.id == id) {
            self.revoked.remove(place);
            self.write_revoked()?;
        }
        Ok(id)
    }

    /// Whether the user took the access of the device with the key `public`, or of one it was before, after the word
    /// `allowed` was given; without one, whenever that was.
    pub fn is_barred(&self, public: PublicKey, allowed: Option<&Allowance>) -> bool {
        if self.holder(public).is_some() {
            return false;
        }
        let own = public.device_id();
        let (at_ms, devices) = allowed.map_or((0, &[][..]), |allowed| (allowed.at_ms, &allowed.devices[..]));
        (self.revoked.iter())
            .filter(|revoked| at_ms <= millis(revoked.at))
            .any(|revoked| revoked.id == own || revoked.id == LOST || devices.contains(&revoked.id))
    }

    /// Ends the open code, which paired a device.
    pub fn spend_code(&mut self) {
        self.window = None;
    }

    /// Keeps `next` beside the key `current` that device `id` just proved, for good once this returns; an error when
    /// that is its key no longer or `next` is another device's.
    pub fn enroll(&mut self, id: &str, current: DeviceKey, next: PublicKey) -> io::Result<()> {
        if self.keys(id).is_none_or(|keys| keys.current != current) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "the device has another key"));
        }
        if (self.devices.iter()).any(|device| device.id != id && device.holds(next)) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "another device has the key",
            ));
        }
        self.change(|devices| {
            if let Some(device) = devices.iter_mut().find(|device| device.id == id) {
                device.next = Some(next.to_text());
            }
        })
    }

    /// Notes that device `id` connected by `key`, which from now on is its only one if it was the next.
    pub fn admitted(&mut self, id: &str, key: DeviceKey) {
        let Some(device) = self.devices.iter_mut().find(|device| device.id == id) else {
            return;
        };
        if let Some(keys) = device.keys()
            && keys.next.map(DeviceKey::Public) == Some(key)
        {
            device.key = key.to_text();
            device.next = None;
        }
        device.see(now());
        // Unwritten, the file still holds both keys, so the device gets in after a restart as well.
        if let Err(error) = self.write_devices() {
            ide_core::diag::report("server", format!("cannot keep the devices: {error}"));
        }
    }

    /// Looks for devices that stayed away for [`ABSENCE`]; those of `live` are connected and never do.
    pub fn lapse(&mut self, live: &[String]) -> io::Result<()> {
        self.lapse_at(now(), live)
    }

    fn lapse_at(&mut self, now: u64, live: &[String]) -> io::Result<()> {
        self.read_again()?;
        let mut devices = self.devices.clone();
        for device in devices.iter_mut().filter(|device| live.contains(&device.id)) {
            if device
                .seen
                .is_none_or(|seen| now > seen.saturating_add(SIGHT.as_secs()))
            {
                device.see(now);
            }
        }
        for device in &mut devices {
            device.lapse(now);
        }
        if devices == self.devices {
            return Ok(());
        }
        self.devices = devices;
        self.write_devices()
    }

    /// Forgets `id` and remembers that it was revoked, in memory even when the files cannot be written; whether it was
    /// paired.
    pub fn revoke(&mut self, id: &str) -> io::Result<bool> {
        self.read_again()?;
        let Some(place) = self.devices.iter().position(|device| device.id == id) else {
            return Ok(false);
        };
        let device = self.devices.remove(place);
        let remembered = self.remember(&device);
        self.write_devices()?;
        remembered.map(|()| true)
    }

    /// Remembers that the user revoked `device`, unless it is a Mac, which registers only itself.
    fn remember(&mut self, device: &Device) -> io::Result<()> {
        if device.kind == Some(DeviceKind::Mac) {
            return Ok(());
        }
        let (id, at) = (device.id.clone(), now());
        self.revoked.retain(|known| known.id != id);
        self.revoked.push(Revoked { id, at });
        let excess = self.revoked.len().saturating_sub(REMEMBERED);
        self.revoked.drain(..excess);
        self.write_revoked()
    }

    fn write_revoked(&self) -> io::Result<()> {
        self.write(REVOKED, &serde_json::to_vec_pretty(&self.revoked).unwrap_or_default())
    }

    /// Changes the devices on disk first, so nobody is told of what a restart would undo.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Device>)) -> io::Result<()> {
        self.read_again()?;
        let mut devices = self.devices.clone();
        change(&mut devices);
        self.write(DEVICES, &serde_json::to_vec_pretty(&devices).unwrap_or_default())?;
        self.devices = devices;
        Ok(())
    }

    fn write_devices(&self) -> io::Result<()> {
        self.write(DEVICES, &serde_json::to_vec_pretty(&self.devices).unwrap_or_default())
    }

    fn write(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        std::fs::set_permissions(&self.dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        ide_wire_net::write_private(&self.dir.join(name), bytes)
    }
}

#[cfg(test)]
mod tests;
