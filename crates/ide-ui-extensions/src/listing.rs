//! The lines of the page of extensions, worked out from the gallery's answer, what is installed and what runs.

use std::collections::HashMap;

use ide_extensions::{Entry, ExtensionId, Installed, Key, Kind, License, Origin, Support, Update, Use, Version};
use splat_i18n::{t, tf};

use crate::host::Decided;
use crate::shop::{Stock, Stocked};
use crate::words;

/// The two lists of the page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Discover,
    Installed,
}

/// What the page shows of the gallery.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub words: String,
    /// Only extensions with this kind of content.
    pub kind: Option<Kind>,
}

impl Query {
    fn names(&self, installed: &Installed) -> bool {
        let wanted = self.words.trim().to_lowercase();
        wanted.is_empty() || installed.name.to_lowercase().contains(&wanted)
    }

    /// Whether `version` has the content and words asked for, and something this app can use.
    fn takes(&self, version: &Stocked) -> bool {
        self.names(&version.installed)
            && self.kind.is_none_or(|kind| version.contents.contains(&kind))
            && version.contents.iter().any(|kind| kind.is_used())
    }
}

/// What a line's button does or says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Install(Version),
    /// It is being installed, so many percent done where that is known; the button cancels.
    Working(Option<u8>),
    /// Opens the look with a theme or icons of this package in use.
    Use(Key),
    /// Only another app uses it; this one can take it up without a download.
    Adopt(Key),
    /// Installed and switched on, with nothing to press.
    Ready,
    Off,
    Update(Version),
    /// It needs a newer version of the app.
    TooNew,
    /// Its code was built for an app of long ago.
    TooOld,
    /// Its files cannot be read.
    Broken,
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub id: ExtensionId,
    pub title: String,
    pub detail: String,
    /// Whether `detail` says what is wrong with it.
    pub failed: bool,
    pub action: Action,
    /// Whether it is switched on, for a line of what is installed.
    pub enabled: Option<bool>,
}

impl Line {
    /// The line where the app cannot use the extension's code or grammar because of `trouble`.
    #[must_use]
    pub fn troubled(self, trouble: Option<String>) -> Line {
        match trouble {
            Some(why) => Line {
                detail: why,
                failed: true,
                ..self
            },
            None => self,
        }
    }
}

/// What stands below the list about the chosen line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Detail {
    pub title: String,
    /// Its paragraphs, none of them empty.
    pub text: Vec<String>,
    pub project: Option<String>,
    /// Whether it is switched on, for one this app installed.
    pub enabled: Option<bool>,
    /// What the user decided its code may do, for one this app installed.
    pub rights: Vec<Decided>,
}

/// The installations that run, by what they install, with their percentage.
pub type Working = HashMap<ExtensionId, Option<u8>>;

fn uses(version: &Stocked) -> bool {
    version.installed.used != Use::No
}

/// The version of `id` this app has, or else one another app has.
pub fn stocked<'a>(stock: &'a Stock, id: &ExtensionId) -> Option<&'a Stocked> {
    let mut versions = stock.versions.iter().filter(|version| version.installed.key.id == *id);
    versions
        .clone()
        .find(|version| uses(version))
        .or_else(|| versions.next_back())
}

/// What the button of an installed version does while nothing newer is known.
fn at_rest(version: &Stocked) -> Action {
    let key = &version.installed.key;
    match version.installed.used {
        Use::No => Action::Adopt(key.clone()),
        Use::Off => Action::Off,
        Use::On if version.themes.is_empty() && version.icon_sets.is_empty() => Action::Ready,
        Use::On => Action::Use(key.clone()),
    }
}

/// The lines of what the gallery offers; `number` writes a count as the user's region does.
pub fn offered(entries: &[Entry], stock: &Stock, working: &Working, number: &dyn Fn(u64) -> String) -> Vec<Line> {
    entries
        .iter()
        .map(|entry| Line {
            id: entry.id.clone(),
            title: entry.name.clone(),
            detail: joined([
                words::kinds(entry.provides.iter().filter(|kind| kind.is_used())),
                tf("{} Downloads", &[&number(entry.downloads)]),
                if entry.carries_code() { t("führt Code aus") } else { "" }.to_owned(),
            ]),
            failed: false,
            action: offer(entry, stock, working),
            enabled: None,
        })
        .collect()
}

/// The lines of what only other apps have and the gallery's `entries` leave out, which this app can take up without a
/// download, only those with `query`'s content and words.
pub fn shared(entries: &[Entry], stock: &Stock, working: &Working, query: &Query) -> Vec<Line> {
    let mut versions: Vec<&Stocked> = (stock.versions.iter())
        .filter(|version| {
            let id = &version.installed.key.id;
            !uses(version)
                && stocked(stock, id).is_some_and(|own| std::ptr::eq(own, *version))
                && entries.iter().all(|entry| entry.id != *id)
        })
        .filter(|version| query.takes(version))
        .collect();
    versions.sort_by_key(|version| version.installed.name.to_lowercase());
    let line = |version: &Stocked| Line {
        id: version.installed.key.id.clone(),
        title: version.installed.name.clone(),
        detail: joined([
            version_words(&version.installed.key),
            words::kinds(version.contents.iter().filter(|kind| kind.is_used())),
            if version.carries_code {
                t("führt Code aus").to_owned()
            } else {
                users(version)
            },
        ]),
        failed: false,
        action: (working.get(&version.installed.key.id))
            .map_or_else(|| at_rest(version), |percent| Action::Working(*percent)),
        enabled: None,
    };
    versions.into_iter().map(line).collect()
}

fn offer(entry: &Entry, stock: &Stock, working: &Working) -> Action {
    if let Some(percent) = working.get(&entry.id) {
        return Action::Working(*percent);
    }
    let support = entry.support();
    let installed = stocked(stock, &entry.id).filter(|version| {
        uses(version) || (version.installed.origin == Origin::Gallery && version.installed.key.version == entry.version)
    });
    match (installed, support) {
        (Some(version), Support::Works) if is_newer(entry, version) => Action::Update(entry.version.clone()),
        (Some(version), _) => at_rest(version),
        (None, Support::Works) => Action::Install(entry.version.clone()),
        (None, Support::TooNew) => Action::TooNew,
        (None, Support::TooOld) => Action::TooOld,
    }
}

fn is_newer(entry: &Entry, version: &Stocked) -> bool {
    version.installed.origin == Origin::Gallery && entry.version.is_newer_than(&version.installed.key.version)
}

/// The lines of what this app has installed and can use something of, only those with `query`'s content and words.
pub fn installed(stock: &Stock, updates: &[Update], working: &Working, query: &Query) -> Vec<Line> {
    let mut versions: Vec<&Stocked> = stock
        .versions
        .iter()
        .filter(|version| uses(version) && query.takes(version))
        .collect();
    versions.sort_by_key(|version| version.installed.name.to_lowercase());
    let broken = stock
        .broken
        .iter()
        .filter(|(installed, _)| installed.used != Use::No && query.kind.is_none() && query.names(installed))
        .map(|(installed, _)| Line {
            id: installed.key.id.clone(),
            title: installed.name.clone(),
            detail: joined([version_words(&installed.key), t("beschädigt").to_owned(), String::new()]),
            failed: false,
            action: Action::Broken,
            enabled: Some(installed.used == Use::On),
        });
    let lines = versions.into_iter().map(|version| {
        let id = &version.installed.key.id;
        let update = updates.iter().find(|update| update.id == *id);
        let newer = update.and_then(|update| update.entry.as_ref());
        Line {
            id: id.clone(),
            title: version.installed.name.clone(),
            detail: joined([
                version_words(&version.installed.key),
                words::kinds(version.contents.iter().filter(|kind| kind.is_used())),
                match (newer, update.and_then(|update| update.needs_app.as_ref())) {
                    (Some(entry), _) => tf("Version {} verfügbar", &[entry.version.as_str()]),
                    (None, Some(later)) => tf("Version {} braucht eine neuere App", &[later.as_str()]),
                    (None, None) => users(version),
                },
            ]),
            failed: false,
            action: match (working.get(id), newer) {
                (Some(percent), _) => Action::Working(*percent),
                (None, Some(entry)) if is_newer(entry, version) => Action::Update(entry.version.clone()),
                _ => at_rest(version),
            },
            enabled: Some(version.installed.used == Use::On),
        }
    });
    lines.chain(broken).collect()
}

fn version_words(key: &Key) -> String {
    tf("Version {}", &[key.version.as_str()])
}

/// Which other apps use this version.
fn users(version: &Stocked) -> String {
    let names: Vec<&str> = version
        .installed
        .others
        .iter()
        .map(|user| user.app.name.as_str())
        .collect();
    if names.is_empty() {
        String::new()
    } else {
        tf("auch in {}", &[&names.join(", ")])
    }
}

/// What is known of the extension `id`, from what is installed and from the gallery's entry.
pub fn detail(id: &ExtensionId, entry: Option<&Entry>, stock: &Stock) -> Option<Detail> {
    if let Some((installed, why)) = stock.broken.iter().find(|(installed, _)| installed.key.id == *id) {
        return Some(Detail {
            title: installed.name.clone(),
            text: vec![words::failure(why)],
            project: None,
            enabled: (installed.used != Use::No).then_some(installed.used == Use::On),
            rights: Vec::new(),
        });
    }
    let version = stocked(stock, id);
    let (name, description, authors, project) = match (version, entry) {
        (Some(version), _) => (
            &version.installed.name,
            &version.description,
            &version.authors,
            &version.repository,
        ),
        (None, Some(entry)) => (&entry.name, &entry.description, &entry.authors, &entry.repository),
        (None, None) => return None,
    };
    let contents = match (version, entry) {
        (Some(version), _) => &version.contents,
        (None, Some(entry)) => &entry.provides,
        (None, None) => return None,
    };
    let unused: Vec<Kind> = contents.iter().copied().filter(|kind| !kind.is_used()).collect();
    let license = version.map_or(&License::Unknown, |version| &version.license);
    let origin = version.map(|version| {
        format!(
            "{} · {}",
            version_words(&version.installed.key),
            words::origin(&version.installed.origin)
        )
    });
    let authors = if authors.is_empty() {
        t("Autor unbekannt").to_owned()
    } else {
        tf("Von {}", &[&authors.join(", ")])
    };
    let text = [
        description.clone(),
        joined([authors, words::license(license), String::new()]),
        origin.unwrap_or_default(),
        version.map(looks).unwrap_or_default(),
        if unused.is_empty() {
            String::new()
        } else {
            tf("Wird nicht verwendet: {}", &[&words::kinds(&unused)])
        },
    ];
    Some(Detail {
        title: name.clone(),
        text: text.into_iter().filter(|part| !part.is_empty()).collect(),
        project: project.clone(),
        enabled: version
            .filter(|version| uses(version))
            .map(|version| version.installed.used == Use::On),
        rights: Vec::new(),
    })
}

/// The themes and sets of icons in `version`, by name.
fn looks(version: &Stocked) -> String {
    let mut names: Vec<&str> = Vec::new();
    let themes = version.themes.iter().map(|theme| theme.name.as_str());
    for name in themes.chain(version.icon_sets.iter().map(|set| set.name.as_str())) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.is_empty() {
        String::new()
    } else {
        tf("Enthält: {}", &[&names.join(", ")])
    }
}

/// The parts that say something, separated by dots.
fn joined(parts: [String; 3]) -> String {
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    parts.join(" · ")
}

/// The theme of a package to use first: one as dark as the windows are now, else any; the plain one rather than its
/// variant with a longer name, such as "Dawn" before "Dawn - No Italics".
pub fn first_theme(version: &Stocked, dark: bool) -> Option<&str> {
    let names = version
        .themes
        .iter()
        .filter(|theme| theme.dark == dark)
        .map(|theme| theme.name.as_str());
    let first = names
        .clone()
        .next()
        .or_else(|| version.themes.first().map(|theme| theme.name.as_str()))?;
    names
        .filter(|name| first.starts_with(name))
        .min_by_key(|name| name.len())
        .or(Some(first))
}

#[cfg(test)]
mod tests;
