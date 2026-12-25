//! The page of extensions in the settings of both apps: what the gallery offers and what is installed, with a button
//! per line and, below the list, what is known of the chosen one.

mod build;
mod cells;
mod sources;

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use ide_extensions::{Entry, ExtensionId, Key, Kind, Source, Version};
use ide_ui_common::alert::{self, Alert, Role};
use ide_ui_common::panel::PanelRow;
use ide_ui_common::source::TableRows;
use ide_ui_common::util::{Observation, guarded, ns};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSButton, NSSwitch, NSView, NSWindow, NSWorkspace};
use objc2_foundation::{NSIndexSet, NSObjectProtocol, NSURL};
use splat_i18n::{t, tf};

use crate::host::host;
use crate::listing::{self, Action, Line, Query, Tab};
use crate::state::{self, State};
use build::Parts;

/// The kinds the page can be narrowed to, those the app uses; the first choice is all of them.
fn kinds() -> Vec<Kind> {
    let kinds = [Kind::Themes, Kind::IconThemes, Kind::Snippets, Kind::Languages];
    kinds.into_iter().filter(|kind| kind.is_used()).collect()
}

/// Opens the page where it offers more with `kind`.
pub fn offer(state: &State, kind: Kind) {
    state.turn_to(Tab::Discover);
    state.look_up(Query {
        words: String::new(),
        kind: Some(kind),
    });
    host().open_extensions();
}

pub struct Ivars {
    state: Rc<State>,
    parts: OnceCell<Parts>,
    lines: RefCell<Vec<Line>>,
    /// The extension whose detail shows.
    chosen: RefCell<Option<ExtensionId>>,
    watch: RefCell<Option<Observation>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ExtensionsPage` does not implement Drop.
    /// The page's controls, which answer their own actions; the settings window keeps it while it is open.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEExtensionsPage"]
    #[ivars = Ivars]
    pub struct ExtensionsPage;

    unsafe impl NSObjectProtocol for ExtensionsPage {}

    impl ExtensionsPage {
        #[unsafe(method(ideExtensionsTab:))]
        fn tab_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.turn());
        }

        #[unsafe(method(ideExtensionsQuery:))]
        fn query_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask());
        }

        #[unsafe(method(ideExtensionsAct:))]
        fn line_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let row = sender.and_then(|sender| sender.downcast_ref::<NSButton>()).map(|button| button.tag());
                if let Some(line) = row.and_then(|row| self.line(row)) {
                    self.act(&line);
                }
            });
        }

        #[unsafe(method(ideExtensionsAdd:))]
        fn add_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(button) = sender.and_then(|sender| sender.downcast_ref::<NSButton>()) {
                    build::offer_sources(self, button);
                }
            });
        }

        #[unsafe(method(ideExtensionsProject:))]
        fn project_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_project());
        }

        #[unsafe(method(ideExtensionsEnable:))]
        fn enable_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(switch) = sender.and_then(|sender| sender.downcast_ref::<NSSwitch>()) else { return };
                if let Some(line) = self.line(switch.tag()) {
                    let on = switch.state() != 0;
                    self.state().set_enabled(line.id.clone(), on);
                    self.switched(&line.id, on);
                }
            });
        }

        #[unsafe(method(ideExtensionsRemove:))]
        fn remove_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(id) = self.chosen() {
                    self.ask_to_remove(&id);
                }
            });
        }

        #[unsafe(method(ideExtensionsRevoke:))]
        fn revoke_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let at = sender
                    .and_then(|sender| sender.downcast_ref::<NSButton>())
                    .and_then(|button| usize::try_from(button.tag()).ok());
                let right = at.and_then(|at| self.ivars().parts.get()?.right(at));
                if let (Some(id), Some(right)) = (self.chosen(), right) {
                    host().revoke(&id, &right.text);
                }
            });
        }

        #[unsafe(method(ideExtensionsFolder:))]
        fn folder_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || sources::ask_for_folder(self.state(), self.mtm()));
        }

        #[unsafe(method(ideExtensionsAddress:))]
        fn address_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || sources::ask_for_address(self.state(), self.mtm()));
        }

        #[unsafe(method(ideExtensionsCancelOwn:))]
        fn cancel_own_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.state().cancel(None));
        }
    }
);

impl ExtensionsPage {
    fn state(&self) -> &Rc<State> {
        &self.ivars().state
    }

    pub fn new(state: &Rc<State>, mtm: MainThreadMarker) -> Retained<ExtensionsPage> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            state: Rc::clone(state),
            parts: OnceCell::new(),
            lines: RefCell::default(),
            chosen: RefCell::default(),
            watch: RefCell::default(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The page's content, `width` wide, for the app to put on a page of its settings.
    pub fn view(&self, width: f64) -> Retained<NSView> {
        let (parts, view) = build::build(self, width);
        let _ = self.ivars().parts.set(parts);
        let page = Weak::from(self);
        let watch = state::on_change(self.mtm(), move || {
            if let Some(page) = page.load() {
                page.show();
            }
        });
        *self.ivars().watch.borrow_mut() = Some(watch);
        self.show();
        view
    }

    /// Asks the gallery when the page comes into view and has no list yet; not before, since that reaches a server.
    fn opened(&self) {
        let state = self.state();
        if state.with_offer(|offer| offer.listing.is_none() && !offer.waiting) || state.tab() == Tab::Installed {
            state.turn_to(state.tab());
        }
    }

    fn rows() -> TableRows<ExtensionsPage> {
        TableRows::new(
            |page: &ExtensionsPage, _| page.ivars().lines.borrow().len(),
            |page, _, _, row| {
                let (line, is_last) = {
                    let lines = page.ivars().lines.borrow();
                    (lines.get(row)?.clone(), row + 1 == lines.len())
                };
                Some(cells::cell(page, &line, row, is_last))
            },
        )
        // A grey selection keeps the second line readable, whose colour AppKit does not turn white.
        .row_views(|_, table, _| Some(PanelRow::make_quiet(table.mtm())))
        .on_selection(ExtensionsPage::choose)
    }

    fn line(&self, row: isize) -> Option<Line> {
        self.ivars().lines.borrow().get(usize::try_from(row).ok()?).cloned()
    }

    /// Notes that the switch of `id` shows `on` before the store has it, so that a change that failed puts it back.
    fn switched(&self, id: &ExtensionId, on: bool) {
        let mut lines = self.ivars().lines.borrow_mut();
        if let Some(line) = lines.iter_mut().find(|line| line.id == *id) {
            line.enabled = Some(on);
        }
    }

    fn chosen(&self) -> Option<ExtensionId> {
        self.ivars().chosen.borrow().clone()
    }

    /// Shows the state as it is now; the list is only filled anew when it changed, so that it keeps its place.
    fn show(&self) {
        let Some(parts) = self.ivars().parts.get() else { return };
        let state = self.state();
        let (stock, working, query) = (state.stock(), state.working(), state.query());
        let lines = match state.tab() {
            Tab::Installed => listing::installed(&stock, &state.updates(), &working, &query),
            Tab::Discover => state.with_offer(|offer| {
                let entries = offer
                    .listing
                    .as_ref()
                    .map_or(&[][..], |listing| listing.entries.as_slice());
                let mut lines = listing::shared(entries, &stock, &working, &query);
                lines.extend(listing::offered(entries, &stock, &working, &cells::number));
                lines
            }),
        };
        let lines: Vec<Line> = lines
            .into_iter()
            .map(|line| {
                let trouble = listing::stocked(&stock, &line.id).and_then(|_| host().trouble(&line.id));
                line.troubled(trouble)
            })
            .collect();
        parts.show_query(state.tab(), &query);
        parts.show_note(state, lines.is_empty());
        self.fill(parts, lines);
        self.show_detail(parts);
    }

    fn fill(&self, parts: &Parts, lines: Vec<Line>) {
        let before = self.ivars().lines.replace(lines);
        let lines = self.ivars().lines.borrow().clone();
        let same_rows = before.len() == lines.len() && before.iter().zip(&lines).all(|(old, new)| old.id == new.id);
        if same_rows {
            for (row, _) in before
                .iter()
                .zip(&lines)
                .enumerate()
                .filter(|(_, (old, new))| old != new)
            {
                parts.table.reloadDataForRowIndexes_columnIndexes(
                    &NSIndexSet::indexSetWithIndex(row),
                    &NSIndexSet::indexSetWithIndex(0),
                );
            }
            return;
        }
        // Filling the table clears its selection, which must not count as the user's.
        let chosen = self.chosen();
        parts.table.reloadData();
        let row = chosen
            .as_ref()
            .and_then(|chosen| lines.iter().position(|line| line.id == *chosen));
        match row {
            Some(row) => parts
                .table
                .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false),
            None => drop(self.ivars().chosen.borrow_mut().take()),
        }
    }

    fn choose(&self) {
        let Some(parts) = self.ivars().parts.get() else { return };
        let line = self.line(parts.table.selectedRow());
        *self.ivars().chosen.borrow_mut() = line.map(|line| line.id);
        self.show_detail(parts);
    }

    fn show_detail(&self, parts: &Parts) {
        let state = self.state();
        let detail = self.chosen().and_then(|id| {
            let mut detail = listing::detail(&id, self.entry(&id).as_ref(), &state.stock())?;
            if detail.enabled.is_some() {
                detail.rights = host().rights(&id);
            }
            Some(detail)
        });
        let removable = detail.as_ref().is_some_and(|detail| detail.enabled.is_some())
            && self.chosen().is_some_and(|id| !state.working().contains_key(&id));
        parts.show_detail(self, detail.as_ref(), removable);
    }

    /// The gallery's entry for `id`, from its list or from the updates.
    fn entry(&self, id: &ExtensionId) -> Option<Entry> {
        let state = self.state();
        let listed = state.with_offer(|offer| {
            let entries = &offer.listing.as_ref()?.entries;
            entries.iter().find(|entry| entry.id == *id).cloned()
        });
        listed.or_else(|| {
            let updates = state.updates();
            updates.into_iter().find(|update| update.id == *id)?.entry
        })
    }

    fn turn(&self) {
        if let Some(parts) = self.ivars().parts.get() {
            self.state().turn_to(parts.tab());
        }
    }

    fn ask(&self) {
        if let Some(parts) = self.ivars().parts.get() {
            let state = self.state();
            let query = parts.query();
            if query != state.query() {
                state.look_up(query);
            }
        }
    }

    fn act(&self, line: &Line) {
        let state = self.state();
        match &line.action {
            Action::Install(version) | Action::Update(version) => install(state, &line.id, version),
            Action::Working(_) => state.cancel(Some(&line.id)),
            Action::Use(key) => use_look(state, self.mtm(), key),
            Action::Adopt(key) => state.adopt(key.clone()),
            Action::Off => state.set_enabled(line.id.clone(), true),
            Action::Ready | Action::TooNew | Action::TooOld | Action::Broken => {}
        }
    }

    fn open_project(&self) {
        let state = self.state();
        let project = self
            .chosen()
            .and_then(|id| listing::detail(&id, self.entry(&id).as_ref(), &state.stock()))
            .and_then(|detail| detail.project);
        if let Some(url) = project.and_then(|project| NSURL::URLWithString(&ns(&project))) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }

    fn ask_to_remove(&self, id: &ExtensionId) {
        let window = self.ivars().parts.get().and_then(|parts| parts.table.window());
        if let Some(window) = window {
            ask_to_remove(self.state(), id, &window);
        }
    }
}

/// Asks in a sheet on `window` whether to remove the installed extension `id`, and does it.
pub fn ask_to_remove(state: &Rc<State>, id: &ExtensionId, window: &NSWindow) {
    let stock = state.stock();
    let versions = stock.versions.iter().map(|version| &version.installed);
    let installed: Vec<_> = versions
        .chain(stock.broken.iter().map(|(installed, _)| installed))
        .filter(|installed| installed.key.id == *id)
        .collect();
    let name = installed.first().map_or(id.as_str(), |installed| &installed.name);
    let mut others: Vec<&str> = installed
        .iter()
        .flat_map(|installed| &installed.others)
        .map(|user| user.app.name.as_str())
        .collect();
    others.dedup();
    let effect = if others.is_empty() {
        t("Ihre Themes, Symbole und anderen Inhalte stehen danach nicht mehr zur Verfügung.").to_owned()
    } else {
        tf(
            "{} verwendet sie weiter, dort bleibt sie erhalten.",
            &[&others.join(", ")],
        )
    };
    let (state, id) = (Rc::clone(state), id.clone());
    Alert::new(window.mtm(), &tf("„{}“ entfernen?", &[name]))
        .informative(&effect)
        .button(t("Entfernen"), Role::Destructive)
        .button(t("Abbrechen"), Role::Plain)
        .sheet(window, move |answer| {
            if alert::first(answer) {
                state.remove(id);
            }
        });
}

fn install(state: &State, id: &ExtensionId, version: &Version) {
    let source = Source::Gallery {
        id: id.clone(),
        version: version.clone(),
    };
    state.install(Some(id.clone()), source);
}

/// Dresses the app in the package `key`: in the theme that fits the windows as they are, and in its icons; then shows
/// the page of the look, where its other themes can be chosen.
fn use_look(state: &State, mtm: MainThreadMarker, key: &Key) {
    let stock = state.stock();
    let Some(version) = stock.used().find(|version| version.installed.key == *key) else {
        return;
    };
    let mut wish = host().wish();
    let dark = ide_ui_common::appearance::is_dark(mtm);
    if let Some(theme) = listing::first_theme(version, dark) {
        wish.choice.themed = true;
        wish.choice.follow_system = false;
        theme.clone_into(&mut wish.choice.theme);
    }
    let fitting = version.icon_sets.iter().find(|set| set.dark == dark);
    if let Some(set) = fitting.or_else(|| version.icon_sets.first()) {
        wish.choice.icons.clone_from(&set.name);
    }
    host().store(&wish);
    host().open_look();
}
