//! What a client does with a server, step by step. Where something is missing on either side, the steps that need it
//! fail alone, each with the word that the server does not know or offer it, and every other step still passes.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ide_companion::Report;
use ide_companion::wire::{PhoneCall, WindowCall};
use ide_server::{AskError, Client, SessionOutcome, TabChange, TabOpening};
use ide_wire::capability::{self, CLOUD, ORDERS, PHONE, WINDOW};
use ide_wire::{Call, ClientKind, Content, Earlier, Endpoint, NewWorkspace, Reply, TabEntry, refusal};

use crate::relay::{self, Lacks};
use crate::{Done, WAIT, doing, orders, passed, raw, session, terminal};

/// Why a step did not go as it should.
#[derive(Debug)]
pub(crate) enum Failed {
    /// The server does not know or offer what the step needs.
    Unknown(String),
    Other(String),
}

pub(crate) type Step<T = ()> = Result<T, Failed>;

impl From<String> for Failed {
    fn from(why: String) -> Failed {
        Failed::Other(why)
    }
}

impl From<&str> for Failed {
    fn from(why: &str) -> Failed {
        Failed::Other(why.to_owned())
    }
}

impl From<AskError> for Failed {
    fn from(error: AskError) -> Failed {
        match error {
            AskError::Unsupported(why) => Failed::Unknown(why.to_string()),
            error => Failed::Other(error.to_string()),
        }
    }
}

/// The answer of a call under a client's id.
pub(crate) fn settled<T: std::fmt::Debug>(outcome: SessionOutcome<T>) -> Step<T> {
    match outcome {
        SessionOutcome::Answered(answer) => Ok(answer),
        SessionOutcome::Unsupported(why) => Err(Failed::Unknown(why.to_string())),
        other => Err(Failed::Other(format!("{other:?}"))),
    }
}

/// The events a client heard, each by its method with the revision it told.
type Heard = Arc<Mutex<Vec<(String, Option<u64>)>>>;

pub(crate) struct Script {
    pub(crate) client: Client,
    pub(crate) endpoint: Endpoint,
    /// The folder of the workspace.
    pub(crate) folder: PathBuf,
    lacks: Lacks,
    /// Whether the server may know less than this client.
    is_older: bool,
    heard: Heard,
}

/// Runs every step against the server at `endpoint`, which may be older than this client, with files of its own in `dir`.
pub(crate) fn run(endpoint: &Endpoint, dir: &Path, lacks: &Lacks, is_older: bool) -> Done {
    let (endpoint, notes) = relay::start(endpoint, dir, lacks)?;
    let folder = dir.join("project");
    std::fs::create_dir_all(&folder).map_err(doing("the workspace's folder"))?;
    let folder = folder.canonicalize().map_err(doing("the workspace's folder"))?;
    let (client, heard) = connect(&endpoint)?;
    let mut script = Script {
        client,
        endpoint,
        folder,
        lacks: lacks.clone(),
        is_older,
        heard,
    };
    script.greeted()?;
    let workspace = script.workspace()?;
    let tab = script.tab(workspace.as_deref())?;
    if let Some(id) = script.step("opens a terminal once", terminal::open(&script))? {
        script.step(
            "hears again which terminal it opened",
            terminal::heard_again(&script, id),
        )?;
        script.step("a terminal with bytes both ways", terminal::run(&script, id))?;
    }
    script.step("the terminals' list", terminals(&script))?;
    let answered = session::run(&script, workspace.is_some())?;
    script.addons()?;
    script.reads()?;
    raw::refusals(&script.endpoint, &script.lacks)?;
    script.restarts(workspace.as_deref(), tab.as_deref(), answered)?;
    let seen = notes.seen();
    if !seen.crossed.is_empty() {
        return Err(format!("sent although the other side lacks it: {:?}", seen.crossed));
    }
    match lacks {
        Lacks::Nothing => (seen.asked.iter())
            .filter(|method| !raw::UNHEARD_OF.contains(&method.as_str()))
            .for_each(|method| println!("asked {method}")),
        Lacks::Method(method) if seen.refused == 0 => return Err(format!("`{method}` was never called")),
        _ => {}
    }
    Ok(())
}

fn connect(endpoint: &Endpoint) -> Done<(Client, Heard)> {
    let client = Client::connect(endpoint, ClientKind::Mac, ide_product::VERSION).map_err(|error| error.to_string())?;
    let heard = Heard::default();
    let into = Arc::clone(&heard);
    client.on_event(move |event| {
        let told = event.and_then(|event| {
            let event = serde_json::to_value(event).ok()?;
            let method = event["method"].as_str()?.to_owned();
            Some((method, event["params"]["revision"].as_u64()))
        });
        into.lock().unwrap_or_else(PoisonError::into_inner).extend(told);
    });
    Ok((client, heard))
}

/// Asks `look` until it finds something.
pub(crate) fn until<T>(what: &str, mut look: impl FnMut() -> Step<Option<T>>) -> Step<T> {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(found) = look()? {
            return Ok(found);
        }
        if Instant::now() > deadline {
            return Err(Failed::Other(format!("{what} did not come")));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// The question what became of the call of `method` sent under `once`.
pub(crate) fn after(method: &str, once: &str) -> Call {
    Call::After(Earlier {
        method: method.to_owned(),
        once: once.to_owned(),
    })
}

fn unexpected(reply: &Reply) -> Failed {
    Failed::Other(format!("an unexpected answer: {reply:?}"))
}

fn terminals(script: &Script) -> Step {
    match script.client.ask(Call::Terminals, WAIT)? {
        Reply::Terminals(_) => Ok(()),
        other => Err(unexpected(&other)),
    }
}

impl Script {
    /// Reports `step` and gives what it gave, `None` where it failed alone for what is missing.
    pub(crate) fn step<T>(&self, step: &str, done: Step<T>) -> Done<Option<T>> {
        match done {
            Ok(value) => {
                passed(step);
                Ok(Some(value))
            }
            Err(Failed::Unknown(why)) if self.explains(&why) => {
                println!("left {step}: {why}");
                Ok(None)
            }
            Err(Failed::Unknown(why) | Failed::Other(why)) => Err(format!("{step}: {why}")),
        }
    }

    /// Whether `why` names what is missing on the server.
    fn explains(&self, why: &str) -> bool {
        if self.is_older {
            return true;
        }
        match &self.lacks {
            Lacks::Server(name) => why.contains(&format!("`{name}`")),
            Lacks::Method(method) => why.contains(&format!("`{method}`")),
            Lacks::Client(_) | Lacks::Newer(_) | Lacks::Nothing => false,
        }
    }

    /// Waits for news of `method`, where both sides can.
    pub(crate) fn hears(&self, method: &str) -> Step {
        self.hears_where(method, |_| true)
    }

    /// Waits for the news of `method` that a change of the list at `revision` makes, which earlier ones do not pass for.
    fn hears_change(&self, method: &str, revision: u64) -> Step {
        self.hears_where(method, |told| told == Some(revision + 1))
    }

    fn hears_where(&self, method: &str, fits: impl Fn(Option<u64>) -> bool) -> Step {
        let subject = method.split('/').next().unwrap_or_default();
        if let Lacks::Client(name) | Lacks::Server(name) = &self.lacks
            && (name == subject || name == capability::EVENTS)
        {
            return Ok(());
        }
        until(&format!("the news {method}"), || {
            let heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
            Ok(heard
                .iter()
                .any(|(heard, told)| heard == method && fits(*told))
                .then_some(()))
        })
    }

    /// What the handshake told, and the two calls every server takes.
    fn greeted(&self) -> Done {
        let welcome = self.client.welcome();
        passed(&format!(
            "shakes hands: {} in protocol {}",
            welcome.version, welcome.protocol
        ));
        let named = ide_wire::Hello::new(ClientKind::Mac, "").capabilities;
        for (side, names) in [("client", &named), ("server", &welcome.capabilities)] {
            // The names a debug build makes up belong to nothing.
            let names: Vec<&str> = names.names().filter(|name| !name.contains('.')).collect();
            println!("{side} names {}", names.join(" "));
        }
        self.step("a sign of life", self.client.ping(WAIT).map_err(Failed::from))?;
        let status = match self.client.ask(Call::Status, WAIT) {
            Ok(Reply::Status(status)) if !self.client.can(CLOUD) || status.addons.contains_key(CLOUD) => Ok(()),
            Ok(other) => Err(unexpected(&other)),
            Err(error) => Err(error.into()),
        };
        self.step("the status", status).map(drop)
    }

    /// Makes, lists and renames a workspace; its id.
    fn workspace(&self) -> Done<Option<String>> {
        let made = || -> Step<String> {
            let new = NewWorkspace {
                folder: self.folder.clone(),
                name: None,
                make_folder: false,
                trust: true,
            };
            match self.client.ask(Call::CreateWorkspace(new), WAIT)? {
                Reply::Workspace(workspace) if workspace.trusted => Ok(workspace.id),
                other => Err(unexpected(&other)),
            }
        };
        let id = self.step("makes a workspace", made())?;
        let revision = self.step("lists the workspaces", self.listed(id.as_deref(), None))?;
        if let (Some(id), Some(revision)) = (&id, revision) {
            let renamed = self.step("renames a workspace", self.renamed(id, revision))?;
            if renamed.is_some() {
                self.step(
                    "the server tells of it",
                    self.hears_change("workspace/changed", revision),
                )?;
            }
        }
        let browsed = match self.client.ask(Call::BrowseFolders { folder: None }, WAIT) {
            Ok(Reply::Folders(_)) => Ok(()),
            Ok(other) => Err(unexpected(&other)),
            Err(error) => Err(error.into()),
        };
        self.step("the folders", browsed)?;
        Ok(id)
    }

    /// The revision of the list, which holds the workspace `id` under `name` where they are given.
    fn listed(&self, id: Option<&str>, name: Option<&str>) -> Step<u64> {
        let list = match self.client.ask(Call::Workspaces, WAIT)? {
            Reply::Workspaces(list) => list,
            other => return Err(unexpected(&other)),
        };
        let found = list
            .workspaces
            .iter()
            .find(|workspace| Some(workspace.id.as_str()) == id);
        if id.is_some() && found.is_none() {
            return Err("the workspace is not on the list".into());
        }
        if name.is_some() && found.map(|workspace| workspace.name.as_str()) != name {
            return Err(Failed::Other(format!("the workspace is {found:?}, not {name:?}")));
        }
        Ok(list.revision)
    }

    fn renamed(&self, id: &str, revision: u64) -> Step {
        let rename = |revision| {
            let (id, name) = (id.to_owned(), NAME.to_owned());
            self.client.ask(Call::RenameWorkspace { id, name, revision }, WAIT)
        };
        match rename(revision + 7) {
            Err(AskError::Refused(why)) if why.is(refusal::OUTDATED) => {}
            Err(error) => return Err(error.into()),
            Ok(other) => return Err(unexpected(&other)),
        }
        match rename(revision)? {
            Reply::Done => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    /// Opens, lists and renames a terminal's tab in the workspace; its id.
    fn tab(&self, workspace: Option<&str>) -> Done<Option<String>> {
        let Some(workspace) = workspace else {
            return Ok(None);
        };
        let opening = TabOpening::Terminal { spec: None };
        let opened = settled((self.client).open_tab("tab-1", workspace, opening, Some("one"), None, WAIT));
        let tab = match self.step("opens a tab", opened)? {
            Some(tab) => {
                self.step("hears again which tab it opened", self.tab_after(&tab))?;
                Some(tab.id)
            }
            None => None,
        };
        let revision = self.step("lists the tabs", self.tab_listed(workspace, tab.as_deref()))?;
        if let (Some(tab), Some(revision)) = (&tab, revision) {
            let renamed = match self.client.rename_tab(tab, "two", revision, WAIT) {
                Ok(TabChange::Done) => Ok(()),
                // The tab's terminal may have changed the list meanwhile.
                Ok(other) => Err(Failed::Other(format!("{other:?}"))),
                Err(error) => Err(error.into()),
            };
            if self.step("renames a tab", renamed)?.is_some() {
                self.step("the server tells of it", self.hears_change("tab/changed", revision))?;
            }
        }
        Ok(tab)
    }

    /// Asks what became of the call that opened `tab`.
    fn tab_after(&self, tab: &TabEntry) -> Step {
        match self.client.ask(after("tab/open", "tab-1"), WAIT)? {
            Reply::Tab(again) if again.id == tab.id => Ok(()),
            other => Err(unexpected(&other)),
        }
    }

    fn tab_listed(&self, workspace: &str, tab: Option<&str>) -> Step<u64> {
        let lists = self.client.tabs(Some(workspace), WAIT)?;
        let list = lists.first().ok_or("no list of tabs")?;
        if tab.is_some_and(|tab| list.tabs.iter().all(|listed| listed.id != tab)) {
            return Err("the tab is not on the list".into());
        }
        Ok(list.revision)
    }

    fn addons(&self) -> Done {
        let attach = ide_leitstand::wire::Call::Attach(self.folder.clone());
        let asked = match self.client.addon(ORDERS, &attach, WAIT) {
            Ok(Some(answer)) if answer.read::<String>().is_ok_and(|heard| heard == orders::HEARD) => Ok(()),
            Ok(other) => Err(Failed::Other(format!("the factory says {other:?}"))),
            Err(error) => Err(error.into()),
        };
        self.step("a call of the orders", asked)?;
        // Only a client that names its windows may report them.
        if self.lacks != Lacks::Client(WINDOW.to_owned()) {
            let report = WindowCall::Report(Report::default());
            let told = self.client.addon(WINDOW, &report, WAIT).map_err(Failed::from);
            self.step("a report of the windows", told)?;
        }
        let bridge = self.client.addon(PHONE, &PhoneCall::Bridge, WAIT);
        self.step("the state of the phone's cloud", bridge.map_err(Failed::from))
            .map(drop)
    }

    fn reads(&self) -> Done {
        let devices = match self.client.ask(Call::Devices, WAIT) {
            Ok(Reply::Devices(devices)) if devices.devices.is_empty() => Ok(()),
            Ok(other) => Err(unexpected(&other)),
            Err(error) => Err(error.into()),
        };
        self.step("the paired devices", devices)?;
        let network = match self.client.ask(Call::Network, WAIT) {
            Ok(Reply::Network(_)) => Ok(()),
            Ok(other) => Err(unexpected(&other)),
            Err(error) => Err(error.into()),
        };
        self.step("the network's state", network)?;
        let stranger = self.client.addon("org.example.holograms", &Content::of("x").ok(), WAIT);
        match stranger {
            Err(AskError::Unsupported(_)) => {
                passed("asks no server for an add-on it does not offer");
                Ok(())
            }
            other => Err(format!("an add-on nobody offers: {other:?}")),
        }
    }

    /// Has the server restart and finds everything it keeps on a new connection.
    fn restarts(&mut self, workspace: Option<&str>, tab: Option<&str>, answered: Option<session::Answer>) -> Done {
        let before = self.client.welcome().instance.clone();
        let asked = match self.client.ask(Call::Restart { if_idle: false }, WAIT) {
            Ok(Reply::Done) => Ok(()),
            Ok(other) => Err(unexpected(&other)),
            Err(error) => Err(error.into()),
        };
        if self.step("restarts the server", asked)?.is_none() {
            return Ok(());
        }
        let found = until("the new server", || {
            Ok(connect(&self.endpoint)
                .ok()
                .filter(|(client, _)| client.welcome().instance != before))
        });
        let Some((client, heard)) = self.step("connects again", found)? else {
            return Ok(());
        };
        (self.client, self.heard) = (client, heard);
        let name = workspace.filter(|_| !self.misses("workspace/rename")).map(|_| NAME);
        self.step("finds the workspace again", self.listed(workspace, name))?;
        if let Some(workspace) = workspace {
            self.step("finds the tab again", self.tab_listed(workspace, tab))?;
        }
        if let Some(answer) = answered {
            let again = session::again(self, &answer);
            self.step("gets the phone's earlier answer again", again)?;
        }
        Ok(())
    }

    fn misses(&self, method: &str) -> bool {
        self.lacks == Lacks::Method(method.to_owned())
    }
}

/// What the script calls the workspace.
const NAME: &str = "Renamed";
