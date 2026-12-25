//! What the app keeps of installed packages with languages: which there are, the extensions at work, what they wait for
//! and what they asked other servers to be told.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use ide_core::sync::LockRepairing;
use ide_extension_host::{Decision, Extensions, Grammar, Highlighter, Right, Status};
use ide_extensions::{ExtensionId, Package};
use objc2::rc::Retained;
use objc2_app_kit::{NSAlert, NSTextField};
use serde_json::Value;

use crate::catalog::Catalog;
use crate::consent::Questions;

/// A server by its extension and its id there.
pub(crate) type ServerKey = (String, String);

/// What packages' servers add to another server, by who wants it.
pub(crate) type Extras = BTreeMap<ServerKey, Extra>;

#[derive(Default)]
pub(crate) struct Packaged {
    pub(crate) catalog: RefCell<Arc<Catalog>>,
    /// The packages the catalog is or will be of.
    pub(crate) packages: RefCell<Vec<Package>>,
    /// Counts the catalogs asked for, so that a late one does not replace a newer.
    pub(crate) asked: std::cell::Cell<u64>,
    pub(crate) engine: Arc<Engine>,
    /// How far the servers being looked for are, by extension and server.
    pub(crate) loading: RefCell<BTreeMap<ServerKey, Status>>,
    pub(crate) questions: RefCell<Questions>,
    pub(crate) dialogs: RefCell<Vec<Dialog>>,
    /// Why the code or a grammar of an extension does not run here.
    pub(crate) troubles: RefCell<BTreeMap<ExtensionId, String>>,
    /// The user's decisions as last read; none for an extension that was not asked about.
    pub(crate) rights: RefCell<BTreeMap<ExtensionId, Vec<(Right, Decision)>>>,
    /// What packages' servers want the app's TypeScript server to be told, by the window's folder.
    pub(crate) extras: RefCell<BTreeMap<PathBuf, Extras>>,
}

/// Tells one package's colours for a language from others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColourKey {
    pub(crate) package: PathBuf,
    pub(crate) language: String,
}

/// The highlighter and the grammars open documents use.
#[derive(Default)]
pub(crate) struct Highlighting {
    pub(crate) highlighter: Option<Arc<Highlighter>>,
    pub(crate) grammars: Vec<(ColourKey, Weak<Grammar>)>,
}

/// What a package's server adds to another server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Extra {
    pub(crate) options: Option<Value>,
    pub(crate) settings: Option<Value>,
}

impl Extra {
    /// Whether it brings TypeScript's server a plugin for the files of `language_id`.
    pub(crate) fn teaches(&self, language_id: &str) -> bool {
        let plugins = self.settings.as_ref().and_then(|settings| {
            // The keys as the protocol nests them, or joined by dots as settings files write them.
            settings
                .pointer("/vtsls/tsserver/globalPlugins")
                .or_else(|| settings.pointer("/vtsls.tsserver.globalPlugins"))
        });
        let mut languages = plugins
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|plugin| plugin.get("languages")?.as_array())
            .flatten();
        languages.any(|language| language.as_str() == Some(language_id))
    }
}

/// An open question for rights.
pub(crate) struct Dialog {
    /// Tells it from a later one of the same extension.
    pub(crate) number: u64,
    pub(crate) extension: ExtensionId,
    pub(crate) alert: Retained<NSAlert>,
    pub(crate) list: Retained<NSTextField>,
}

/// The extensions at work, from their first use until the app quits.
#[derive(Default)]
pub(crate) struct Engine {
    at_work: Mutex<AtWork>,
    /// The extensions whose last question the user closed without an answer.
    unanswered: Mutex<BTreeSet<ExtensionId>>,
    highlighting: Mutex<Highlighting>,
}

impl Engine {
    pub(crate) fn at_work(&self) -> MutexGuard<'_, AtWork> {
        self.at_work.lock_repairing("the extensions at work", |_| {})
    }

    pub(crate) fn unanswered(&self) -> MutexGuard<'_, BTreeSet<ExtensionId>> {
        self.unanswered.lock_or_reset("the extensions without an answer")
    }

    pub(crate) fn highlighting(&self) -> MutexGuard<'_, Highlighting> {
        self.highlighting.lock_or_reset("the grammars of extensions")
    }
}

#[derive(Default)]
pub(crate) enum AtWork {
    #[default]
    NotYet,
    Yes(Extensions),
    /// The app quits.
    Over,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_plugin_teaches_typescript_the_languages_it_names() {
        let plugin = json!([{"name": "@vue/typescript-plugin", "languages": ["vue"]}]);
        let extra = Extra {
            options: None,
            settings: Some(json!({"vtsls": {"tsserver": {"globalPlugins": plugin}}})),
        };
        assert!(extra.teaches("vue"));
        assert!(!extra.teaches("svelte"));
        let silent = Extra {
            options: Some(json!({})),
            settings: None,
        };
        assert!(!silent.teaches("vue"));
    }
}
