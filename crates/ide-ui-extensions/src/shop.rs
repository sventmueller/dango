//! What an app does with extensions off the main thread: the store both apps share, the gallery, and what the installed
//! packages hold.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ide_core::{Cancel, LockRepairing};
use ide_extensions::{
    App, Error, ExtensionId, Gallery, IconTheme, Installed, Installer, Key, Kind, License, Listing, Package, Source,
    Store, Update, Use, Version,
};
use ide_net::Net;
use ide_net::install::Progress;
use ide_process::Supervisor;
use ide_theme::Theme;

/// The gallery and the store as one app uses them; every call waits for the disk or the network.
pub struct Shop {
    root: PathBuf,
    app: App,
    net: Arc<dyn Net>,
    gallery: Gallery,
    /// The login shell's environment, which git runs in.
    environment: fn() -> Vec<(String, String)>,
    store: Mutex<Option<Arc<Store>>>,
}

/// An installed version and what is in it.
#[derive(Debug, Clone)]
pub struct Stocked {
    pub installed: Installed,
    pub contents: BTreeSet<Kind>,
    pub themes: Vec<Theme>,
    pub icon_sets: Vec<IconTheme>,
    pub description: String,
    pub authors: Vec<String>,
    pub repository: Option<String>,
    pub license: License,
    pub carries_code: bool,
}

/// What is installed on this Mac.
#[derive(Debug, Default)]
pub struct Stock {
    pub versions: Vec<Stocked>,
    /// The packages this app has switched on; their files stay on the disk as long as the stock is held.
    pub enabled: Vec<Package>,
    /// The files of the themes in `enabled`, each with its theme.
    pub themes: Vec<(PathBuf, Theme)>,
    /// The files with snippets in `enabled`; none for an app without languages.
    pub snippets: Vec<PathBuf>,
    /// The installed versions that cannot be read, and why.
    pub broken: Vec<(Installed, Error)>,
}

impl Stock {
    /// The file icons of the switched-on packages.
    pub fn icon_sets(&self) -> impl Iterator<Item = &IconTheme> {
        self.used().flat_map(|version| &version.icon_sets)
    }

    /// The versions this app has switched on.
    pub fn used(&self) -> impl Iterator<Item = &Stocked> {
        self.versions.iter().filter(|version| version.installed.used == Use::On)
    }
}

impl Shop {
    /// The gallery and the store this Mac's apps share, git running in what `environment` gives.
    pub fn shared(environment: fn() -> Vec<(String, String)>) -> Shop {
        Shop::reached(Arc::new(ide_extensions::client()), environment)
    }

    /// As [`Shop::shared`], the gallery reached through `net`.
    pub fn reached(net: Arc<dyn Net>, environment: fn() -> Vec<(String, String)>) -> Shop {
        Shop {
            root: Store::shared_folder(),
            app: App::current(),
            gallery: Gallery::new(Arc::clone(&net), ide_core::paths::cache_dir().join("extensions")),
            net,
            environment,
            store: Mutex::new(None),
        }
    }

    /// The store, opened at its first use; one that failed to open is tried again.
    pub fn store(&self) -> Result<Arc<Store>, Error> {
        let mut store = self.store.lock_or_reset("the open extension store");
        if let Some(open) = &*store {
            return Ok(Arc::clone(open));
        }
        let open = Arc::new(Store::open(&self.root, self.app.clone())?);
        *store = Some(Arc::clone(&open));
        Ok(open)
    }

    /// What is installed now.
    pub fn stock(&self) -> Result<Stock, Error> {
        let store = self.store()?;
        store.sweep()?;
        let mut stock = Stock::default();
        for installed in store.installed()? {
            // Removed, and still on the disk only while something here holds its files.
            if installed.used == Use::No && installed.others.is_empty() {
                continue;
            }
            match stocked(&store, &installed) {
                Ok((version, package, themes)) => {
                    if installed.used == Use::On {
                        #[cfg(feature = "languages")]
                        stock.snippets.extend(snippets(&package)?);
                        stock.enabled.push(package);
                        stock.themes.extend(themes);
                    }
                    stock.versions.push(version);
                }
                Err(error) => {
                    ide_core::diag::report("extension", format!("{}: {error}", installed.key));
                    stock.broken.push((installed, error));
                }
            }
        }
        Ok(stock)
    }

    pub fn search(&self, words: &str, kind: Option<Kind>) -> Result<Listing, Error> {
        self.gallery.search(words, kind)
    }

    /// The answer kept from the last such search.
    pub fn kept(&self, words: &str, kind: Option<Kind>) -> Option<Listing> {
        self.gallery.kept(words, kind).ok().flatten()
    }

    pub fn updates(&self, installed: &[(ExtensionId, Version)]) -> Result<Vec<Update>, Error> {
        self.gallery.updates(installed)
    }

    /// Installs from `source` for this app.
    pub fn install(&self, source: &Source, cancel: &Cancel, progress: &mut dyn FnMut(Progress)) -> Result<Key, Error> {
        let store = self.store()?;
        let env = match source {
            Source::Git { .. } => (self.environment)(),
            Source::Gallery { .. } | Source::Folder(_) | Source::Archive(_) => Vec::new(),
        };
        let installer = Installer {
            store: &store,
            net: &*self.net,
            supervisor: Supervisor::global(),
            env: &env,
        };
        installer.install(source, cancel, progress)
    }
}

/// The files with snippets in `package`; one that cannot be read is written to the log.
#[cfg(feature = "languages")]
fn snippets(package: &Package) -> Result<Vec<PathBuf>, Error> {
    let read = package.snippets()?;
    for problem in &read.problems {
        let of = &package.manifest().id;
        ide_core::diag::report("extension file", format!("{of} {}: {}", problem.file, problem.why));
    }
    Ok(read.items)
}

type Opened = (Stocked, Package, Vec<(PathBuf, Theme)>);

fn stocked(store: &Store, installed: &Installed) -> Result<Opened, Error> {
    let package = store.package(&installed.key)?;
    let manifest = package.manifest();
    let themes = package.themes()?;
    let icons = package.icon_themes()?;
    for problem in themes.problems.iter().chain(&icons.problems) {
        ide_core::diag::report(
            "extension file",
            format!("{} {}: {}", installed.key, problem.file, problem.why),
        );
    }
    let themes: Vec<(PathBuf, Theme)> = themes
        .items
        .into_iter()
        .map(|theme| (theme.file, theme.theme))
        .collect();
    let version = Stocked {
        installed: installed.clone(),
        contents: package.contents()?,
        themes: themes.iter().map(|(_, theme)| theme.clone()).collect(),
        icon_sets: icons.items,
        description: manifest.description.clone(),
        authors: manifest.authors.clone(),
        repository: manifest.repository.clone(),
        license: package.license().clone(),
        carries_code: package.carries_code(),
    };
    Ok((version, package, themes))
}
