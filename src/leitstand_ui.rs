//! The Leitstand's views (`ide_ui_factory`) as the app reaches them: the panel of a window's folder, the items of the
//! File menu, the kinds the layout keeps, and the crate's `Host`, answered by the runtime in `crate::leitstand`.

use std::path::Path;

use ide_core::explain::Explained;
use ide_factory::options::NewOrder;
use ide_factory::panel::{Board, Fleet, Panel};
use ide_factory::workflow::{UserDefaults, WORKFLOW_FILE};
use ide_factory::{Condition, InputKind, OrderId, Refusal, Refused, WaitReason};
use ide_ui_agent::plan::{Spec, SpecAnswer};
use ide_ui_agent::{ComposeField, ComposerOwner, ComposerSetup};
use ide_ui_common::workbench::window_of;
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_factory::KeptFile;
use ide_ui_factory::model::detail::Detail;
use ide_ui_factory::model::draft::{Draft, DraftContext};
use ide_ui_factory::model::settings::ProjectFile;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

use crate::leitstand::{Back, Command};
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

/// The runtime's command for a user command the views send, if it is one.
fn command(kind: InputKind) -> Option<Command> {
    Some(match kind {
        InputKind::Approve(id) => Command::Approve(id),
        InputKind::CommentSpec(id, text) => Command::CommentSpec(id, text),
        InputKind::DiffOpened(id) => Command::DiffOpened(id),
        InputKind::Accept {
            order,
            fingerprint,
            rejected,
        } => Command::Accept {
            order,
            fingerprint,
            rejected,
        },
        InputKind::KeepBranch {
            order,
            fingerprint,
            rejected,
        } => Command::KeepBranch {
            order,
            fingerprint,
            rejected,
        },
        InputKind::Publish {
            order,
            fingerprint,
            rejected,
            texts,
        } => Command::Publish {
            order,
            fingerprint,
            rejected,
            texts,
        },
        InputKind::BackToBuilder(id, text) => Command::BackToBuilder(id, text),
        InputKind::ChangeCriteria(id, text) => Command::ChangeCriteria(id, text),
        InputKind::ChangeOption(id, change) => Command::ChangeOption(id, change),
        InputKind::ByHand(id) => Command::ByHand(id),
        InputKind::BackToLeitstand(id) => Command::BackToLeitstand(id),
        InputKind::Abort(id) => Command::Abort(id),
        InputKind::Delete(id) => Command::Delete(id),
        InputKind::Resume(id) => Command::Resume(id),
        InputKind::Continue(id) => Command::Continue(id),
        InputKind::Answer { order, request, text } => Command::Answer { order, request, text },
        InputKind::ConfirmGates(hash) => Command::ConfirmGates(hash),
        InputKind::TakeIssueChange(id) => Command::TakeIssueChange(id),
        InputKind::AnswerQuestions { order, answers } => Command::AnswerQuestions { order, answers },
        InputKind::ApproveSplit { order, edits } => Command::ApproveSplit { order, edits },
        _ => return None,
    })
}

/// The user's defaults for orders (E183).
pub(crate) fn defaults() -> UserDefaults {
    ide_core::settings::Settings::load_user().get(&crate::leitstand::DEFAULTS)
}

/// Keeps `defaults` as the user's; the runtime hears of the written setting and reads every folder's rules again.
pub(crate) fn set_defaults(defaults: &UserDefaults) {
    if let Err(error) = ide_core::settings::Settings::load_user().set(&crate::leitstand::DEFAULTS, defaults) {
        ide_core::diag::report("saving the defaults of orders", error);
    }
}

/// "Weiter" on an order that waits for changed gate commands confirms the folder's current set (E190).
fn gates_confirmed(leitstand: &crate::leitstand::Leitstand, root: &Path, command: Command) -> Command {
    let Command::Continue(order) = &command else {
        return command;
    };
    let waits = leitstand
        .with_order(root, order, |o| {
            *o.condition() == Condition::Waiting(WaitReason::GateCommandsChanged)
        })
        .unwrap_or(false);
    match leitstand.gates(root) {
        Some((hash, false)) if waits => Command::ConfirmGates(hash),
        _ => command,
    }
}

fn not_now() -> Vec<Refusal> {
    vec![Refusal {
        order: None,
        why: Refused::NotNow,
    }]
}

impl ide_ui_factory::OrdersHost for Orders {
    fn panel(&self, root: &Path) -> Panel {
        self.0
            .with(|cx| cx.leitstand().panel(root))
            .flatten()
            .unwrap_or_default()
    }

    fn board(&self, root: &Path) -> Option<Board> {
        self.0.with(|cx| cx.leitstand().board(root)).flatten()
    }

    fn fleet(&self, root: &Path) -> Option<Fleet> {
        self.0.with(|cx| cx.leitstand().fleet(root)).flatten()
    }

    fn metrics(&self, root: &Path) -> Option<ide_factory::metrics::Metrics> {
        self.0.with(|cx| cx.leitstand().metrics(root)).flatten()
    }

    fn order(&self, root: &Path, order: &OrderId) -> Option<Detail> {
        self.0.with(|cx| cx.leitstand().detail(root, order)).flatten()
    }

    fn review_files(&self, root: &Path, order: &OrderId) -> Vec<(ide_git::FileDiff, Vec<ide_factory::HunkId>)> {
        self.0
            .with(|cx| crate::leitstand::review_files(cx.leitstand(), root, order))
            .unwrap_or_default()
    }

    fn loaded(&self, root: &Path) -> bool {
        self.0.with(|cx| cx.leitstand().has(root)).unwrap_or(false)
    }

    fn notices(&self, root: &Path) -> ide_ui_factory::FolderNotices {
        self.0
            .with(|cx| {
                let leitstand = cx.leitstand();
                ide_ui_factory::FolderNotices {
                    errors: leitstand.errors(root),
                    loosenings: leitstand.pending_loosenings(root),
                    problems: leitstand.restore_problems(root),
                }
            })
            .unwrap_or_default()
    }
}

impl ide_ui_factory::CommandsHost for Orders {
    fn new_order(&self, root: &Path, order: NewOrder) -> Result<OrderId, Vec<Refusal>> {
        self.0
            .with(|cx| cx.leitstand().command(&**cx, root, Command::New(order)))
            .flatten()
            .ok_or_else(not_now)
    }

    fn send(&self, root: &Path, kind: InputKind) -> Vec<Refusal> {
        let Some(command) = command(kind) else {
            return not_now();
        };
        self.0
            .with(|cx| {
                let leitstand = cx.leitstand();
                let command = gates_confirmed(leitstand, root, command);
                leitstand.command(&**cx, root, command);
                leitstand.refusals(root)
            })
            .unwrap_or_default()
    }

    fn decide(&self, root: &Path, order: &OrderId, request: &ide_factory::RequestId, allow: bool) -> Vec<Refusal> {
        self.0
            .with(|cx| {
                let decide = Command::Decide {
                    order: order.clone(),
                    request: request.clone(),
                    allow,
                };
                cx.leitstand().command(&**cx, root, decide);
                cx.leitstand().refusals(root)
            })
            .unwrap_or_default()
    }

    fn confirm_loosening(&self, root: &Path, loosening: &ide_factory::workflow::rules::Loosening) {
        self.0.with(|cx| {
            cx.leitstand()
                .command(&**cx, root, Command::ConfirmLoosening(loosening.clone()))
        });
    }

    fn check_issue(&self, root: &Path, order: &OrderId) {
        self.0.with(|cx| cx.leitstand().check_issue(root, order));
    }
}

impl ide_ui_factory::DraftsHost for Orders {
    fn draft_context(&self, root: &Path) -> DraftContext {
        self.0
            .with(|cx| crate::leitstand::draft_context(cx.leitstand(), root))
            .unwrap_or_default()
    }

    fn drafts(&self, root: &Path) -> Vec<Draft> {
        self.0
            .with(|cx| crate::leitstand::drafts(cx.leitstand(), root))
            .unwrap_or_default()
    }

    fn new_draft_id(&self, root: &Path) -> String {
        self.0
            .with(|cx| crate::leitstand::draft_id(cx.leitstand(), root))
            .unwrap_or_default()
    }

    fn save_draft(&self, root: &Path, draft: Draft) {
        self.0
            .with(|cx| crate::leitstand::save_draft(cx.leitstand(), root, draft));
    }

    fn keep_file(&self, root: &Path, draft: &str, file: KeptFile) -> Option<std::path::PathBuf> {
        self.0
            .with(|cx| crate::leitstand::keep_file(cx.leitstand(), root, draft, &file))
            .flatten()
    }

    fn discard_draft(&self, root: &Path, draft: &str) {
        self.0
            .with(|cx| crate::leitstand::discard_draft(cx.leitstand(), root, draft));
    }

    fn start_draft(&self, root: &Path, draft: Draft) {
        self.0
            .with(|cx| crate::leitstand::start_draft(cx.leitstand(), root, draft));
    }
}

impl ide_ui_factory::SetupHost for Orders {
    fn setup(&self, root: &Path) -> Option<ide_ui_factory::model::setup::Setup> {
        self.0
            .with(|cx| crate::leitstand::setup(cx.leitstand(), root))
            .flatten()
    }

    fn choose_setup(&self, root: &Path, runs: &[String], copied: &[bool], sandbox: ide_factory::workflow::GateSandbox) {
        self.0
            .with(|cx| crate::leitstand::choose_setup(cx.leitstand(), root, runs, copied, sandbox));
    }

    fn try_setup(&self, root: &Path) {
        self.0.with(|cx| crate::leitstand::try_setup(cx.leitstand(), root));
    }

    fn confirm_setup(&self, root: &Path) {
        self.0.with(|cx| crate::leitstand::confirm_setup(cx.leitstand(), root));
    }
}

impl ide_ui_factory::OpenHost for Orders {
    fn open_diff(&self, window: WorkspaceId, root: &Path, order: &OrderId) {
        self.0.with(|cx| {
            let controller = cx.windows().get(window_of(window).get());
            let tree = cx.leitstand().worktree(root, order);
            if let (Some(controller), Some(tree)) = (controller, tree) {
                controller.activate_panel(ide_ui_common::workbench::Panel::Git);
                ide_ui_git::reveal_tree(cx.git(), &*controller, &tree);
            }
        });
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
        if found.flatten().is_some() || !crate::project::is_trusted(root) {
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
        let opened = self
            .0
            .with(|cx| crate::leitstand::open_tab(cx, window_of(window), root, order));
        if opened != Some(true) {
            // A session on a path the AI tab does not follow yet, or none that runs: the worktree is what there is.
            self.open_diff(window, root, order);
        }
    }

    fn open_terminal(&self, window: WorkspaceId, cwd: &Path) {
        self.0.with(|cx| {
            if let Some(controller) = cx.windows().get(window_of(window).get()) {
                crate::terminal::open_tab(&controller, Some(cwd));
            }
        });
    }

    fn notify(&self, _root: &Path, _notification: ide_ui_factory::Notification) {
        // The runtime posts each notification from the factory's own effect; the views' would arrive twice.
    }
}

impl ide_ui_factory::ViewsHost for Orders {
    fn spec_view(
        &self,
        _window: WorkspaceId,
        root: &Path,
        order: &OrderId,
        then: std::rc::Rc<dyn Fn(ide_ui_factory::SpecAction)>,
    ) -> Option<Retained<objc2_app_kit::NSView>> {
        // The factory's text is the file's: the specification's file is written from it after the step's log.
        let markdown = self
            .0
            .with(|cx| cx.leitstand().with_order(root, order, |o| o.spec().map(str::to_string)))
            .flatten()
            .flatten()?;
        let answer = std::rc::Rc::new(move |answer: SpecAnswer| {
            then(match answer {
                SpecAnswer::Approve => ide_ui_factory::SpecAction::Approve,
                SpecAnswer::Comment(text) => ide_ui_factory::SpecAction::Comment(text),
                SpecAnswer::Discard => ide_ui_factory::SpecAction::Discard,
            });
        });
        let mtm = MainThreadMarker::new()?;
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

    fn project_file(&self, root: &Path) -> ProjectFile {
        let text = std::fs::read_to_string(root.join(WORKFLOW_FILE)).ok();
        let catalogs = ide_ui_factory::model::settings::AGENTS
            .iter()
            .map(|agent| (agent.clone(), crate::leitstand::models::of(agent, Some(root))))
            .collect();
        ProjectFile::new(text, false, self.defaults()).with_catalogs(catalogs)
    }

    fn save_project_file(&self, root: &Path, text: &str) -> Result<(), Explained> {
        let path = root.join(WORKFLOW_FILE);
        path.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, text))
            .map_err(|error| Explained::of(&error))?;
        self.0.with(|cx| cx.leitstand().reload_rules(root));
        Ok(())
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
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

#[cfg(test)]
#[path = "leitstand_ui_tests.rs"]
mod tests;
