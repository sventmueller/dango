//! What this crate's tests share: small packages written for them, as folders and as archives.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use ide_core::Cancel;
use ide_core::testing::{Scratch, scratch};
use ide_net::unpack::testing::{Entry, tar};
use ide_net::{Download, Net};
use ide_process::Supervisor;

use crate::error::Error;
use crate::id::Key;
use crate::install::{Installer, Source};
use crate::store::{App, Store};

pub(crate) const THEME: &str = r##"{"name": "Dusk", "themes": [
    {"name": "Dusk Dark", "appearance": "dark", "style": {"background": "#101018"}},
    {"name": "Dusk Light", "appearance": "light", "style": {}}]}"##;

pub(crate) const ICONS: &str = r#"{"name": "Dusk", "themes": [{"name": "Dusk", "appearance": "dark",
    "file_suffixes": {"rs": "rust"}, "file_icons": {"rust": {"path": "./icons/rust.svg"}}}]}"#;

/// The manifest of the theme package `id` in `version`.
pub(crate) fn manifest(id: &str, version: &str) -> String {
    format!(
        "id = \"{id}\"\nname = \"{id}\"\nversion = \"{version}\"\nschema_version = 1\nthemes = [\"themes/dusk.json\"]\n"
    )
}

/// A new folder with `files`, by path and text.
pub(crate) fn folder(files: &[(&str, &str)]) -> Scratch {
    let dir = scratch("extensions-package");
    for (name, text) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

/// A folder with the theme package `id` in `version`.
pub(crate) fn theme_package(id: &str, version: &str) -> Scratch {
    folder(&[("extension.toml", &manifest(id, version)), ("themes/dusk.json", THEME)])
}

/// The archive of the theme package `id` in `version` as the gallery packs it.
pub(crate) fn theme_archive(id: &str, version: &str) -> Vec<u8> {
    let manifest = manifest(id, version);
    gzip(&tar(&[
        Entry::Dir("./"),
        Entry::File("./extension.toml", manifest.as_bytes(), 0o644),
        Entry::Dir("./themes/"),
        Entry::File("./themes/dusk.json", THEME.as_bytes(), 0o644),
    ]))
}

pub(crate) fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

/// The store in `root` as the app `id` opens it.
pub(crate) fn store(root: &Path, id: &str) -> Store {
    let app = App {
        id: id.into(),
        name: id.to_uppercase(),
    };
    Store::open(root, app).unwrap()
}

/// Installs from `source` with `net` as the network.
pub(crate) fn install_with(store: &Store, net: &dyn Net, source: &Source) -> Result<Key, Error> {
    let env: Vec<(String, String)> = [
        ("PATH", "/usr/bin:/bin"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("HOME", "/nonexistent"),
    ]
    .map(|(name, value)| (name.into(), value.into()))
    .into();
    let installer = Installer {
        store,
        net,
        supervisor: &Supervisor::new(),
        env: &env,
    };
    installer.install(source, &Cancel::new(), &mut |_| {})
}

/// Installs the theme package `id` in `version` from a folder.
pub(crate) fn put(store: &Store, id: &str, version: &str) -> Key {
    let package = theme_package(id, version);
    install_with(store, &Canned::default(), &Source::Folder(package.to_path_buf())).unwrap()
}

/// Recorded answers by address, and what was asked; clones share it.
#[derive(Clone, Default)]
pub(crate) struct Canned(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    answers: HashMap<String, (Vec<u8>, bool)>,
    asked: Vec<String>,
}

impl Canned {
    pub(crate) fn answer(&self, address: &str, bytes: &[u8]) {
        self.0
            .lock()
            .unwrap()
            .answers
            .insert(address.into(), (bytes.to_vec(), false));
    }

    /// Answers with `bytes` and then loses the connection.
    pub(crate) fn break_after(&self, address: &str, bytes: &[u8]) {
        self.0
            .lock()
            .unwrap()
            .answers
            .insert(address.into(), (bytes.to_vec(), true));
    }

    pub(crate) fn go_offline(&self) {
        self.0.lock().unwrap().answers.clear();
    }

    pub(crate) fn asked(&self) -> Vec<String> {
        self.0.lock().unwrap().asked.clone()
    }
}

struct Lost;

impl Read for Lost {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::ConnectionReset.into())
    }
}

impl Net for Canned {
    fn get(&self, url: &str, _: &str) -> io::Result<Download> {
        let mut state = self.0.lock().unwrap();
        state.asked.push(url.to_string());
        let (bytes, breaks) = state.answers.get(url).cloned().ok_or(io::ErrorKind::NotConnected)?;
        let body = io::Cursor::new(bytes);
        Ok(Download {
            length: None,
            body: if breaks {
                Box::new(body.chain(Lost))
            } else {
                Box::new(body)
            },
        })
    }
}
