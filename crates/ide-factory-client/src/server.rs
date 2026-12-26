//! The factory of a folder in the server that runs its orders: the app's own, or that of a remote workspace's machine.

use std::path::{Path, PathBuf};

use ide_agent_host::reach::Unreached;
use ide_factory::metrics::Metrics;
use ide_factory::options::NewOrder;
use ide_factory::panel::{Board, Fleet, Panel};
use ide_factory::workflow::GateSandbox;
use ide_factory::{HunkId, OrderId, Refusal, Role, SessionKey};
use ide_leitstand::Command;
use ide_leitstand::model::detail::Detail;
use ide_leitstand::model::draft::{Draft, DraftContext, KeptFile};
use ide_leitstand::model::setup::Setup;
use ide_leitstand::model::words;
use ide_leitstand::wire::{Call, FoundSession, Kept, Notices, Ordered, ReviewFiles, Working, not_now};
use ide_wire::capability;
use serde::de::DeserializeOwned;
use splat_i18n::t;

use crate::kept::Read;
use crate::{
    Back, Commands, Drafts, FolderNotices, Host, Lifecycle, OrderTab, Orders, Sessions, SetupSteps, Then, calls, new_id,
};

/// The factory of a folder in a server. A read hands out the last answer and asks again off the main thread; a command
/// goes out after those before it, and one that finds no server is refused as not now.
pub struct Server {
    back: Back,
    root: PathBuf,
}

impl Server {
    /// The factory of `root` in the server the host `back` leads to names for it.
    pub fn new(back: Back, root: &Path) -> Server {
        Server {
            back,
            root: root.to_path_buf(),
        }
    }

    fn read<T: Kept>(&self, call: &Call) -> Read<T> {
        (self.back)
            .with(|cx| calls::read(cx, &self.root, call))
            .unwrap_or(Read::Unreached)
    }

    fn answer<T: Kept>(&self, call: &Call) -> Option<T> {
        self.read(call).answer()
    }

    /// Makes `call` after the calls before it; `then` hears its answer, `None` where none came, and the host while the
    /// app runs.
    fn ask<T: DeserializeOwned + 'static>(
        &self,
        call: Call,
        then: impl FnOnce(Option<&dyn Host>, Option<T>) + 'static,
    ) {
        let mut then = Some(then);
        self.back.with(|cx| {
            let Some(then) = then.take() else { return };
            let name = call.name();
            calls::call_then(cx, &self.root, call, move |cx, answer| {
                let answer = answer
                    .map_err(|why| calls::unanswered(&name, why))
                    .ok()
                    .and_then(|value| calls::readable(&name, value));
                then(Some(cx), answer);
            });
        });
        if let Some(then) = then {
            then(None, None);
        }
    }

    /// Makes `call`, whose answer is nothing, after the calls before it.
    fn tell(&self, call: Call) {
        self.back.with(|cx| calls::tell(cx, &self.root, call));
    }

    fn root(&self) -> PathBuf {
        self.root.clone()
    }

    /// Why the server that would run the folder's orders does not take them.
    fn blocked(&self) -> Option<String> {
        self.back
            .with(|cx| {
                cx.factory_blocked(&self.root).or_else(|| {
                    let takes = cx.factory_route(&self.root)?.client.can(capability::ORDERS);
                    (!takes).then(|| {
                        t("Der Server bietet die Software Factory nicht an. Aktualisiere den Server.").to_owned()
                    })
                })
            })
            .flatten()
    }
}

impl Server {
    /// The tab of a draft closes once the drafts lack it and takes over what they say of it, so what the app changed
    /// itself has to be among them at once.
    fn amend_drafts(&self, change: impl FnOnce(&mut Vec<Draft>)) {
        self.back
            .with(|cx| calls::amend(cx, &Call::Drafts(self.root()), change));
    }
}

/// What the tab of a draft says when the server did not take its start.
fn not_started(why: Unreached) -> String {
    match why {
        Unreached::Unreachable => t("Der Server ist nicht erreichbar.").to_owned(),
        Unreached::Unanswered | Unreached::Unknowable => t("Der Server hat zu lange nicht geantwortet.").to_owned(),
        Unreached::Gone | Unreached::Mismatch | Unreached::Unsupported => {
            not_now().iter().map(words::refusal).collect()
        }
    }
}

impl From<Notices> for FolderNotices {
    fn from(notices: Notices) -> FolderNotices {
        FolderNotices {
            errors: notices.errors,
            loosenings: notices.loosenings,
            problems: notices.problems,
            unreachable: false,
            blocked: None,
        }
    }
}

impl Lifecycle for Server {
    fn attach(&self) {
        // Without a connection the folder attaches once the server answers.
        self.back.with(|cx| {
            if let Some(route) = cx.factory_route(&self.root) {
                calls::tell_on(cx, route, Call::Attach(self.root()));
            }
        });
    }

    fn trust_changed(&self) {
        self.tell(Call::TrustChanged(self.root()));
    }

    /// In the server the orders run on without a window.
    fn folder_closed(&self, _shown_elsewhere: bool) {}

    fn would_pause(&self, _shown_elsewhere: bool) -> Vec<String> {
        Vec::new()
    }

    fn reload_rules(&self) {
        self.tell(Call::ReloadRules(self.root()));
    }
}

impl Orders for Server {
    fn panel(&self) -> Option<Panel> {
        self.answer::<Option<Panel>>(&Call::Panel(self.root())).flatten()
    }

    fn board(&self) -> Option<Board> {
        self.answer::<Option<Board>>(&Call::Board(self.root())).flatten()
    }

    fn fleet(&self) -> Option<Fleet> {
        self.answer::<Option<Fleet>>(&Call::Fleet(self.root())).flatten()
    }

    fn metrics(&self) -> Option<Metrics> {
        self.answer::<Option<Metrics>>(&Call::Metrics(self.root())).flatten()
    }

    fn order(&self, order: &OrderId) -> Option<Detail> {
        let (root, order) = (self.root(), order.clone());
        self.answer::<Option<Detail>>(&Call::Detail { root, order }).flatten()
    }

    fn review_files(&self, order: &OrderId) -> Vec<(ide_git::FileDiff, Vec<HunkId>)> {
        let (root, order) = (self.root(), order.clone());
        self.answer(&Call::ReviewFiles { root, order })
            .map_or_else(Vec::new, |ReviewFiles(files)| files)
    }

    fn spec(&self, order: &OrderId) -> Option<String> {
        let (root, order) = (self.root(), order.clone());
        self.answer::<Option<String>>(&Call::Spec { root, order }).flatten()
    }

    fn worktree(&self, order: &OrderId, then: Then<Option<PathBuf>>) {
        let (root, order) = (self.root(), order.clone());
        self.ask(Call::Worktree { root, order }, |_, tree: Option<Option<PathBuf>>| {
            then(tree.flatten());
        });
    }

    fn loaded(&self) -> bool {
        self.answer(&Call::Has(self.root())).unwrap_or(false)
    }

    fn notices(&self) -> FolderNotices {
        if let Some(blocked) = self.blocked() {
            return FolderNotices {
                blocked: Some(blocked),
                ..FolderNotices::default()
            };
        }
        match self.read::<Notices>(&Call::Notices(self.root())) {
            Read::Waiting => FolderNotices::default(),
            Read::Unreached => FolderNotices {
                unreachable: true,
                ..FolderNotices::default()
            },
            Read::Answer(notices) => notices.into(),
        }
    }
}

impl Commands for Server {
    fn new_order(&self, order: NewOrder, then: Then<Result<OrderId, Vec<Refusal>>>) {
        let call = Call::New {
            root: self.root(),
            order: Box::new(order),
            once: new_id(),
        };
        self.ask(call, |_, started: Option<Ordered>| {
            then(started.map_or_else(|| Err(not_now()), |Ordered(started)| started));
        });
    }

    fn command(&self, command: Command, then: Then<Vec<Refusal>>) {
        let call = Call::Command {
            root: self.root(),
            command,
            once: new_id(),
        };
        self.ask(call, |_, refused: Option<Vec<Refusal>>| {
            then(refused.unwrap_or_else(not_now));
        });
    }

    fn check_issue(&self, order: &OrderId) {
        let (root, order) = (self.root(), order.clone());
        self.tell(Call::CheckIssue { root, order });
    }
}

impl Drafts for Server {
    fn draft_context(&self) -> DraftContext {
        self.answer(&Call::DraftContext(self.root())).unwrap_or_default()
    }

    fn drafts(&self) -> Option<Vec<Draft>> {
        self.answer(&Call::Drafts(self.root()))
    }

    fn new_draft_id(&self, then: Then<Option<String>>) {
        self.ask(Call::DraftId(self.root()), |_, id| then(id));
    }

    fn save_draft(&self, draft: Draft) {
        let root = self.root();
        self.amend_drafts(|drafts| match drafts.iter_mut().find(|kept| kept.id() == draft.id()) {
            Some(kept) => *kept = draft.clone(),
            None => drafts.push(draft.clone()),
        });
        self.tell(Call::SaveDraft { root, draft });
    }

    fn keep_file(&self, draft: &str, file: KeptFile, then: Then<Option<PathBuf>>) {
        let (root, draft) = (self.root(), draft.to_string());
        self.ask(
            Call::KeepFile { root, draft, file },
            |_, kept: Option<Option<PathBuf>>| {
                then(kept.flatten());
            },
        );
    }

    fn discard_draft(&self, draft: &str) {
        let (root, draft) = (self.root(), draft.to_string());
        self.amend_drafts(|drafts| drafts.retain(|kept| kept.id() != draft));
        self.tell(Call::DiscardDraft { root, draft });
    }

    fn start_draft(&self, draft: Draft) {
        let (root, id) = (self.root(), draft.id().to_owned());
        let call = Call::StartDraft {
            root: self.root(),
            draft,
            once: new_id(),
        };
        self.back.with(|cx| {
            cx.factory_calls().outdate();
            let name = call.name();
            calls::call_then(cx, &self.root, call, move |cx, answer| {
                if let Err(why) = answer {
                    calls::unanswered(&name, why);
                    cx.draft_started(&root, &id, Err(vec![not_started(why)]));
                }
            });
        });
    }
}

impl SetupSteps for Server {
    fn setup(&self) -> Option<Setup> {
        self.answer::<Option<Setup>>(&Call::Setup(self.root())).flatten()
    }

    fn choose_setup(&self, runs: &[String], copied: &[bool], sandbox: GateSandbox) {
        self.tell(Call::ChooseSetup {
            root: self.root(),
            runs: runs.to_vec(),
            copied: copied.to_vec(),
            sandbox,
        });
    }

    fn try_setup(&self) {
        self.tell(Call::TrySetup(self.root()));
    }

    fn confirm_setup(&self) {
        self.tell(Call::ConfirmSetup(self.root()));
    }
}

impl Sessions for Server {
    fn order_tab(&self, order: &OrderId, then: Then<Option<OrderTab>>) {
        let root = self.root();
        let call = Call::OrderSession {
            root: root.clone(),
            order: order.clone(),
        };
        self.ask(call, move |cx, found: Option<Option<FoundSession>>| {
            let tab = found.flatten().zip(cx).and_then(|(found, cx)| {
                let (session, sessions) = cx.served_session(&cx.factory_route(&root)?, found.id);
                Some(OrderTab {
                    session,
                    badge: found.badge,
                    title: found.title,
                    sessions,
                })
            });
            then(tab);
        });
    }

    fn activity(&self) -> Vec<(String, Role, SessionKey)> {
        self.answer(&Call::Activity(self.root()))
            .map_or_else(Vec::new, |Working(sessions)| sessions)
    }

    fn stop_turn(&self, key: &SessionKey) {
        self.tell(Call::StopTurn {
            key: key.clone(),
            once: new_id(),
        });
    }

    fn working_in(&self) -> bool {
        self.answer(&Call::WorkingIn(self.root())).unwrap_or(false)
    }
}
