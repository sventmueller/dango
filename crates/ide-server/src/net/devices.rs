//! The devices paired with the server, the open pairing code, and the listener's settings, kept in the server's
//! network folder with rights for its user alone.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ide_wire::{DeviceInfo, Listen, NetworkSettings, PairingCode};
use ide_wire_net::Key;
use serde::{Deserialize, Serialize};

const DEVICES: &str = "devices.json";
const SETTINGS: &str = "network.json";

/// How long a pairing code works.
pub(crate) const CODE_LIFE: Duration = Duration::from_secs(10 * 60);
/// How many pairings a code allows before it is spent, right or wrong, since each one is a guess at it.
pub(crate) const CODE_ATTEMPTS: u32 = 5;

/// One paired device with its key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Device {
    id: String,
    name: String,
    key: String,
    paired: u64,
    #[serde(default)]
    seen: Option<u64>,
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
pub(crate) struct Book {
    dir: PathBuf,
    devices: Vec<Device>,
    settings: NetworkSettings,
    window: Option<Window>,
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Book {
    /// The book kept in `dir`; what cannot be read counts as empty.
    pub(crate) fn load(dir: &Path) -> Book {
        let devices = std::fs::read(dir.join(DEVICES))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let settings = std::fs::read(dir.join(SETTINGS))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(NetworkSettings {
                listen: Listen::Automatic,
                port: ide_wire_net::DEFAULT_PORT,
            });
        Book {
            dir: dir.to_path_buf(),
            devices,
            settings,
            window: None,
        }
    }

    pub(crate) fn settings(&self) -> NetworkSettings {
        self.settings
    }

    pub(crate) fn set_settings(&mut self, settings: NetworkSettings) -> io::Result<()> {
        self.settings = settings;
        self.write(SETTINGS, &serde_json::to_vec_pretty(&settings).unwrap_or_default())
    }

    /// Whether the listener should run: unless the user turned it off, while a device is paired or a code is open.
    pub(crate) fn wants_listener(&mut self) -> bool {
        self.settings.listen == Listen::Automatic && (!self.devices.is_empty() || self.pairing().is_some())
    }

    pub(crate) fn devices(&self) -> Vec<DeviceInfo> {
        self.devices
            .iter()
            .map(|device| DeviceInfo {
                id: device.id.clone(),
                name: device.name.clone(),
                paired: device.paired,
                seen: device.seen,
            })
            .collect()
    }

    /// Opens a new code in place of any open one.
    pub(crate) fn open_pairing(&mut self) -> io::Result<PairingCode> {
        let window = Window {
            code: ide_wire_net::opening::new_code()?,
            until: now() + CODE_LIFE.as_secs(),
            attempts: 0,
        };
        let code = PairingCode {
            code: window.code.clone(),
            until: window.until,
        };
        self.window = Some(window);
        Ok(code)
    }

    /// The open code, after dropping one that expired or is spent.
    pub(crate) fn pairing(&mut self) -> Option<PairingCode> {
        if self
            .window
            .as_ref()
            .is_some_and(|window| window.until <= now() || window.attempts >= CODE_ATTEMPTS)
        {
            self.window = None;
        }
        self.window.as_ref().map(|window| PairingCode {
            code: window.code.clone(),
            until: window.until,
        })
    }

    /// The code for one more pairing attempt, counting it.
    pub(crate) fn attempt(&mut self) -> Option<String> {
        self.pairing()?;
        let window = self.window.as_mut()?;
        window.attempts += 1;
        Some(window.code.clone())
    }

    pub(crate) fn key(&self, id: &str) -> Option<Key> {
        let device = self.devices.iter().find(|device| device.id == id)?;
        Key::from_hex(&device.key)
    }

    /// The device called `name` that a trusted client paired without a code, made when there is none, so asking again
    /// after an answer got lost leaves no second device behind.
    pub(crate) fn kept(&mut self, name: &str) -> io::Result<(String, Key)> {
        let name: String = name.chars().take(80).collect();
        let found = (self.devices.iter().rev())
            .find(|device| device.name == name)
            .and_then(|device| Some((device.id.clone(), Key::from_hex(&device.key)?)));
        match found {
            Some(kept) => Ok(kept),
            None => self.add(&name),
        }
    }

    /// Keeps a new device called `name`; the code that paired it is spent.
    pub(crate) fn add(&mut self, name: &str) -> io::Result<(String, Key)> {
        let id = ide_wire_net::opening::new_device_id()?;
        let key = Key::new()?;
        self.devices.push(Device {
            id: id.clone(),
            name: name.chars().take(80).collect(),
            key: key.to_hex(),
            paired: now(),
            seen: None,
        });
        self.window = None;
        self.write_devices()?;
        Ok((id, key))
    }

    /// Notes that `id` connected.
    pub(crate) fn seen(&mut self, id: &str) {
        if let Some(device) = self.devices.iter_mut().find(|device| device.id == id) {
            device.seen = Some(now());
            let _ = self.write_devices();
        }
    }

    /// Forgets `id`; whether it was paired.
    pub(crate) fn revoke(&mut self, id: &str) -> io::Result<bool> {
        let before = self.devices.len();
        self.devices.retain(|device| device.id != id);
        if self.devices.len() == before {
            return Ok(false);
        }
        self.write_devices()?;
        Ok(true)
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
mod tests {
    use super::*;

    #[test]
    fn a_device_is_kept_privately_until_it_is_revoked() {
        let dir = ide_core::testing::Scratch::new("server-devices");
        let mut book = Book::load(dir.path());
        assert!(!book.wants_listener());
        book.open_pairing().unwrap();
        assert!(book.wants_listener(), "an open code needs the listener");
        let (id, key) = book.add("iPhone").unwrap();
        assert!(book.pairing().is_none(), "the code is spent");
        let mut again = Book::load(dir.path());
        assert_eq!(again.key(&id), Some(key));
        let mode = std::fs::metadata(dir.path().join(DEVICES)).unwrap().permissions();
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777, 0o600);
        assert!(again.wants_listener());
        assert!(again.revoke(&id).unwrap());
        assert_eq!(again.key(&id), None);
        assert!(!again.wants_listener());
    }

    #[test]
    fn a_device_paired_without_a_code_is_made_once_per_name() {
        let dir = ide_core::testing::Scratch::new("server-kept");
        let mut book = Book::load(dir.path());
        let first = book.kept("iPhone").unwrap();
        assert!(book.kept("iPhone").unwrap() == first, "asked again, the same device");
        assert_ne!(book.kept("Mac").unwrap().0, first.0);
        assert_eq!(book.devices().len(), 2);
        assert!(book.revoke(&first.0).unwrap());
        assert_ne!(
            book.kept("iPhone").unwrap().0,
            first.0,
            "a revoked device is not handed out again"
        );
    }

    #[test]
    fn a_code_allows_a_few_attempts_only() {
        let dir = ide_core::testing::Scratch::new("server-code");
        let mut book = Book::load(dir.path());
        let code = book.open_pairing().unwrap().code;
        for _ in 0..CODE_ATTEMPTS {
            assert_eq!(book.attempt(), Some(code.clone()));
        }
        assert_eq!(book.attempt(), None);
    }

    #[test]
    fn turned_off_the_listener_stays_off_with_devices() {
        let dir = ide_core::testing::Scratch::new("server-off");
        let mut book = Book::load(dir.path());
        book.add("Mac").unwrap();
        book.set_settings(NetworkSettings {
            listen: Listen::Off,
            port: 1,
        })
        .unwrap();
        assert!(!Book::load(dir.path()).wants_listener());
    }
}
