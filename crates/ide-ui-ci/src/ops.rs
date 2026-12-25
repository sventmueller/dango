//! What the CI panel does: re-running, starting and cancelling runs and jobs, opening logs and pages, handing a failure
//! to an agent (I8), starting merge requests and issues in the browser, and taking or forgetting a token.

use std::rc::Rc;

use ide_ci::{Client, Job, Run};
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::workspace_host::{Trust, Workspace};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSAlertThirdButtonReturn, NSPasteboard, NSPasteboardTypeString, NSPopUpButton, NSSecureTextField, NSStackView,
    NSTextField, NSUserInterfaceLayoutOrientation, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSURL};
use splat_i18n::{t, tf};

use super::host::{host, with_panel};
use super::log_tab::LogTab;
use super::model::Tab;
use super::panel::CiPanel;
use super::sign_in::availability;
use super::{logs, model, work};
use ide_ui_common::constant;
use ide_ui_common::scale;
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::ns;

/// How many lines of a failed job's log an agent gets.
const EXCERPT_LINES: usize = 120;

impl CiPanel {
    fn client(&self) -> Option<Client> {
        self.read().client.clone()
    }

    /// Starts the failed jobs of `run` again.
    pub(crate) fn rerun(&self, run: Option<Run>) {
        let (Some(run), Some(client)) = (run, self.client()) else {
            return;
        };
        self.act(move || client.rerun_failed(&run));
    }

    /// Starts every job of `run` again, where workflow files run.
    pub(crate) fn rerun_all(&self, run: Option<Run>) {
        let (Some(run), Some(client)) = (run, self.client()) else {
            return;
        };
        self.act(move || client.rerun_all(&run));
    }

    /// Starts the finished `job` again.
    pub(crate) fn retry_job(&self, job: Option<Job>) {
        let (Some(job), Some(client)) = (job, self.client()) else {
            return;
        };
        self.act(move || client.retry_job(&job));
    }

    /// Starts `job`, which waits for someone: plays it on GitLab, approves its deployments on GitHub.
    pub(crate) fn start_job(&self, job: Option<Job>) {
        let (Some(job), Some(client)) = (job, self.client()) else {
            return;
        };
        self.act(move || client.start_job(&job));
    }

    /// Asks which run to start for the current branch, then starts it: a new pipeline on GitLab, a workflow that may
    /// be started by hand elsewhere.
    pub(crate) fn start_run(&self) {
        let (Some(client), Some(window)) = (self.client(), self.workspace().and_then(Workspace::window)) else {
            return;
        };
        let Some(branch) = self.read().head.branch.clone() else {
            return;
        };
        let workflows = self.read().workflows.clone();
        let pulls = model::runs_workflows(&self.read());
        if pulls && workflows.is_empty() {
            return;
        }
        let mtm = self.mtm();
        let informative = if pulls {
            tf(
                "{} startet den gewählten Workflow mit dem Stand von {} auf {}; was nur lokal liegt, läuft nicht mit.",
                &[client.forge().kind.name(), &branch, &client.forge().host],
            )
        } else {
            tf(
                "GitLab legt eine neue Pipeline für den Stand von {} auf {} an; was nur lokal liegt, läuft nicht mit.",
                &[&branch, &client.forge().host],
            )
        };
        let mut alert = Alert::new(mtm, &tf("Lauf für „{}“ starten", &[&branch]))
            .informative(&informative)
            .button(t("Starten"), Role::Plain)
            .button(t("Abbrechen"), Role::Plain);
        let popup = pulls.then(|| {
            let popup = NSPopUpButton::initWithFrame_pullsDown(
                NSPopUpButton::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(scaled(300.0), scaled(26.0))),
                false,
            );
            for workflow in &workflows {
                popup.addItemWithTitle(&ns(&workflow.name));
            }
            scale::follow(&popup);
            popup
        });
        if let Some(popup) = &popup {
            alert = alert.accessory(popup);
        }
        let id = self.id();
        alert.sheet(&window, move |response| {
            if !first(response) {
                return;
            }
            let chosen = popup
                .and_then(|p| usize::try_from(p.indexOfSelectedItem()).ok())
                .and_then(|i| workflows.get(i))
                .map(|w| w.file.clone());
            with_panel(id, |panel| {
                panel.act(move || client.start_run(&branch, chosen.as_deref()));
            });
        });
    }

    /// Opens the page for a new merge request of the current branch, or a new issue, by the list's tab.
    pub(crate) fn new_item(&self) {
        let Some(client) = self.client() else { return };
        let (tab, branch) = {
            let state = self.read();
            (state.tab, state.head.branch.clone())
        };
        match (tab, branch) {
            (Tab::Changes, Some(branch)) => self.open_url(&client.new_change_page(&branch)),
            (Tab::Issues, _) => self.open_url(&client.new_issue_page()),
            _ => {}
        }
    }

    /// Whether the window's folder has a Leitstand that takes orders: it is trusted and its factory runs (E22).
    pub(super) fn has_leitstand(&self) -> bool {
        self.workspace()
            .is_some_and(|w| w.is_trusted() && w.project_root().is_some_and(|root| host().has_leitstand(&root)))
    }

    /// Reads the issue the action came from with its text and labels, never its comments, and opens the sheet
    /// "Neuer Auftrag" filled in from it (E176).
    pub(crate) fn take_as_order(&self, sender: Option<&AnyObject>) {
        let (Some(item), Some(client)) = (self.item_for_action(sender), self.client()) else {
            return;
        };
        if !self.has_leitstand() {
            return;
        }
        let queued = self.ask(
            move || client.issue(item.number),
            |panel, result| match result {
                Some(Ok(issue)) => panel.open_order_sheet(&issue),
                Some(Err(error)) => panel.set_problem(Some(model::problem(&error))),
                None => {}
            },
        );
        if !queued {
            self.set_problem(Some(t("Die CI-Warteschlange ist voll.").to_string()));
        }
    }

    fn open_order_sheet(&self, issue: &ide_ci::Issue) {
        let Some(window) = self.workspace() else { return };
        let origin =
            ide_factory::intake::IssueOrigin::freeze(issue.url(), issue.number(), issue.author(), issue.body());
        let prefill = ide_ui_factory::model::draft::Prefill::new(issue.title(), origin);
        host().new_order_from_issue(window.id(), prefill);
    }

    /// Puts the link of the merge request or issue the action came from on the clipboard.
    pub(crate) fn copy_link(&self, sender: Option<&AnyObject>) {
        let Some(item) = self.item_for_action(sender) else {
            return;
        };
        let pasteboard = NSPasteboard::generalPasteboard();
        pasteboard.clearContents();
        pasteboard.setString_forType(&ns(&item.url), constant!(NSPasteboardTypeString));
    }

    /// Asks, then cancels `run`.
    pub(crate) fn cancel(&self, run: Option<Run>) {
        let (Some(run), Some(client), Some(window)) =
            (run, self.client(), self.workspace().and_then(Workspace::window))
        else {
            return;
        };
        let id = self.id();
        let message = tf("„{} #{}“ abbrechen?", &[&run.name, &run.number.to_string()]);
        Alert::new(self.mtm(), &message)
            .informative(t(
                "Laufende Jobs werden gestoppt; neu starten lässt sich der Lauf danach.",
            ))
            .button(t("Lauf abbrechen"), Role::Plain)
            .button(t("Weiterlaufen lassen"), Role::Plain)
            .sheet(&window, move |response| {
                if first(response) {
                    with_panel(id, |panel| panel.act(move || client.cancel(&run)));
                }
            });
    }

    /// Runs `call` against the service, then reads again.
    fn act(&self, call: impl FnOnce() -> ide_ci::Result<()> + Send + 'static) {
        {
            let mut state = self.state();
            if state.busy {
                return;
            }
            state.busy = true;
        }
        self.show();
        let queued = self.ask(call, |panel, result| {
            panel.state().busy = false;
            if let Some(Err(error)) = result {
                panel.set_problem(Some(model::problem(&error)));
            }
            panel.refresh(true);
        });
        if !queued {
            self.state().busy = false;
        }
    }

    pub(crate) fn open_log(&self, job: Option<Job>) {
        let (Some(job), Some(client), Some(window)) = (job, self.client(), self.workspace()) else {
            return;
        };
        let run = self
            .find_run(job.run)
            .map(|r| format!("{} #{}", r.name, r.number))
            .unwrap_or_default();
        logs::show(&host().state(), window, self.root(), client, job, run);
    }

    /// Reads the log of the failed `job` and puts its failing part into a new AI tab's composer (I8).
    pub(crate) fn send_to_agent(&self, job: Option<Job>) {
        let (Some(job), Some(client)) = (job, self.client()) else {
            return;
        };
        let run = self
            .find_run(job.run)
            .map(|r| format!("{} #{}", r.name, r.number))
            .unwrap_or_default();
        self.ask(
            move || {
                client.log(&job).map(|raw| {
                    let excerpt = ide_ci::log::excerpt(&ide_ci::log::lines(&raw), EXCERPT_LINES);
                    (job, client.forge().to_string(), excerpt)
                })
            },
            move |panel, result| match result {
                Some(Ok((job, place, excerpt))) => panel.draft_for_agent(&job, &run, &place, &excerpt),
                Some(Err(error)) => panel.set_problem(Some(model::problem(&error))),
                None => {}
            },
        );
    }

    fn draft_for_agent(&self, job: &Job, run: &str, place: &str, excerpt: &str) {
        let Some(window) = self.workspace() else { return };
        if let Some(tab) = open_agent(window) {
            tab.set_draft(&draft(&job.name, run, place));
            tab.attach_outside(ide_ui_agent::ci_log(&job.name, run, excerpt));
        }
    }

    /// Opens the page of the row the action came from, else the repository's.
    pub(crate) fn open_web(&self, sender: Option<&AnyObject>) {
        if let Some(item) = self.item_for_action(sender) {
            return self.open_url(&item.url);
        }
        let url = match (self.job_for(sender), self.run_for(sender, ide_ci::State::Neutral)) {
            (Some(job), _) if !job.url.is_empty() => job.url,
            (_, Some(run)) if sender.is_some_and(|s| s.downcast_ref::<objc2_app_kit::NSMenuItem>().is_some()) => {
                run.url
            }
            _ => match &self.read().forge {
                Some(forge) => forge.page(),
                None => return,
            },
        };
        self.open_url(&url);
    }

    /// Asks for a token of the host, checks it with the service and keeps it in the keychain.
    pub(crate) fn sign_in(&self) {
        let (Some(forge), Some(window)) = (self.read().forge.clone(), self.workspace().and_then(Workspace::window))
        else {
            return;
        };
        let mtm = self.mtm();
        let informative = match forge.kind {
            ide_ci::Kind::GitHub => tf(
                "Ein Personal Access Token mit Lesezugriff auf Actions, zum Neustarten und Abbrechen mit Schreibzugriff. Die App schickt ihn nur an {} und behält ihn im Schlüsselbund.",
                &[&forge.host],
            ),
            ide_ci::Kind::GitLab => tf(
                "Ein Personal Access Token mit dem Bereich read_api, zum Neustarten und Abbrechen api. Die App schickt ihn nur an {} und behält ihn im Schlüsselbund.",
                &[&forge.host],
            ),
            ide_ci::Kind::Forgejo | ide_ci::Kind::Gitea => tf(
                "Ein Personal Access Token mit den Bereichen read:user, read:repository und read:issue, zum Neustarten, Abbrechen und Veröffentlichen write:repository und write:issue. Die App schickt ihn nur an {} und behält ihn im Schlüsselbund.",
                &[&forge.host],
            ),
        };
        let mut alert = Alert::new(mtm, &tf("Token für {}", &[&forge.host]))
            .informative(&informative)
            .button(t("Speichern"), Role::Plain)
            .button(t("Abbrechen"), Role::Plain);
        if availability(&forge).is_ok() {
            alert = alert.button(t("Im Browser anmelden"), Role::Plain);
        }
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(scaled(300.0), scaled(24.0)));
        let field = NSSecureTextField::initWithFrame(NSSecureTextField::alloc(mtm), frame);
        field.setPlaceholderString(Some(&ns(t("Token"))));
        let accessory = NSStackView::new(mtm);
        accessory.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        accessory.addArrangedSubview(&field);
        scale::follow(&accessory);
        accessory.setFrame(frame);
        let alert = alert.accessory(&accessory).focus(&field);
        let id = self.id();
        let typed: objc2::rc::Retained<NSTextField> = field.into_super();
        alert.sheet(&window, move |response| {
            let token = typed.stringValue().to_string().trim().to_string();
            if first(response) && !token.is_empty() {
                with_panel(id, |panel| panel.check_and_save(forge, token));
            } else if response == NSAlertThirdButtonReturn {
                with_panel(id, CiPanel::browser_login);
            }
        });
    }

    /// Keeps `token` once the service took it.
    fn check_and_save(&self, forge: ide_ci::Forge, token: String) {
        self.ask(
            move || {
                let client = Client::new(forge.clone(), Some(token.clone()), work::network());
                let account = client.account()?;
                let auth = work::auth().ok_or(ide_ci::Error::Network("no environment".into()))?;
                auth.save(&forge, &account, &token)
                    .map_err(|e| ide_ci::Error::Network(e.to_string()))
            },
            |panel, result| {
                match result {
                    Some(Ok(())) => panel.set_problem(None),
                    Some(Err(error)) => panel.set_problem(Some(model::problem(&error))),
                    None => {}
                }
                panel.start_over();
            },
        );
    }

    pub(super) fn open_url(&self, url: &str) {
        open_url(self.workspace(), url);
    }

    pub(crate) fn open_settings(&self) {
        host().show_settings(self.mtm());
    }

    /// Forgets the app's own token of the host; those of `gh`, `glab` and the environment stay.
    pub(crate) fn sign_out(&self) {
        let Some(forge) = self.read().forge.clone() else { return };
        self.ask(
            move || work::auth().map(|auth| auth.forget(&forge)),
            |panel, _| panel.start_over(),
        );
    }
}

impl LogTab {
    pub(crate) fn send_to_agent(&self) {
        let job = self.ivars().job.borrow().clone();
        let panel = Workspace::open(self.ivars().window).and_then(|window| host().state().panels.of(window));
        if let Some(panel) = panel {
            panel.send_to_agent(Some(job));
        }
    }

    pub(crate) fn open_web(&self) {
        let url = self.ivars().job.borrow().url.clone();
        open_url(Workspace::open(self.ivars().window), &url);
    }
}

/// Opens a web page in a browser tab of `window`; other addresses, or no window, go to macOS.
pub fn open_url(window: Option<Workspace>, url: &str) {
    let lower = url.to_ascii_lowercase();
    if let Some(window) = window.filter(|_| lower.starts_with("https://") || lower.starts_with("http://")) {
        return host().open_tab(window.id(), url);
    }
    if let Some(url) = NSURL::URLWithString(&ns(url)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// The composer text for an agent: what failed; the log excerpt goes along as outside text (E22).
pub fn draft(job: &str, run: &str, place: &str) -> String {
    tf(
        "Der CI-Job „{}“ von „{}“ ({}) ist fehlgeschlagen. Finde die Ursache und schlag eine Korrektur vor; der Log-Ausschnitt hängt an.",
        &[job, run, place],
    )
}

/// A new AI tab in `window`; the self-test's plays recordings instead of starting `claude`.
pub fn open_agent(window: Workspace) -> Option<Rc<ide_ui_agent::AgentTab>> {
    #[cfg(feature = "selftest")]
    if std::env::var_os("IDE_SELFTEST").is_some() {
        return ide_ui_agent::probe::open_replay(&window);
    }
    ide_ui_agent::open_tab(&window, None)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_draft_for_an_agent_names_job_run_and_place() {
        let draft = super::draft("test", "CI", "main @ abc1234");
        assert!(
            draft.starts_with("Der CI-Job „test“ von „CI“ (main @ abc1234)"),
            "{draft}"
        );
    }
}
