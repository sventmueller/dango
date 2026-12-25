//! Extension packages without a window: what a package holds ([`Package`], [`Manifest`]), its themes, file icons
//! ([`IconTheme`]) and, with the feature `languages`, snippets and languages; the store two apps share ([`Store`],
//! E536); installing from the gallery, a folder, an archive or a git address ([`Installer`], E534, E535); and the
//! gallery itself ([`Gallery`], E533).
//!
//! Everything here reads the disk or the network and belongs on a worker thread. A package is untrusted data: nothing
//! in this crate runs code of one, and [`Package::carries_code`] only says that it brings some (E551).
//!
//! ```
//! use ide_extensions::{App, Store};
//!
//! let root = std::env::temp_dir().join(format!("ide-extensions-doc-{}", std::process::id()));
//! let store = Store::open(&root, App { id: "local.editor".into(), name: "Editor".into() })?;
//! assert!(store.installed()?.is_empty());
//! # drop(store);
//! # std::fs::remove_dir_all(&root)?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![forbid(unsafe_code)]

mod error;
mod files;
mod gallery;
mod git;
mod icons;
mod id;
mod install;
mod kind;
#[cfg(feature = "languages")]
mod languages;
mod license;
mod manifest;
mod package;
mod store;
#[cfg(test)]
mod testing;
mod text;

pub use error::Error;
pub use gallery::{Entry, Gallery, LONGEST_LIST, Listing, OPERATOR, Update, client};
pub use git::GitAddress;
pub use icons::{IconTheme, matching};
pub use id::{BadName, Digest, ExtensionId, Key, Version};
pub use install::{Installer, Source};
pub use kind::{Kind, Support};
#[cfg(feature = "languages")]
pub use languages::Language;
pub use license::License;
pub use manifest::{Code, Grammar, LanguageServer, Manifest};
pub use package::{Package, PackagedTheme, Problem, Read};
pub use store::{App, Installed, Origin, Removal, Store, Use, User};
