//! The Leitstand's views (`ide_ui_factory`) as the app reaches them: the panel of a window's folder, the items of the
//! File menu, the kinds the layout keeps, and the crate's `Host`, answered by the runtime in `crate::leitstand`.

use std::path::Path;

use ide_core::explain::Explained;
use ide_factory::options::NewOrder;
use ide_factory::panel::{Board, Fleet, Panel};
use ide_factory::workflow::{UserDefaults, WORKFLOW_FILE};
use ide_factory::{InputKind, OrderId, Refusal};
use ide_ui_agent::plan::{Spec, SpecAnswer};
use ide_ui_agent::{ComposeField, ComposerOwner, ComposerSetup};
use ide_ui_common::workbench::window_of;
use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_factory::model::detail::Detail;
use ide_ui_factory::model::draft::{Draft, DraftContext};
use ide_ui_factory::model::settings::ProjectFile;
use ide_ui_factory::{KeptFile, Then};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSMenuItem;

use crate::leitstand::remote::{Read, new_id};
use crate::leitstand::{Back, Command};
use crate::window::WindowController;
use ide_leitstand::wire::{Call, Ordered, ReviewFiles};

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
        InputKind::CommentSpec(id, text) => Command::CommentSpec { order: id, text },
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
        InputKind::BackToBuilder(id, text) => Command::BackToBuilder { order: id, text },
        InputKind::ChangeCriteria(id, text) => Command::ChangeCriteria { order: id, text },
        InputKind::ChangeOption(id, change) => Command::ChangeOption { order: id, change },
        InputKind::ByHand(id) => Command::ByHand(id),
        InputKind::BackToLeitstand(id) => Command::BackToLeitstand(id),
        InputKind::Edited(id) => Command::Edited(id),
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

/// The user's defaults for orders, kept in the settings (E183).
pub(crate) fn defaults() -> UserDefaults {
    ide_core::settings::Settings::load_user().get(&crate::leitstand::DEFAULTS)
}

/// Keeps `defaults` as the user's; the runtime hears of the written setting and reads every folder's rules again.
pub(crate) fn set_defaults(defaults: &UserDefaults) {
    if let Err(error) = ide_core::settings::Settings::load_user().set(&crate::leitstand::DEFAULTS, defaults) {
        ide_core::diag::report("saving the defaults of orders", error);
    }
}

fn not_now() -> Vec<Refusal> {
    ide_leitstand::wire::not_now()
}

impl Orders {
    /// What the server last answered to the read `call` while the orders run there, asking it again off the main
    /// thread (E430); `None` while they run here.
    fn read<T: ide_leitstand::wire::Kept>(&self, call: impl FnOnce() -> Call) -> Option<Read<T>> {
        let call = call();
        (self.0)
            .with(|cx| {
                crate::leitstand::remote::served_for(cx, &call).then(|| crate::leitstand::remote::read(cx, &call))
            })
            .flatten()
    }

    /// As [`Orders::read`], `Some(None)` while no answer came.
    fn served<T: ide_leitstand::wire::Kept>(&self, call: impl FnOnce() -> Call) -> Option<Option<T>> {
        self.read(call).map(Read::answer)
    }

    /// Sends the command `call` while the orders run in the server, off the main thread (E430), and hands `then` its
    /// answer, `None` where none came; gives `then` back while they run here.
    fn commanded<T, F>(&self, call: impl FnOnce() -> Call, then: F) -> Option<F>
    where
        T: serde::de::DeserializeOwned + 'static,
        F: FnOnce(Option<T>) + 'static,
    {
        let call = call();
        let mut then = Some(then);
        self.0.with(|cx| {
            if crate::leitstand::remote::served_for(cx, &call)
                && let Some(then) = then.take()
            {
                crate::leitstand::remote::call_then(cx, call, move |_, answer| {
                    then(answer.ok().and_then(|value| serde_json::from_value(value).ok()));
                });
            }
        });
        then
    }

    /// Sends `call` while the orders run in the server, without waiting for it; false while they run here.
    fn told(&self, call: impl FnOnce() -> Call) -> bool {
        let call = call();
        (self.0)
            .with(|cx| {
                let served = crate::leitstand::remote::served_for(cx, &call);
                if served {
                    crate::leitstand::remote::tell(cx, &call);
                }
                served
            })
            .unwrap_or(false)
    }
}

impl ide_ui_factory::OrdersHost for Orders {
    fn panel(&self, root: &Path) -> Panel {
        if let Some(panel) = self.served::<Option<Panel>>(|| Call::Panel(root.into())) {
            return panel.flatten().unwrap_or_default();
        }
        self.0
            .with(|cx| cx.leitstand().panel(root))
            .flatten()
            .unwrap_or_default()
    }

    fn board(&self, root: &Path) -> Option<Board> {
        if let Some(board) = self.served(|| Call::Board(root.into())) {
            return board.flatten();
        }
        self.0.with(|cx| cx.leitstand().board(root)).flatten()
    }

    fn fleet(&self, root: &Path) -> Option<Fleet> {
        if let Some(fleet) = self.served(|| Call::Fleet(root.into())) {
            return fleet.flatten();
        }
        self.0.with(|cx| cx.leitstand().fleet(root)).flatten()
    }

    fn metrics(&self, root: &Path) -> Option<ide_factory::metrics::Metrics> {
        if let Some(metrics) = self.served(|| Call::Metrics(root.into())) {
            return metrics.flatten();
        }
        self.0.with(|cx| cx.leitstand().metrics(root)).flatten()
    }

    fn order(&self, root: &Path, order: &OrderId) -> Option<Detail> {
        if let Some(detail) = self.served(|| Call::Detail {
            root: root.into(),
            order: order.clone(),
        }) {
            return detail.flatten();
        }
        self.0.with(|cx| cx.leitstand().detail(root, order)).flatten()
    }

    fn review_files(&self, root: &Path, order: &OrderId) -> Vec<(ide_git::FileDiff, Vec<ide_factory::HunkId>)> {
        if let Some(files) = self.served(|| Call::ReviewFiles {
            root: root.into(),
            order: order.clone(),
        }) {
            return files.map_or_else(Vec::new, |ReviewFiles(files)| files);
        }
        self.0
            .with(|cx| crate::leitstand::review_files(cx.leitstand(), root, order))
            .unwrap_or_default()
    }

    fn loaded(&self, root: &Path) -> bool {
        if let Some(has) = self.served(|| Call::Has(root.into())) {
            return has.unwrap_or(false);
        }
        self.0.with(|cx| cx.leitstand().has(root)).unwrap_or(false)
    }

    fn notices(&self, root: &Path) -> ide_ui_factory::FolderNotices {
        let not_taken = || {
            (self.0)
                .with(|cx| crate::leitstand::remote::not_taken(cx, root))
                .flatten()
        };
        if let Some(blocked) = crate::leitstand::remote::why_not(root).or_else(not_taken) {
            return ide_ui_factory::FolderNotices {
                blocked: Some(blocked),
                ..ide_ui_factory::FolderNotices::default()
            };
        }
        if let Some(notices) = self.read::<ide_leitstand::wire::Notices>(|| Call::Notices(root.into())) {
            return match notices {
                Read::Waiting => ide_ui_factory::FolderNotices::default(),
                Read::Unreached => ide_ui_factory::FolderNotices {
                    unreachable: true,
                    ..ide_ui_factory::FolderNotices::default()
                },
                Read::Answer(n) => ide_ui_factory::FolderNotices {
                    errors: n.errors,
                    loosenings: n.loosenings,
                    problems: n.problems,
                    unreachable: false,
                    blocked: None,
                },
            };
        }
        self.0
            .with(|cx| {
                let leitstand = cx.leitstand();
                ide_ui_factory::FolderNotices {
                    errors: leitstand.errors(root),
                    loosenings: leitstand.pending_loosenings(root),
                    problems: leitstand.restore_problems(root),
                    unreachable: false,
                    blocked: None,
                }
            })
            .unwrap_or_default()
    }
}

impl ide_ui_factory::CommandsHost for Orders {
    fn new_order(&self, root: &Path, order: NewOrder, then: Then<Result<OrderId, Vec<Refusal>>>) {
        let then =
            move |started: Option<Ordered>| then(started.map_or_else(|| Err(not_now()), |Ordered(started)| started));
        let Some(then) = self.commanded(
            || Call::New {
                root: root.into(),
                order: Box::new(order.clone()),
                once: new_id(),
            },
            then,
        ) else {
            return;
        };
        let started = (self.0)
            .with(|cx| cx.leitstand().command(&**cx, root, Command::New(order)))
            .flatten();
        then(Some(Ordered(started.ok_or_else(not_now))));
    }

    fn send(&self, root: &Path, kind: InputKind, then: Then<Vec<Refusal>>) {
        let Some(command) = command(kind) else {
            return then(not_now());
        };
        self.run(root, command, then);
    }

    fn decide(
        &self,
        root: &Path,
        order: &OrderId,
        request: &ide_factory::RequestId,
        allow: bool,
        then: Then<Vec<Refusal>>,
    ) {
        let decide = Command::Decide {
            order: order.clone(),
            request: request.clone(),
            allow,
        };
        self.run(root, decide, then);
    }

    fn confirm_loosening(&self, root: &Path, loosening: &ide_factory::workflow::rules::Loosening) {
        self.run(root, Command::ConfirmLoosening(loosening.clone()), Box::new(drop));
    }

    fn check_issue(&self, root: &Path, order: &OrderId) {
        if !self.told(|| Call::CheckIssue {
            root: root.into(),
            order: order.clone(),
        }) {
            self.0.with(|cx| cx.leitstand().check_issue(root, order));
        }
    }
}

impl Orders {
    /// Runs the user's `command` on the factory of `root`, wherever it runs; `then` hears what its step refused.
    fn run(&self, root: &Path, command: Command, then: Then<Vec<Refusal>>) {
        let then = move |refused: Option<Vec<Refusal>>| then(refused.unwrap_or_else(not_now));
        let Some(then) = self.commanded(
            || Call::Command {
                root: root.into(),
                command: command.clone(),
                once: new_id(),
            },
            then,
        ) else {
            return;
        };
        let refused = (self.0).with(|cx| {
            let leitstand = cx.leitstand();
            let command = leitstand.confirming_gates(root, command);
            leitstand.command(&**cx, root, command);
            leitstand.refusals(root)
        });
        then(Some(refused.unwrap_or_default()));
    }
}

impl ide_ui_factory::DraftsHost for Orders {
    fn draft_context(&self, root: &Path) -> DraftContext {
        if let Some(context) = self.served(|| Call::DraftContext(root.into())) {
            return context.unwrap_or_default();
        }
        self.0
            .with(|cx| crate::leitstand::draft_context(cx.leitstand(), root))
            .unwrap_or_default()
    }

    fn drafts(&self, root: &Path) -> Vec<Draft> {
        if let Some(drafts) = self.served(|| Call::Drafts(root.into())) {
            return drafts.unwrap_or_default();
        }
        self.0
            .with(|cx| crate::leitstand::drafts(cx.leitstand(), root))
            .unwrap_or_default()
    }

    fn read_drafts(&self, root: &Path) -> Option<Vec<Draft>> {
        if let Some(drafts) = self.served(|| Call::Drafts(root.into())) {
            return drafts;
        }
        self.0.with(|cx| crate::leitstand::drafts(cx.leitstand(), root))
    }

    fn new_draft_id(&self, root: &Path, then: Then<String>) {
        let then = move |id: Option<String>| then(id.unwrap_or_default());
        let Some(then) = self.commanded(|| Call::DraftId(root.into()), then) else {
            return;
        };
        then((self.0).with(|cx| crate::leitstand::draft_id(cx.leitstand(), root)));
    }

    fn save_draft(&self, root: &Path, draft: Draft) {
        if !self.told(|| Call::SaveDraft {
            root: root.into(),
            draft: draft.clone(),
        }) {
            self.0
                .with(|cx| crate::leitstand::save_draft(cx.leitstand(), root, draft));
        }
    }

    fn keep_file(&self, root: &Path, draft: &str, file: KeptFile, then: Then<Option<std::path::PathBuf>>) {
        let then = move |kept: Option<Option<std::path::PathBuf>>| then(kept.flatten());
        let Some(then) = self.commanded(
            || Call::KeepFile {
                root: root.into(),
                draft: draft.to_string(),
                file: file.clone(),
            },
            then,
        ) else {
            return;
        };
        let kept = (self.0).with(|cx| crate::leitstand::keep_file(cx.leitstand(), root, draft, &file));
        then(kept);
    }

    fn discard_draft(&self, root: &Path, draft: &str) {
        if !self.told(|| Call::DiscardDraft {
            root: root.into(),
            draft: draft.to_string(),
        }) {
            self.0
                .with(|cx| crate::leitstand::discard_draft(cx.leitstand(), root, draft));
        }
    }

    fn start_draft(&self, root: &Path, draft: Draft) {
        if !self.told(|| Call::StartDraft {
            root: root.into(),
            draft: draft.clone(),
            once: new_id(),
        }) {
            self.0
                .with(|cx| crate::leitstand::start_draft(cx.leitstand(), root, draft));
        }
    }
}

impl ide_ui_factory::SetupHost for Orders {
    fn setup(&self, root: &Path) -> Option<ide_ui_factory::model::setup::Setup> {
        if let Some(setup) = self.served(|| Call::Setup(root.into())) {
            return setup.flatten();
        }
        self.0
            .with(|cx| crate::leitstand::setup(cx.leitstand(), root))
            .flatten()
    }

    fn choose_setup(&self, root: &Path, runs: &[String], copied: &[bool], sandbox: ide_factory::workflow::GateSandbox) {
        let call = || Call::ChooseSetup {
            root: root.into(),
            runs: runs.to_vec(),
            copied: copied.to_vec(),
            sandbox,
        };
        if !self.told(call) {
            self.0
                .with(|cx| crate::leitstand::choose_setup(cx.leitstand(), root, runs, copied, sandbox));
        }
    }

    fn try_setup(&self, root: &Path) {
        if !self.told(|| Call::TrySetup(root.into())) {
            self.0.with(|cx| crate::leitstand::try_setup(cx.leitstand(), root));
        }
    }

    fn confirm_setup(&self, root: &Path) {
        if !self.told(|| Call::ConfirmSetup(root.into())) {
            self.0.with(|cx| crate::leitstand::confirm_setup(cx.leitstand(), root));
        }
    }
}

impl ide_ui_factory::OpenHost for Orders {
    fn open_diff(&self, window: WorkspaceId, root: &Path, order: &OrderId) -> bool {
        // An order's worktree on a remote workspace's machine lies outside its copy, so no Git panel here shows it.
        if crate::leitstand::remote::is_remote(root) {
            return false;
        }
        let reveal = move |cx: &crate::context::AppContext, tree: Option<std::path::PathBuf>| {
            if let (Some(controller), Some(tree)) = (cx.windows().get(window_of(window).get()), tree) {
                controller
                    .sidebar()
                    .activate_panel(ide_ui_common::workbench::Panel::Git);
                ide_ui_git::reveal_tree(cx.git(), &*controller, &tree);
            }
        };
        self.0.with(|cx| {
            if !crate::leitstand::remote::served(cx) {
                return reveal(cx, cx.leitstand().worktree(root, order));
            }
            let call = Call::Worktree {
                root: root.into(),
                order: order.clone(),
            };
            crate::leitstand::remote::call_then(cx, call, move |cx, answer| {
                reveal(
                    cx,
                    answer
                        .ok()
                        .and_then(|value| serde_json::from_value(value).ok())
                        .flatten(),
                );
            });
        });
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
        let markdown = match self.served::<Option<String>>(|| Call::Spec {
            root: root.into(),
            order: order.clone(),
        }) {
            Some(spec) => spec.flatten(),
            None => self
                .0
                .with(|cx| {
                    cx.leitstand()
                        .with_order(root, order, |o| o.review().spec().map(str::to_string))
                })
                .flatten()
                .flatten(),
        }?;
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
        match ide_ui_remote::store_of(root) {
            // Only the copy's own writer touches a remote workspace's copy (E207); the file is written there.
            Some(store) => store.write(&path, text.as_bytes(), None).map_err(|error| match error {
                ide_document::StoreError::Io(error) => Explained::of(&error),
                // Writing without an expected content never finds it changed.
                ide_document::StoreError::Changed => Explained::of(&std::io::Error::other("changed")),
            })?,
            None => path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, text))
                .map_err(|error| Explained::of(&error))?,
        }
        if !self.told(|| Call::ReloadRules(root.into())) {
            self.0.with(|cx| cx.leitstand().reload_rules(root));
        }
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
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;

#[cfg(test)]
#[path = "leitstand_ui_tests.rs"]
mod tests;
