//! The central workspace's tab and settings page as the app answers them (E99): what they show and ask, and how an
//! entry opens in its own project (docs/phase-43.md, E621, E622).

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use ide_central::model::draft::Editing;
use ide_central::model::talk::Conversation;
use ide_central::model::{Line, Page};
use ide_central::wire::{Call, EntryPlace, Task};
use ide_core::explain::Explained;
use ide_core::main_thread::main_after;
use ide_factory::OrderId;
use ide_mac_sources::settings::{Call as SourcesCall, MacSources};
use ide_ui_automation::KeptAutomation;
use ide_ui_central::{AutomationsView, Away, CentralPage, HubView, OverviewView, Then};
use ide_ui_common::workspace_host::WorkspaceId;
use ide_wire::capability::CENTRAL;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSView, NSWindow};
use splat_i18n::{t, tf};

use crate::app_host::AppHost;
use crate::window::beyond::{CentralHost, CentralList};
use crate::window::{AppContext, Panel, WindowController};

const LOOK: Duration = Duration::from_millis(250);
/// The looks for the tab of an entry in a project that just opened, whose tabs come from the server after the window.
const LOOKS_NEW: u32 = 40;
/// The looks in a project that was open, whose tab may only just have begun.
const LOOKS_OPEN: u32 = 4;

pub(super) struct Central;

impl CentralHost for Central {
    fn page(&self, controller: &WindowController) -> Retained<NSView> {
        Retained::into_super(HubView::new(controller.mtm(), controller.handle().id()))
    }

    fn overview(&self, controller: &WindowController) -> Retained<NSView> {
        Retained::into_super(OverviewView::new(controller.mtm(), controller.handle().id()))
    }

    fn stand_as(&self, overview: &NSView, other: &NSView) {
        if let (Some(overview), Some(other)) = (overview.downcast_ref::<OverviewView>(), other.downcast_ref()) {
            overview.stand_as(other);
        }
    }

    fn automations(&self, controller: &WindowController) -> Retained<NSView> {
        Retained::into_super(AutomationsView::new(controller.mtm(), controller.handle().id()))
    }

    fn write(&self, page: &NSView) {
        if let Some(hub) = page.downcast_ref::<HubView>() {
            hub.write();
        }
    }

    fn show_list(&self, controller: &WindowController, list: CentralList) {
        let workspace = controller.handle().id();
        match list {
            CentralList::Tasks => ide_ui_central::open_tasks(workspace),
            CentralList::Plans => ide_ui_central::open_plans(workspace, None),
        }
    }
}

impl ide_ui_central::Host for AppHost {
    fn page(&self) -> Page {
        self.context().central().page()
    }

    fn conversation(&self) -> Option<Rc<Conversation>> {
        crate::central::conversation(&self.context())
    }

    fn change(&self, change: Box<dyn FnOnce(&mut Conversation)>) {
        crate::central::change_talk(&self.context(), change);
    }

    fn away(&self) -> Option<Away> {
        crate::central::away(&self.context())
    }

    fn server_name(&self) -> Option<String> {
        crate::central::server_name(&self.context())
    }

    fn shows_conversation(&self, workspace: WorkspaceId) -> bool {
        self.window(workspace).is_some_and(|controller| {
            let front = controller.tabs().selected();
            front.is_some_and(|front| controller.workspace().holds_fixed(front))
        })
    }

    fn show_conversation(&self, workspace: WorkspaceId) {
        self.in_central(workspace, |central| {
            central.workspace().show_fixed();
        });
    }

    fn open(&self, workspace: WorkspaceId, line: &Line) {
        if let Some(card) = line.place.card {
            return self.in_central(workspace, move |central| reveal(central, card));
        }
        if let Some(draft) = line.place.draft.clone() {
            return self.in_central(workspace, move |central| {
                ide_ui_central::open_draft(central.handle().id(), &draft);
            });
        }
        if let Some(plan) = line.place.automation.clone().filter(|_| self.is_own(&line.place)) {
            return self.in_central(workspace, move |central| {
                ide_ui_central::open_plans(central.handle().id(), Some(&plan.automation));
            });
        }
        let sought = Sought {
            server: None,
            place: line.place.clone(),
            is_pipeline: line.is_pipeline(),
        };
        self.go_to(workspace, sought);
    }

    fn open_task(&self, workspace: WorkspaceId, task: &Task) {
        let place = EntryPlace {
            workspace: task.project.workspace.clone(),
            thread: Some(task.thread.clone()),
            tab: Some(task.tab.clone()),
            ..EntryPlace::default()
        };
        let sought = Sought {
            server: None,
            place,
            is_pipeline: false,
        };
        self.go_to(workspace, sought);
    }

    fn show_settings(&self) {
        if let Some(mtm) = MainThreadMarker::new() {
            ide_ui_settings::show_central(self.context().settings(), mtm);
        }
    }

    fn show_services(&self) {
        if let Some(mtm) = MainThreadMarker::new() {
            let cx = self.context();
            let server = crate::central::server(&cx).flatten();
            ide_ui_settings::show_connectors(cx.settings(), server.as_deref(), mtm);
        }
    }

    fn show_models(&self) {
        if let Some(mtm) = MainThreadMarker::new() {
            let cx = self.context();
            let server = crate::central::server(&cx).flatten();
            ide_ui_settings::show_models(cx.settings(), server.as_deref(), mtm);
        }
    }

    fn show_servers(&self) {
        if let Some(mtm) = MainThreadMarker::new() {
            ide_ui_settings::show_server(self.context().settings(), mtm);
        }
    }

    fn show_sources(&self) {
        if let Some(mtm) = MainThreadMarker::new() {
            ide_ui_settings::show_mac_sources(self.context().settings(), mtm);
        }
    }

    fn show_reply(&self, workspace: WorkspaceId, draft: String) {
        let back = self.context().back();
        let then = move |sources: Result<MacSources, Explained>| {
            let found = back.with(|cx| cx.windows().get(ide_ui_common::workbench::window_of(workspace).get()));
            let Some(controller) = found.flatten() else { return };
            let reply = match sources {
                Ok(sources) => sources.drafts.into_iter().find(|one| one.id == draft),
                Err(why) => return controller.show_notice(&why.0),
            };
            let window = controller.window().filter(|window| window.attachedSheet().is_none());
            match (reply, window) {
                (Some(reply), Some(window)) => ide_ui_mac_sources::show_draft(&window, reply),
                (None, _) => controller.show_notice(t("Dieser Entwurf ist nicht mehr da.")),
                (Some(_), None) => {}
            }
        };
        ide_ui_mac_sources::Host::ask(self, SourcesCall::MacSources {}, Box::new(then));
    }

    fn edits(&self, draft: &str) -> Option<Editing> {
        self.context().central().edits.borrow().get(draft).cloned()
    }

    fn keep_edits(&self, draft: &str, edits: Option<Editing>) {
        let cx = self.context();
        let mut kept = cx.central().edits.borrow_mut();
        match edits {
            Some(edits) => kept.insert(draft.to_owned(), edits),
            None => kept.remove(draft),
        };
    }

    fn is_sought(&self) -> bool {
        crate::central::is_sought(&self.context())
    }

    fn pick_folder(&self, window: &NSWindow, then: Box<dyn Fn(PathBuf)>) {
        let cx = self.context();
        if let Some(Some(server)) = crate::central::server(&cx) {
            crate::servers::pick_folder(&cx, window, &server, then);
        }
    }

    fn agent_name(&self, agent: &str) -> String {
        ide_session::agents::agent_name(agent)
    }

    fn refuses(&self) -> Option<String> {
        let cx = self.context();
        let server = crate::central::server(&cx)?;
        let client = match &server {
            Some(server) => cx.servers().client(server),
            None => cx.server().client(),
        };
        if self.away().is_some() || client.is_none_or(|client| client.can(CENTRAL)) {
            return None;
        }
        Some(crate::central::server_name(&cx).map_or_else(
            || t("Dieser Server ist zu alt für die Zentrale. Aktualisiere ihn.").to_owned(),
            |name| {
                tf(
                    "Die Zentrale arbeitet auf {}, aber dieser Server gibt sie der App nicht frei. Aktualisiere ihn und verbinde ihn neu.",
                    &[&name],
                )
            },
        ))
    }

    fn ask(&self, call: Call, then: Then) {
        crate::central::ask_content(&self.context(), &call, move |_, answer| {
            then(answer.map_err(|why| Explained(why.to_string())));
        });
    }
}

impl AppHost {
    /// Hands the central workspace to `then`, which comes to the front of the window of `workspace` where a project shows.
    fn in_central(&self, workspace: WorkspaceId, then: impl FnOnce(&WindowController) + Send + 'static) {
        let Some(controller) = self.window(workspace) else {
            return;
        };
        if controller.workspace().is_central() {
            return then(&controller);
        }
        if let Some(central) = crate::window::workspaces::come_to_central(&controller) {
            // The window lays the workspace out and hands the keyboard around as it comes to the front.
            central.later(then);
        }
    }

    /// Whether `place` names one of the central workspace's own automations.
    fn is_own(&self, place: &EntryPlace) -> bool {
        let cx = self.context();
        let overview = cx.central().overview.borrow();
        place.reminder || (overview.as_ref()).is_some_and(|overview| overview.central == place.workspace)
    }

    /// Opens the project of `sought` on the server that has the central workspace, or brings its window to the front, and
    /// shows there what it names.
    fn go_to(&self, workspace: WorkspaceId, mut sought: Sought) {
        let cx = self.context();
        sought.server = crate::central::server(&cx).flatten();
        let id = &sought.place.workspace;
        let entry = match &sought.server {
            Some(server) => cx.servers().entry(server, id),
            None => cx.server_workspaces().entry(id),
        };
        let from = self.window(workspace);
        let Some(entry) = entry else {
            if let Some(controller) = from {
                controller.show_notice(t("Dieses Projekt ist nicht mehr da."));
            }
            return;
        };
        let looks = match (sought.window(&cx), &sought.server) {
            (Some(open), _) => {
                open.bring_to_front();
                LOOKS_OPEN
            }
            (None, Some(server)) => {
                let Some(front) = from else { return };
                crate::servers::open_entry(&front, server, &entry);
                LOOKS_NEW
            }
            (None, None) => {
                crate::window::open_project_from(&cx, entry.folder, from);
                LOOKS_NEW
            }
        };
        seek(&cx, sought, looks);
    }
}

/// Shows the card `id` in the conversation of `controller`, a central workspace.
fn reveal(controller: &WindowController, id: u64) {
    if let Some(page) = controller.workspace().show_fixed()
        && let Some(hub) = page.downcast_ref::<HubView>()
    {
        hub.reveal(id);
    }
}

/// An entry whose project opens or is open.
struct Sought {
    /// The added server that has the project, none for this Mac's.
    server: Option<String>,
    place: EntryPlace,
    is_pipeline: bool,
}

impl Sought {
    fn window(&self, cx: &AppContext) -> Option<Retained<WindowController>> {
        let id = &self.place.workspace;
        if self.server.is_none() {
            let entry = cx.server_workspaces().entry(id)?;
            return crate::server_tabs::window_of(cx, &entry.folder);
        }
        let listed = Some((self.server.clone(), id.clone()));
        let is_it =
            |window: &WindowController| !window.is_closed() && crate::window::workspaces::listed_as(window) == listed;
        cx.windows().find(|window| is_it(window))
    }
}

/// Shows what `sought` names once its project's window has it, looking `left` times more; the user who goes elsewhere
/// meanwhile ends it.
fn seek(cx: &Rc<AppContext>, sought: Sought, left: u32) {
    let window = sought.window(cx);
    if let Some(window) = window.filter(|window| window.folder().project_root().is_some()) {
        if window.workspace().is_away() || shows_tab(&window, &sought.place) {
            return;
        }
        let has_tab = sought.place.tab.is_some() || sought.place.thread.is_some();
        if (left == 0 || !has_tab) && shows_rest(&window, &sought) {
            return;
        }
    }
    if left == 0 {
        return;
    }
    let back = cx.back();
    main_after(LOOK, move || {
        back.with(|cx| seek(cx, sought, left - 1));
    });
}

/// Brings the server's tab or the conversation that `place` names to the front; whether the window has it.
fn shows_tab(window: &WindowController, place: &EntryPlace) -> bool {
    if place
        .tab
        .as_deref()
        .is_some_and(|tab| crate::server_tabs::bring_forward(window, tab))
    {
        return true;
    }
    let Some(conversation) = place.thread.as_deref() else {
        return false;
    };
    let agents = ide_ui_agent::of_workspace(window.context().agent(), window).into_iter();
    let mut talking = agents.filter(|agent| agent.session_id().as_deref() == Some(conversation));
    let document = talking.next().and_then(|agent| agent.tab());
    if let Some(document) = document {
        window.tabs().select(document);
    }
    document.is_some()
}

/// Shows the order, the automation or the pipeline `sought` names; true also where the project is all there is to show.
fn shows_rest(window: &WindowController, sought: &Sought) -> bool {
    let cx = window.context();
    if let Some(order) = &sought.place.order {
        let order = OrderId(order.clone());
        return ide_ui_factory::open_order(window.handle(), cx.factory_ui(), &order);
    }
    if let Some(from) = &sought.place.automation {
        let kept = KeptAutomation {
            automation: from.automation.clone(),
        };
        return ide_ui_automation::reopen(cx.automation(), window.handle(), &kept);
    }
    if sought.is_pipeline {
        window.sidebar().reveal_panel(Panel::Ci);
    }
    true
}

struct SettingsPage(Retained<CentralPage>);

impl ide_ui_settings::OutsidePage for SettingsPage {
    fn view(&self) -> Retained<NSView> {
        self.0.view()
    }
}

impl ide_ui_settings::CentralHost for AppHost {
    fn central(&self, mtm: MainThreadMarker) -> Box<dyn ide_ui_settings::OutsidePage> {
        Box::new(SettingsPage(CentralPage::new(mtm)))
    }
}
