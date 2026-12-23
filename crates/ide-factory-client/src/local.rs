//! The factory of a folder in the app's own runtime.

use std::path::{Path, PathBuf};

use ide_factory::metrics::Metrics;
use ide_factory::options::NewOrder;
use ide_factory::panel::{Board, Fleet, Panel};
use ide_factory::workflow::GateSandbox;
use ide_factory::{HunkId, OrderId, Refusal, Role, SessionKey};
use ide_leitstand::model::detail::Detail;
use ide_leitstand::model::draft::{Draft, DraftContext, KeptFile};
use ide_leitstand::model::setup::Setup;
use ide_leitstand::wire::not_now;
use ide_leitstand::{Command, SessionAccess, direct};

use crate::{Back, Commands, Drafts, FolderNotices, Host, Lifecycle, OrderTab, Orders, Sessions, SetupSteps, Then};

/// The factory of a folder in the app's own runtime; it answers at once, and as a folder without a factory once the app
/// is gone.
pub struct Local {
    back: Back,
    root: PathBuf,
}

impl Local {
    /// The factory of `root` in the Leitstand of the host `back` leads to.
    pub fn new(back: Back, root: &Path) -> Local {
        Local {
            back,
            root: root.to_path_buf(),
        }
    }

    fn with<R>(&self, f: impl FnOnce(&dyn Host) -> R) -> Option<R> {
        self.back.with(f)
    }
}

impl Lifecycle for Local {
    fn attach(&self) {
        self.with(|cx| direct::attach(cx, &self.root));
    }

    fn trust_changed(&self) {
        self.with(|cx| cx.leitstand().trust_changed(cx, &self.root));
    }

    fn folder_closed(&self, shown_elsewhere: bool) {
        self.with(|cx| cx.leitstand().folder_closed(cx, &self.root, shown_elsewhere));
    }

    fn would_pause(&self, shown_elsewhere: bool) -> Vec<String> {
        self.with(|cx| cx.leitstand().would_pause(&self.root, shown_elsewhere))
            .unwrap_or_default()
    }

    fn reload_rules(&self) {
        self.with(|cx| cx.leitstand().reload_rules(&self.root));
    }
}

impl Orders for Local {
    fn panel(&self) -> Option<Panel> {
        self.with(|cx| cx.leitstand().panel(&self.root)).flatten()
    }

    fn board(&self) -> Option<Board> {
        self.with(|cx| cx.leitstand().board(&self.root)).flatten()
    }

    fn fleet(&self) -> Option<Fleet> {
        self.with(|cx| cx.leitstand().fleet(&self.root)).flatten()
    }

    fn metrics(&self) -> Option<Metrics> {
        self.with(|cx| cx.leitstand().metrics(&self.root)).flatten()
    }

    fn order(&self, order: &OrderId) -> Option<Detail> {
        self.with(|cx| cx.leitstand().detail(&self.root, order)).flatten()
    }

    fn review_files(&self, order: &OrderId) -> Vec<(ide_git::FileDiff, Vec<HunkId>)> {
        self.with(|cx| ide_leitstand::review_files(cx.leitstand(), &self.root, order))
            .unwrap_or_default()
    }

    fn spec(&self, order: &OrderId) -> Option<String> {
        self.with(|cx| direct::spec(cx, &self.root, order)).flatten()
    }

    fn worktree(&self, order: &OrderId, then: Then<Option<PathBuf>>) {
        then(self.with(|cx| cx.leitstand().worktree(&self.root, order)).flatten());
    }

    fn loaded(&self) -> bool {
        self.with(|cx| cx.leitstand().has(&self.root)).unwrap_or(false)
    }

    fn notices(&self) -> FolderNotices {
        self.with(|cx| direct::notices(cx, &self.root))
            .map(FolderNotices::from)
            .unwrap_or_default()
    }
}

impl Commands for Local {
    fn new_order(&self, order: NewOrder, then: Then<Result<OrderId, Vec<Refusal>>>) {
        then(
            self.with(|cx| direct::new_order(cx, &self.root, order))
                .unwrap_or_else(|| Err(not_now())),
        );
    }

    fn command(&self, command: Command, then: Then<Vec<Refusal>>) {
        then(
            self.with(|cx| direct::command(cx, &self.root, command))
                .unwrap_or_else(not_now),
        );
    }

    fn check_issue(&self, order: &OrderId) {
        self.with(|cx| cx.leitstand().check_issue(&self.root, order));
    }
}

impl Drafts for Local {
    fn draft_context(&self) -> DraftContext {
        self.with(|cx| ide_leitstand::draft_context(cx.leitstand(), &self.root))
            .unwrap_or_default()
    }

    fn drafts(&self) -> Option<Vec<Draft>> {
        self.with(|cx| ide_leitstand::drafts(cx.leitstand(), &self.root))
    }

    fn new_draft_id(&self, then: Then<String>) {
        then(
            self.with(|cx| ide_leitstand::draft_id(cx.leitstand(), &self.root))
                .unwrap_or_default(),
        );
    }

    fn save_draft(&self, draft: Draft) {
        self.with(|cx| ide_leitstand::save_draft(cx.leitstand(), &self.root, draft));
    }

    fn keep_file(&self, draft: &str, file: KeptFile, then: Then<Option<PathBuf>>) {
        then(
            self.with(|cx| ide_leitstand::keep_file(cx.leitstand(), &self.root, draft, &file))
                .flatten(),
        );
    }

    fn discard_draft(&self, draft: &str) {
        self.with(|cx| ide_leitstand::discard_draft(cx.leitstand(), &self.root, draft));
    }

    fn start_draft(&self, draft: Draft) {
        self.with(|cx| ide_leitstand::start_draft(cx.leitstand(), &self.root, draft));
    }
}

impl SetupSteps for Local {
    fn setup(&self) -> Option<Setup> {
        self.with(|cx| ide_leitstand::setup(cx.leitstand(), &self.root))
            .flatten()
    }

    fn choose_setup(&self, runs: &[String], copied: &[bool], sandbox: GateSandbox) {
        self.with(|cx| ide_leitstand::choose_setup(cx.leitstand(), &self.root, runs, copied, sandbox));
    }

    fn try_setup(&self) {
        self.with(|cx| ide_leitstand::try_setup(cx.leitstand(), &self.root));
    }

    fn confirm_setup(&self) {
        self.with(|cx| ide_leitstand::confirm_setup(cx.leitstand(), &self.root));
    }
}

impl Sessions for Local {
    fn order_tab(&self, order: &OrderId, then: Then<Option<OrderTab>>) {
        let tab = self.with(|cx| {
            let found = cx.leitstand().order_session(&self.root, order)?;
            Some(OrderTab {
                session: found.id,
                badge: found.badge,
                title: found.title,
                sessions: cx.local_sessions(),
            })
        });
        then(tab.flatten());
    }

    fn activity(&self) -> Vec<(String, Role, SessionKey)> {
        self.with(|cx| SessionAccess(cx.leitstand()).activity(&self.root))
            .unwrap_or_default()
    }

    fn stop_turn(&self, key: &SessionKey) {
        self.with(|cx| SessionAccess(cx.leitstand()).stop_turn(key));
    }

    fn working_in(&self) -> bool {
        self.with(|cx| SessionAccess(cx.leitstand()).working_in(&self.root))
            .unwrap_or(false)
    }
}
