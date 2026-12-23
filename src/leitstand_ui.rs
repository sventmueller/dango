//! The Leitstand's views (`ide_ui_factory`) as the app reaches them: the panel of a window's folder, the items of the
//! File menu, the kinds the layout keeps, and the crate's `Host`, answered by the runtime in `crate::leitstand`.

use std::path::Path;

use ide_factory::OrderId;
use ide_factory::workflow::UserDefaults;
use ide_ui_agent::plan::{Spec, SpecAnswer};
use ide_ui_agent::{ComposeField, ComposerOwner, ComposerSetup};
use ide_ui_common::workbench::window_of;
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_factory::model::settings::ProjectFile;
use ide_ui_factory::{Backend, FactoryHost, Then, template_file, workflow_file};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

use crate::leitstand::Back;
use crate::window::WindowController;

/// Puts the Leitstand panel of the window's folder in place.
pub(crate) fn attach(controller: &WindowController) {
    ide_ui_factory::attach(controller.handle(), controller.context().factory_ui());
}

/// The window's folder closes: its Leitstand panel goes.
pub(crate) fn window_closed(controller: &WindowController) {
    ide_ui_factory::window_closed(controller.handle(), controller.context().factory_ui());
}

/// "Neuer Auftrag …" and the submenu "Auftrag" of the File menu.
pub(crate) fn file_items(
    mtm: MainThreadMarker,
    key: &dyn Fn(&str) -> String,
    state: &std::rc::Rc<ide_ui_factory::State>,
) -> Vec<Retained<NSMenuItem>> {
    ide_ui_factory::file_items(mtm, key, state)
}

/// Opens the Leitstand tab that came back with the layout (E64).
pub(crate) fn reopen_leitstand(controller: &WindowController) -> bool {
    ide_ui_factory::show_leitstand(controller.handle(), controller.context().factory_ui())
}

/// Opens the tab of the order `order` that came back with the layout (E64); its order may be gone by now, and the
/// tab then says so.
pub(crate) fn reopen_order(controller: &WindowController, order: &str) -> bool {
    ide_ui_factory::open_order(
        controller.handle(),
        controller.context().factory_ui(),
        &OrderId(order.to_string()),
    )
}

/// Opens the tab of the draft `draft` that came back with the layout (E64, E219); a draft started or discarded
/// meanwhile opens nothing.
pub(crate) fn reopen_draft(controller: &WindowController, draft: &str) -> bool {
    ide_ui_factory::open_draft(controller.handle(), controller.context().factory_ui(), draft)
}

/// The Leitstand's views as the runtime answers them; it holds the way back to the app context the runtime binds,
/// so the views look nothing up (E143).
pub(crate) struct Orders(Back);

impl Orders {
    /// Installs the views' host once the runtime is bound to the app context.
    pub(crate) fn install(back: Back) {
        ide_ui_factory::install(Box::leak(Box::new(Orders(back))));
    }
}

/// The user's defaults for orders, kept in the settings (E183).
pub(crate) fn defaults() -> UserDefaults {
    ide_core::settings::Settings::load_user().get(&crate::leitstand::DEFAULTS)
}

/// Keeps `defaults` as the user's; the runtime hears of the written setting and reads every folder's rules again.
pub(crate) fn set_defaults(defaults: &UserDefaults) {
    ide_ui_common::unsaved::kept(
        "saving the defaults of orders",
        ide_core::settings::Settings::load_user().set(&crate::leitstand::DEFAULTS, defaults),
    );
}

impl ide_ui_factory::FactoryHost for Orders {
    fn factory(&self, root: &Path) -> Box<dyn Backend> {
        self.0
            .with(|cx| crate::leitstand::factory(cx, root))
            .unwrap_or_else(|| Box::new(ide_factory_client::Local::new(self.0.clone().into(), root)))
    }
}

impl ide_ui_factory::OpenHost for Orders {
    fn open_diff(&self, window: WorkspaceId, root: &Path, order: &OrderId) -> bool {
        // An order's worktree on a remote workspace's machine lies outside its copy, so no Git panel here shows it.
        if crate::leitstand::remote::is_remote(root) {
            return false;
        }
        let back = self.0.clone();
        let reveal = move |tree: Option<std::path::PathBuf>| {
            let Some(tree) = tree else { return };
            back.with(|cx| {
                if let Some(controller) = cx.windows().get(window_of(window).get()) {
                    controller
                        .sidebar()
                        .activate_panel(ide_ui_common::workbench::Panel::Git);
                    ide_ui_git::reveal_tree(cx.git(), &*controller, &tree);
                }
            });
        };
        self.factory(root).worktree(order, Box::new(reveal));
        true
    }

    fn open_merge_request(&self, window: WorkspaceId, root: &Path, branch: &str) {
        let open = move |cx: &std::rc::Rc<crate::context::AppContext>, client: &ide_ci::Client, branch: &str| {
            if let Some(controller) = cx.windows().get(window_of(window).get()) {
                crate::ci_panel::open_url(Some(&*controller), &client.new_change_page(branch));
            }
        };
        let found = self.0.with(|cx| {
            let controller = cx.windows().get(window_of(window).get())?;
            let client = crate::ci_panel::client_of(&controller)?;
            open(cx, &client, branch);
            Some(())
        });
        if found.flatten().is_some() || !crate::trust::is_trusted_from(&self.0, root) {
            return;
        }
        let (root, branch, back) = (root.to_path_buf(), branch.to_string(), self.0.clone());
        crate::ci_panel::on_lane(
            move || crate::ci_panel::client(&root),
            move |client| {
                if let Some(Ok(client)) = client {
                    back.with(|cx| open(cx, &client, &branch));
                }
            },
        );
    }

    fn open_change(&self, window: WorkspaceId, url: &str) {
        self.0.with(|cx| {
            if let Some(controller) = cx.windows().get(window_of(window).get()) {
                crate::ci_panel::open_url(Some(&*controller), url);
            }
        });
    }

    fn open_session(&self, window: WorkspaceId, root: &Path, order: &OrderId) {
        // A session on a path the AI tab does not follow yet, or none that runs: the worktree is what there is.
        let orders = Orders(self.0.clone());
        let (diff_root, diff_order) = (root.to_path_buf(), order.clone());
        let missed = move || {
            let _ = orders.open_diff(window, &diff_root, &diff_order);
        };
        let opening = self
            .0
            .with(|cx| crate::leitstand::open_tab(cx, window_of(window), root, order, missed));
        if opening.is_none() {
            ide_core::diag::report("factory", "the app context is gone before an order's tab opened");
        }
    }

    fn open_terminal(&self, window: WorkspaceId, cwd: &Path) {
        self.0.with(|cx| {
            let Some(controller) = cx.windows().get(window_of(window).get()) else {
                return;
            };
            match crate::window::remote_of(&controller) {
                // The worktree lies on the machine there, outside the copy, so its shell starts there by that path.
                Some(remote) if !cwd.starts_with(&remote.base) => crate::terminal::open_there(&controller, cwd),
                _ => crate::terminal::open_tab(&controller, Some(cwd)),
            }
        });
    }

    fn notify(&self, _root: &Path, _notification: ide_ui_factory::Notification) {
        // The runtime posts each notification from the factory's own effect; the views' would arrive twice.
    }
}

impl ide_ui_factory::ViewsHost for Orders {
    fn excerpt(
        &self,
        window: WorkspaceId,
        (root, worktree): (&Path, &Path),
        file: &Path,
        lines: std::ops::Range<usize>,
        saved: Box<dyn Fn()>,
    ) -> Option<(Retained<objc2_app_kit::NSView>, f64)> {
        // An order's worktree on a remote workspace's machine has no document on this Mac to edit.
        if crate::leitstand::remote::is_remote(root) {
            return None;
        }
        let (view, height) = crate::host::excerpt(window, &worktree.join(file), lines)?;
        crate::editor::on_excerpt_saved(&view, saved);
        Some((view, height))
    }

    fn excerpt_closing(&self, view: &objc2_app_kit::NSView, then: Box<dyn FnOnce(bool)>) {
        crate::editor::excerpt_closing(view, then);
    }

    fn excerpt_closed(&self, view: &objc2_app_kit::NSView) {
        crate::editor::excerpt_closed(view);
    }

    fn spec_view(
        &self,
        _window: WorkspaceId,
        root: &Path,
        order: &OrderId,
        then: std::rc::Rc<dyn Fn(ide_ui_factory::SpecAction)>,
    ) -> Option<Retained<objc2_app_kit::NSView>> {
        // The factory's text is the file's: the specification's file is written from it after the step's log.
        let markdown = self.factory(root).spec(order)?;
        let answer = std::rc::Rc::new(move |answer: SpecAnswer| {
            then(match answer {
                SpecAnswer::Approve => ide_ui_factory::SpecAction::Approve,
                SpecAnswer::Comment(text) => ide_ui_factory::SpecAction::Comment(text),
                SpecAnswer::Discard => ide_ui_factory::SpecAction::Discard,
            });
        });
        let mtm = ide_core::main_thread::marker()?;
        Some(ide_ui_agent::plan::spec_view(mtm, Spec { markdown, answer }))
    }

    fn description_field(
        &self,
        mtm: MainThreadMarker,
        window: WorkspaceId,
        cwd: &Path,
        placeholder: &str,
        owner: std::rc::Weak<dyn ide_ui_factory::FieldOwner>,
    ) -> std::rc::Rc<dyn ide_ui_factory::DescriptionField> {
        let adapter = std::rc::Rc::new(FieldAdapter(owner));
        let weak: std::rc::Weak<dyn ComposerOwner> =
            std::rc::Rc::downgrade(&(adapter.clone() as std::rc::Rc<dyn ComposerOwner>));
        let setup = ComposerSetup {
            cwd: cwd.to_path_buf(),
            workspace: Some(window),
            return_sends: false,
            placeholder: placeholder.into(),
            outside_as_files: true,
            markdown: true,
        };
        std::rc::Rc::new(DescriptionField {
            field: ComposeField::new(mtm, setup, weak),
            _adapter: adapter,
        })
    }
}

impl ide_ui_factory::SettingsHost for Orders {
    fn defaults(&self) -> UserDefaults {
        defaults()
    }

    fn set_defaults(&self, defaults: UserDefaults) {
        set_defaults(&defaults);
    }

    fn models(&self, agent: &ide_factory::routing::Agent, root: Option<&Path>) -> ide_factory::models::Catalog {
        crate::leitstand::models::of(agent, root)
    }

    fn project_file(&self, root: &Path) -> (ProjectFile, workflow_file::Opened) {
        let opened = workflow_file::Opened::read(root);
        let catalogs = ide_ui_factory::model::settings::AGENTS
            .iter()
            .map(|agent| (agent.clone(), crate::leitstand::models::of(agent, Some(root))))
            .collect();
        let file = ProjectFile::new(opened.text().map(str::to_owned), false, self.defaults());
        (file.with_catalogs(catalogs), opened)
    }

    fn save_project_file(
        &self,
        root: &Path,
        file: (workflow_file::Opened, String),
        on_change: workflow_file::OnChange,
        then: Then<Result<(), workflow_file::Unsaved>>,
    ) {
        let Some(mtm) = ide_core::main_thread::marker() else {
            return;
        };
        let (orders, folder) = (Orders(self.0.clone()), root.to_path_buf());
        let saved = move |saved: Result<(), workflow_file::Unsaved>| {
            if saved.is_ok() {
                orders.factory(&folder).reload_rules();
            }
            then(saved);
        };
        // Only the copy's own writer touches a remote workspace's copy (E207); the file is written there.
        let store = ide_ui_remote::store_of(root);
        workflow_file::save(root, store, file, on_change, mtm, Box::new(saved));
    }

    fn provide_template(&self, root: &Path, kind: ide_factory::event::PromptKind, then: Then<std::io::Result<()>>) {
        if let Some(mtm) = ide_core::main_thread::marker() {
            template_file::provide(root, ide_ui_remote::store_of(root), kind, mtm, then);
        }
    }
}

/// Passes the compose field's changes on to the Leitstand's view, which the field holds only weakly.
struct FieldAdapter(std::rc::Weak<dyn ide_ui_factory::FieldOwner>);

impl ComposerOwner for FieldAdapter {
    fn changed(&self) {
        if let Some(owner) = self.0.upgrade() {
            owner.changed();
        }
    }
}

/// The AI tab's compose field as a draft's description.
struct DescriptionField {
    field: std::rc::Rc<ComposeField>,
    /// Keeps the adapter the field holds weakly.
    _adapter: std::rc::Rc<FieldAdapter>,
}

impl ide_ui_factory::DescriptionField for DescriptionField {
    fn view(&self) -> &objc2_app_kit::NSView {
        self.field.view()
    }

    fn text(&self) -> String {
        self.field.text()
    }

    fn set_text(&self, text: &str) {
        self.field.set_text(text);
    }

    fn attachments(&self) -> Vec<ide_thread::Attachment> {
        self.field.attachments()
    }

    fn set_attachments(&self, list: Vec<ide_thread::Attachment>) {
        self.field.set_attachments(list);
    }

    fn arriving(&self) -> bool {
        self.field.arriving()
    }

    fn set_label(&self, label: &str) {
        self.field.set_label(label);
    }

    fn attach(&self) {
        self.field.attach();
    }

    fn take_pasteboard(&self, pasteboard: &objc2_app_kit::NSPasteboard) -> bool {
        self.field.take_pasteboard(pasteboard)
    }
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
