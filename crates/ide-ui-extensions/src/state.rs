//! What an app keeps of extensions while it runs: the installed ones with their themes and file icons, what the page
//! shows, and the installations under way, which go on while the settings are closed.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use dispatch2::MainThreadBound;
use ide_core::Cancel;
use ide_core::lane::Lane;
use ide_core::main_thread::main_soon;
use ide_core::small_file::{self, Links};
use ide_extensions::{Error, ExtensionId, IconTheme, Key, Listing, Origin, Source, Update, Use};
use ide_net::install::Progress;
use ide_theme::Theme;
use ide_ui_common::appearance::{self, Wish};
use ide_ui_common::util::{Observation, observe};
use ide_ui_icons::Pack;
use objc2::MainThreadMarker;
use objc2_foundation::NSString;
use splat_i18n::tf;

use crate::host::{Known, host};
use crate::listing::{Query, Tab, Working};
use crate::shop::{Shop, Stock};
use crate::words;

/// The notification that something of the [`State`] changed.
const CHANGED: &str = "IDEExtensionsChanged";

/// Reads the store and changes it, one after another as the store itself would make them wait.
static STORE: Lane = Lane::new("extensions-store", 1, 64);
/// Asks the gallery; apart from the store, so that a slow network does not hold up what is installed.
static GALLERY: Lane = Lane::new("extensions-gallery", 1, 64);

/// The file in the cache folder that says where the chosen themes are.
const CHOSEN: &str = "chosen-themes.json";
/// The largest theme file that is read at launch; a package's are held to less than that when it is installed.
const LARGEST_THEME: u64 = 4 * 1024 * 1024;

struct Job {
    cancel: Cancel,
    percent: Option<u8>,
}

/// What the page shows of the gallery.
#[derive(Default)]
pub(crate) struct Offer {
    /// What the list below answers.
    pub(crate) query: Query,
    pub(crate) listing: Option<Listing>,
    /// Why there is no list.
    pub(crate) failure: Option<String>,
    /// Whether an answer is still to come.
    pub(crate) waiting: bool,
}

/// The app keeps it in its context.
#[derive(Default)]
pub struct State {
    /// What worker threads use, and this state, for their answers.
    shop: OnceCell<(Arc<Shop>, Me)>,
    stock: RefCell<Rc<Stock>>,
    /// Whether the stock was read since the launch.
    is_read: Cell<bool>,
    /// The themes to choose from; before the stock is read, those chosen last.
    themes: RefCell<Vec<Theme>>,
    jobs: RefCell<HashMap<ExtensionId, Job>>,
    /// The installation from a folder or address, whose extension is not known before it ends.
    own_source: RefCell<Option<Job>>,
    updates: RefCell<Vec<Update>>,
    /// The file icons in use.
    icons: RefCell<Option<IconTheme>>,
    offer: RefCell<Offer>,
    tab: Cell<Tab>,
    query: RefCell<Query>,
    /// What went wrong last, until the next step of the user.
    trouble: RefCell<Option<String>>,
    watches: RefCell<Vec<Observation>>,
}

/// Calls `then` after every change of the state for as long as the observation lives.
pub fn on_change(mtm: MainThreadMarker, then: impl Fn() + 'static) -> Observation {
    observe(mtm, &NSString::from_str(CHANGED), None, move |_| then())
}

/// Has everything that shows extensions show them again.
pub fn changed() {
    ide_ui_common::util::post(CHANGED);
}

/// The state as worker threads hold it, who reach it on the main thread only.
#[derive(Clone)]
struct Me(Arc<MainThreadBound<Weak<State>>>);

impl Me {
    /// Runs `answer` on the main thread with the state, if the app still has it.
    fn back(&self, answer: impl FnOnce(&State) + Send + 'static) {
        let me = self.clone();
        main_soon(move || {
            let state = MainThreadMarker::new().and_then(|mtm| me.0.get(mtm).upgrade());
            if let Some(state) = state {
                answer(&state);
            }
        });
    }
}

impl State {
    /// Takes the themes chosen last from the disk, so that the first window opens in them, and starts reading what is
    /// installed through `shop`.
    pub fn open(self: &Rc<State>, shop: Shop, mtm: MainThreadMarker) {
        let me = Me(Arc::new(MainThreadBound::new(Rc::downgrade(self), mtm)));
        if self.shop.set((Arc::new(shop), me)).is_ok() {
            *self.themes.borrow_mut() = remembered();
            self.refresh();
        }
    }

    pub fn theme(&self, name: &str) -> Option<Theme> {
        self.themes.borrow().iter().find(|theme| theme.name == name).cloned()
    }

    /// The themes by name, whatever case it is written in.
    pub fn known(&self) -> Vec<Known> {
        let mut known: Vec<Known> = self
            .themes
            .borrow()
            .iter()
            .map(|theme| Known {
                name: theme.name.clone(),
                dark: theme.dark,
            })
            .collect();
        known.sort_by_key(|theme| theme.name.to_lowercase());
        known
    }

    /// The names of the sets of file icons, each once.
    pub fn icon_sets(&self) -> Vec<String> {
        let mut names: Vec<String> = self.stock().icon_sets().map(|set| set.name.clone()).collect();
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup();
        names
    }

    /// The set of file icons `name`, in the form for dark or light windows.
    pub fn icon_set(&self, name: &str, dark: bool) -> Option<IconTheme> {
        let stock = self.stock();
        let named: Vec<IconTheme> = stock.icon_sets().filter(|set| set.name == name).cloned().collect();
        ide_extensions::matching(&named, dark).cloned()
    }

    /// Dresses every window as `wish` says, in the installed theme and file icons it names; what is not installed leaves
    /// the system's colours and the app's own icons.
    pub fn dress(&self, mtm: MainThreadMarker, wish: &Wish) {
        appearance::apply(mtm, wish, |name| self.theme(name));
        let wanted = self.icon_set(&wish.choice.icons, appearance::is_dark(mtm));
        if *self.icons.borrow() != wanted {
            self.icons.borrow_mut().clone_from(&wanted);
            ide_ui_icons::set_pack(wanted.map(|icons| Rc::new(Set(icons)) as Rc<dyn Pack>));
        }
    }

    /// Takes in what is installed now; whether that differs from before.
    pub fn set_themes(&self, themes: Vec<Theme>) -> bool {
        let before = self.themes.replace(themes);
        *self.themes.borrow() != before
    }

    /// Keeps `watches` for as long as the app runs.
    pub fn keep(&self, watches: impl IntoIterator<Item = Observation>) {
        self.watches.borrow_mut().extend(watches);
    }

    pub fn stock(&self) -> Rc<Stock> {
        Rc::clone(&self.stock.borrow())
    }

    pub(crate) fn tab(&self) -> Tab {
        self.tab.get()
    }

    pub(crate) fn query(&self) -> Query {
        self.query.borrow().clone()
    }

    pub(crate) fn with_offer<R>(&self, read: impl FnOnce(&Offer) -> R) -> R {
        read(&self.offer.borrow())
    }

    pub(crate) fn updates(&self) -> Vec<Update> {
        self.updates.borrow().clone()
    }

    pub(crate) fn trouble(&self) -> Option<String> {
        self.trouble.borrow().clone()
    }

    pub(crate) fn working(&self) -> Working {
        let jobs = self.jobs.borrow();
        jobs.iter().map(|(id, job)| (id.clone(), job.percent)).collect()
    }

    /// Whether something is being installed from a folder or address.
    pub(crate) fn takes_own_source(&self) -> bool {
        self.own_source.borrow().is_some()
    }

    fn shop(&self) -> Option<(Arc<Shop>, Me)> {
        self.shop.get().cloned()
    }

    fn say(&self, trouble: Option<String>) {
        *self.trouble.borrow_mut() = trouble;
        changed();
    }

    /// Runs `work` on `lane` and `answer` with its result on the main thread.
    fn on<T: Send + 'static>(
        &self,
        lane: &'static Lane,
        work: impl FnOnce(&Shop) -> T + Send + 'static,
        answer: impl FnOnce(&State, T) + Send + 'static,
    ) {
        let Some((shop, me)) = self.shop() else { return };
        let queued = lane.try_run(move || {
            let result = work(&shop);
            me.back(move |state| answer(state, result));
        });
        if let Err(refused) = queued {
            ide_core::diag::report("extensions", format!("{refused:?}"));
        }
    }

    /// Reads what is installed anew.
    pub fn refresh(&self) {
        self.on(&STORE, Shop::stock, State::take_stock);
    }

    fn take_stock(&self, stock: Result<Stock, Error>) {
        match stock {
            Ok(stock) => {
                let themes = stock.themes.iter().map(|(_, theme)| theme.clone()).collect();
                let icons_before = self.icon_sets();
                *self.stock.borrow_mut() = Rc::new(stock);
                self.is_read.set(true);
                let wish = host().wish();
                self.remember(&wish.choice);
                if self.set_themes(themes) || self.icon_sets() != icons_before {
                    host().show(&wish);
                }
                changed();
            }
            Err(error) => self.say(Some(words::failure(&error))),
        }
    }

    /// Writes down the files of the themes `choice` names for the next launch, once they are known.
    pub fn remember(&self, choice: &ide_theme::Choice) {
        if !self.is_read.get() {
            return;
        }
        let stock = self.stock();
        let files: Vec<PathBuf> = stock
            .themes
            .iter()
            .filter(|(_, theme)| choice.themed && [&choice.theme, &choice.light, &choice.dark].contains(&&theme.name))
            .map(|(file, _)| file.clone())
            .collect();
        let queued = STORE.try_run(move || {
            if let Err(error) = ide_core::atomic_write::write_json(&chosen_file(), &files) {
                ide_core::diag::report("the chosen themes", error);
            }
        });
        if let Err(refused) = queued {
            ide_core::diag::report("the chosen themes", format!("{refused:?}"));
        }
    }

    /// Shows the page's list `tab`, looking for updates when it is what is installed.
    pub(crate) fn turn_to(&self, tab: Tab) {
        self.tab.set(tab);
        self.trouble.borrow_mut().take();
        match tab {
            Tab::Discover => self.look_up(self.query()),
            Tab::Installed => {
                self.refresh();
                self.look_for_updates();
            }
        }
        changed();
    }

    /// Shows what fits `query`, first as the last answer had it, then as the gallery has it now.
    pub(crate) fn look_up(&self, query: Query) {
        *self.query.borrow_mut() = query.clone();
        if self.tab.get() == Tab::Installed {
            return changed();
        }
        {
            let mut offer = self.offer.borrow_mut();
            offer.waiting = true;
            offer.failure = None;
        }
        changed();
        let asked = query.clone();
        self.on(
            &GALLERY,
            move |shop| shop.kept(&query.words, query.kind),
            move |state, kept| {
                if state.query() != asked {
                    return;
                }
                if let Some(kept) = kept {
                    let mut offer = state.offer.borrow_mut();
                    offer.query = asked.clone();
                    offer.listing = Some(kept);
                    drop(offer);
                    changed();
                }
                state.ask_gallery(asked);
            },
        );
    }

    fn ask_gallery(&self, query: Query) {
        let asked = query.clone();
        self.on(
            &GALLERY,
            move |shop| shop.search(&query.words, query.kind),
            move |state, answer| {
                if state.query() != asked {
                    return;
                }
                let mut offer = state.offer.borrow_mut();
                offer.waiting = false;
                offer.query = asked;
                match answer {
                    Ok(listing) => offer.listing = Some(listing),
                    Err(error) => {
                        offer.listing = None;
                        offer.failure = Some(words::failure(&error));
                    }
                }
                drop(offer);
                changed();
            },
        );
    }

    fn look_for_updates(&self) {
        self.on(
            &GALLERY,
            |shop| {
                let installed: Vec<_> = shop
                    .store()?
                    .installed()?
                    .into_iter()
                    .filter(|installed| installed.used != Use::No && installed.origin == Origin::Gallery)
                    .map(|installed| (installed.key.id, installed.key.version))
                    .collect();
                shop.updates(&installed)
            },
            |state, updates: Result<Vec<Update>, Error>| match updates {
                Ok(updates) => {
                    *state.updates.borrow_mut() = updates;
                    changed();
                }
                Err(error) => state.say(Some(words::failure(&error))),
            },
        );
    }

    /// Installs from `source`, the gallery's extension `id` or, without one, the user's own source.
    pub(crate) fn install(&self, id: Option<ExtensionId>, source: Source) {
        let Some((shop, me)) = self.shop() else { return };
        let cancel = Cancel::new();
        let job = Job {
            cancel: cancel.clone(),
            percent: None,
        };
        match &id {
            Some(id) if self.jobs.borrow().contains_key(id) => return,
            None if self.takes_own_source() => return,
            Some(id) => drop(self.jobs.borrow_mut().insert(id.clone(), job)),
            None => *self.own_source.borrow_mut() = Some(job),
        }
        self.say(None);
        let theirs = id.clone();
        let started = ide_ui_common::util::spawn("extension-install", move || {
            let mut last = None;
            let result = shop.install(&source, &cancel, &mut |progress| {
                let percent = percent_of(&progress);
                if percent.is_some() && percent != last {
                    last = percent;
                    let id = theirs.clone();
                    me.back(move |state| state.advanced(id.as_ref(), percent));
                }
            });
            me.back(move |state| state.installed(theirs.as_ref(), result));
        });
        if let Err(why) = started {
            self.forget_job(id.as_ref());
            self.say(Some(why.0));
        }
    }

    fn advanced(&self, id: Option<&ExtensionId>, percent: Option<u8>) {
        let mut jobs = self.jobs.borrow_mut();
        let mut own = self.own_source.borrow_mut();
        let job = match id {
            Some(id) => jobs.get_mut(id),
            None => own.as_mut(),
        };
        if let Some(job) = job {
            job.percent = percent;
        }
        drop((jobs, own));
        changed();
    }

    fn forget_job(&self, id: Option<&ExtensionId>) {
        match id {
            Some(id) => drop(self.jobs.borrow_mut().remove(id)),
            None => drop(self.own_source.borrow_mut().take()),
        }
    }

    fn installed(&self, id: Option<&ExtensionId>, result: Result<Key, Error>) {
        self.forget_job(id);
        match result {
            Ok(key) => {
                self.updates.borrow_mut().retain(|update| update.id != key.id);
                if id.is_none() {
                    self.tab.set(Tab::Installed);
                }
                self.refresh();
            }
            Err(Error::Cancelled) => changed(),
            Err(error) => {
                let why = words::failure(&error);
                self.say(Some(match id {
                    Some(id) => tf("„{}“ wurde nicht installiert. {}", &[id.as_str(), &why]),
                    None => why,
                }));
            }
        }
    }

    pub(crate) fn cancel(&self, id: Option<&ExtensionId>) {
        let jobs = self.jobs.borrow();
        let own = self.own_source.borrow();
        let job = match id {
            Some(id) => jobs.get(id),
            None => own.as_ref(),
        };
        if let Some(job) = job {
            job.cancel.cancel();
        }
    }

    /// Changes the store by `change`, then shows what it holds.
    fn change(&self, change: impl FnOnce(&Shop) -> Result<(), Error> + Send + 'static) {
        self.say(None);
        self.on(&STORE, change, |state, done| match done {
            Ok(()) => state.refresh(),
            Err(error) => state.say(Some(words::failure(&error))),
        });
    }

    pub(crate) fn adopt(&self, key: Key) {
        self.change(move |shop| shop.store()?.activate(&key));
    }

    pub(crate) fn set_enabled(&self, id: ExtensionId, enabled: bool) {
        if !enabled {
            host().ending(&id, false);
        }
        self.change(move |shop| shop.store()?.set_enabled(&id, enabled));
    }

    pub(crate) fn remove(&self, id: ExtensionId) {
        host().ending(&id, true);
        self.change(move |shop| shop.store()?.remove(&id).map(|_| ()));
    }
}

/// A package's file icons as the lists ask for them.
struct Set(IconTheme);

impl Pack for Set {
    fn file(&self, name: &str) -> Option<PathBuf> {
        self.0.file(name).or_else(|| self.0.any_file()).map(Path::to_path_buf)
    }

    fn folder(&self, name: &str, open: bool) -> Option<PathBuf> {
        self.0.folder(name, open).map(Path::to_path_buf)
    }
}

fn percent_of(progress: &Progress) -> Option<u8> {
    match progress {
        Progress::Bytes {
            done,
            total: Some(total),
        } if *total > 0 => u8::try_from(done.saturating_mul(100) / total)
            .ok()
            .map(|percent| percent.min(100)),
        Progress::Bytes { .. } | Progress::Step(_) | Progress::Output(_) => None,
    }
}

fn chosen_file() -> PathBuf {
    ide_core::paths::cache_dir().join("extensions").join(CHOSEN)
}

/// The themes in the files written down by the last run; what is gone or broken since then is left out until the stock
/// is read.
fn remembered() -> Vec<Theme> {
    let files: Vec<PathBuf> = match ide_core::atomic_write::read_json(&chosen_file()) {
        Ok(files) => files.unwrap_or_default(),
        Err(error) => {
            ide_core::diag::report("the chosen themes", error);
            return Vec::new();
        }
    };
    files.iter().flat_map(|file| themes_in(file)).collect()
}

fn themes_in(file: &Path) -> Vec<Theme> {
    let text = match small_file::read_to_string(file, LARGEST_THEME, Links::Refuse) {
        Ok(text) => text,
        Err(error) => {
            ide_core::diag::report("a chosen theme", format!("{}: {error}", file.display()));
            return Vec::new();
        }
    };
    ide_theme::themes(&text).unwrap_or_else(|error| {
        ide_core::diag::report("a chosen theme", format!("{}: {error}", file.display()));
        Vec::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_are_found_by_name_and_listed_in_order() {
        let state = State::default();
        assert!(state.set_themes(vec![Theme::new("night", true), Theme::new("Day", false)]));
        assert!(!state.set_themes(vec![Theme::new("night", true), Theme::new("Day", false)]));
        assert!(state.theme("Day").is_some_and(|theme| !theme.dark));
        assert_eq!(state.theme("Dusk"), None);
        let names: Vec<String> = state.known().into_iter().map(|theme| theme.name).collect();
        assert_eq!(names, ["Day", "night"]);
    }

    #[test]
    fn a_download_counts_in_whole_percent_where_its_size_is_known() {
        let of = |done, total| percent_of(&Progress::Bytes { done, total });
        assert_eq!(of(50, Some(200)), Some(25));
        assert_eq!(of(300, Some(200)), Some(100));
        assert_eq!(of(50, None), None);
        assert_eq!(of(50, Some(0)), None);
    }
}
