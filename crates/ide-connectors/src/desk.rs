//! The connections of one server at work: connecting a service, what an agent finds and uses of it, and the sign-ins
//! that expire. A secret is read right before it is sent, to the address it was given for and nowhere else.

mod blocking;
mod connecting;
mod using;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ide_core::LockRepairing;
use ide_net::{Net, Outward, Reaches};
use ide_oauth::Grant;
use ide_secrets::SecretStore;
use serde::{Deserialize, Serialize};
use splat_i18n::t;

use crate::blocks::Blocks;
use crate::book::Book;
pub use crate::book::{Connection, DAY_CALLS};
use crate::feed::{self, Feed};
use crate::mail::{self, Mail};
use crate::marks::Threads;
pub use crate::mcp::program::Environment;
use crate::mcp::program::Programs;
use crate::mcp::{Challenge, Client, Failure, Peer};
use crate::recipe;
use crate::rights::{Marks, Permit, Permits, Scope};
use crate::signin::{Registered, Target};
use crate::sql::{self, Sql};
use crate::web::Web;
pub use crate::wire::Why;
use crate::wire::{
    ActionView, Call, Connected, Key, Kind, List, Listed, Mailbox, Offered, PermitServer, PermitView, Program, State,
    Step,
};
use connecting::Given;
pub use using::{Found, Limit, NotUsed, Reach, Wanted};

/// The loopback port a sign-in's browser comes back to.
pub const CALLBACK_PORT: u16 = 47823;

/// How long a service may stay silent.
const SILENCE: Duration = Duration::from_secs(120);

/// The account of the permits, which stand among the secrets so that no other program changes them.
const PERMITS: &str = "connector-permits";

/// The client that reaches a service, which may stay silent that long.
pub type Dial = Box<dyn Fn(Reaches, Duration) -> Arc<dyn Net> + Send + Sync>;

/// The same for the servers of a mailbox and of databases, which speak no HTTP.
type MailDial = Box<dyn Fn(Duration) -> Result<mail::Dial, Failure> + Send + Sync>;

pub struct Desk {
    book: Mutex<Book>,
    secrets: Arc<dyn SecretStore>,
    under_way: Mutex<Vec<connecting::UnderWay>>,
    programs: Programs,
    threads: Threads,
    pub(crate) blocks: Blocks,
    /// When the actions of a connection were read last.
    read: Mutex<HashMap<String, Instant>>,
    dial: Dial,
    mail: MailDial,
    /// Whether a connection's service charges for every call.
    charges: fn(&Connection) -> bool,
    /// Whether every program of the user can read the secrets, as in files.
    lies_open: bool,
}

/// What a client gets for a call.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Answer {
    List(List),
    Step(Step),
    Connected(Box<Connected>),
    Marks(Marks),
}

/// What is kept in secret of a connection, with what it is for.
#[derive(Clone, Serialize, Deserialize)]
struct Secret {
    /// The address it is sent to, whatever the connection's file says.
    address: String,
    #[serde(default)]
    key: Option<Key>,
    #[serde(default)]
    grant: Option<Grant>,
    #[serde(default)]
    client: Option<Registered>,
    /// The variables of a program.
    #[serde(default)]
    variables: BTreeMap<String, String>,
    /// The program they are for.
    #[serde(default)]
    program: Option<Program>,
    /// Who signed the user in, which alone may renew that and end it.
    #[serde(default)]
    target: Option<Target>,
    /// The mark of the sign-in it belongs to; none for one kept before there were such marks.
    #[serde(default)]
    account: String,
}

impl Secret {
    fn headers(&self) -> Vec<(String, String)> {
        let key = self.key.iter().map(|key| (key.header.clone(), key.value.clone()));
        let grant = self
            .grant
            .iter()
            .map(|grant| ("Authorization".to_owned(), format!("Bearer {}", grant.token)));
        key.chain(grant).collect()
    }

    /// Whether it was given for what `connection` says it is.
    fn fits(&self, connection: &Connection) -> bool {
        let goes_to = (connection.mail.as_ref()).map_or_else(|| connection.address.clone(), Mailbox::address);
        self.address == connection.address && self.address == goes_to && self.program == connection.program
    }
}

fn account(id: &str) -> String {
    format!("connector:{id}")
}

impl Desk {
    /// The connections kept in `folder`, whose secrets are in `secrets`; programs start with `environment`.
    pub fn open(folder: PathBuf, secrets: Arc<dyn SecretStore>, environment: Environment) -> std::io::Result<Desk> {
        let dial = |reaches, silence| Arc::new(Outward::new("connectors", reaches, silence)) as Arc<dyn Net>;
        Desk::with(folder, secrets, environment, Box::new(dial))
    }

    pub fn with(
        folder: PathBuf,
        secrets: Arc<dyn SecretStore>,
        environment: Environment,
        dial: Dial,
    ) -> std::io::Result<Desk> {
        Ok(Desk {
            threads: Threads::open(folder.join("threads.json"))?,
            blocks: Blocks::of_app(&folder),
            book: Mutex::new(Book::open(folder)?),
            secrets,
            under_way: Mutex::default(),
            programs: Programs::new(environment),
            read: Mutex::default(),
            dial,
            mail: Box::new(mail::Dial::new),
            charges: Connection::charges,
            lies_open: false,
        })
    }

    /// The same with secrets every program of the user can read, which the user has to agree to.
    #[must_use]
    pub fn lying_open(self) -> Desk {
        Desk {
            lies_open: true,
            ..self
        }
    }

    /// The same where every connection counts as one that charges for each call.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn charging(self) -> Desk {
        Desk {
            charges: |_| true,
            ..self
        }
    }

    /// Whether the service of `connection` charges for every call, which is then counted.
    pub fn charges(&self, connection: &Connection) -> bool {
        (self.charges)(connection)
    }

    pub fn lies_open(&self) -> bool {
        self.lies_open
    }

    /// Whether sign-ins lie open or are about to, so that no agent that reads the whole home folder may start alone.
    pub fn exposes(&self) -> bool {
        self.lies_open && (self.is_signing_in() || self.holds_secrets())
    }

    fn holds_secrets(&self) -> bool {
        let ids: Vec<String> = (self.book().all().iter()).map(|one| one.id.clone()).collect();
        // One that cannot be read is there all the same.
        ids.iter().any(|id| !matches!(self.secrets.get(&account(id)), Ok(None)))
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock_repairing("the connectors", |_| {})
    }

    /// Whose content stands in the threads of this server.
    pub fn threads(&self) -> &Threads {
        &self.threads
    }

    /// Whether any service is connected.
    pub fn is_empty(&self) -> bool {
        self.book().all().is_empty()
    }

    pub fn get(&self, id: &str) -> Option<Connection> {
        self.book().get(id).cloned()
    }

    pub fn list(&self) -> List {
        let offered = (recipe::all().iter().filter(|recipe| recipe.is_offered())).map(|recipe| Offered {
            id: recipe.id.clone(),
            name: recipe.name.clone(),
            address: recipe.address.clone(),
            topic: recipe.topic,
            sign_in: recipe.sign_in,
            cost: recipe.cost,
            checked: recipe.checked,
        });
        List {
            connections: (self.book().all().iter()).map(|one| self.blocks.listed(one)).collect(),
            offered: offered.collect(),
        }
    }

    pub fn look(&self, id: &str) -> Result<Connected, Why> {
        let connection = self.get(id).ok_or_else(gone)?;
        let uses = self.book().uses(id).map_err(|error| error.to_string())?;
        let permits = self.permits()?;
        let actions = connection.actions.iter().map(|action| ActionView {
            name: action.name.clone(),
            title: action.title.clone(),
            description: action.description.clone(),
            class: action.class,
            judged: action.judged,
            setting: connection.setting(action),
            schema: action.schema.clone(),
            foreign: action.foreign,
            trigger: action.trigger.clone(),
            wordless: action.is_wordless(),
            wordings: (action.fields.keys())
                .map(|name| (name.clone(), action.wording(name)))
                .collect(),
        });
        let named = |permit: &Permit| {
            let print = permit.actions.first()?;
            let action = connection.actions.iter().find(|action| action.print() == *print)?;
            Some(action.name.clone())
        };
        let permits = permits.of(id).map(|permit| PermitView {
            role: permit.role,
            project: permit.project.clone(),
            action: (permit.server.is_some() || permit.automation.is_some())
                .then(|| named(permit))
                .flatten(),
            automation: permit.automation.as_ref().map(|one| one.name.clone()),
            server: permit.server.as_ref().map(|id| PermitServer {
                id: id.clone(),
                name: String::new(),
            }),
            target: match &permit.scope {
                Scope::Connection => None,
                Scope::Target(target) => Some(target.clone()),
            },
        });
        Ok(Connected {
            listed: self.blocks.listed(&connection),
            actions: actions.collect(),
            permits: permits.collect(),
            uses: uses.into(),
        })
    }

    /// Carries out what a client asks, which may take as long as a service does.
    pub fn answer(&self, call: Call) -> Result<Answer, Why> {
        match call {
            Call::List {} => {}
            Call::Look { id } => return self.look(&id).map(|found| Answer::Connected(Box::new(found))),
            Call::Connect {
                service,
                name,
                projects,
                key,
                client,
                variables,
                confirmed,
            } => {
                let given = Given {
                    key,
                    client,
                    variables,
                    confirmed,
                };
                return self.connect(service, &name, projects, given).map(Answer::Step);
            }
            Call::Again {
                id,
                key,
                client,
                confirmed,
            } => return self.again(&id, (key, client), confirmed).map(Answer::Step),
            Call::Returned { state, code, issuer } => return self.returned(&state, code, issuer).map(Answer::Step),
            Call::GiveUp { state } => self.give_up(&state),
            Call::Change {
                id,
                name,
                projects,
                settings,
            } => self.edit(&id, |connection| {
                if !name.trim().is_empty() {
                    name.trim().clone_into(&mut connection.name);
                }
                connection.projects = projects;
                connection.settings = settings;
            })?,
            Call::Forget { id } => self.take_back(&id, None)?,
            Call::TakeFrom { id, server, action } => {
                let prints = action.map(|name| {
                    let connection = self.get(&id);
                    let actions = connection.iter().flat_map(|one| &one.actions);
                    actions
                        .filter(|one| one.name == name)
                        .map(recipe::Action::print)
                        .collect()
                });
                self.take_from(&server, Some(&id), prints)?;
            }
            Call::Disconnect { id } => self.disconnect(&id)?,
            Call::LiftPause { id } => {
                let connection = self.get(&id).ok_or_else(gone)?;
                self.blocks.release(&connection).map_err(|why| why.words())?;
            }
            Call::Marks { thread } => return Ok(Answer::Marks(self.threads.of(&thread))),
            Call::Follow { from, to } => {
                self.threads.follow(&from, &to);
                return Ok(Answer::Marks(self.threads.of(&to)));
            }
            Call::Unmark { thread } => {
                self.threads.lift(&thread);
                return Ok(Answer::Marks(self.threads.of(&thread)));
            }
            // The server answers these itself, as it asks the models.
            Call::Models {}
            | Call::SetModel { .. }
            | Call::RemoveModel { .. }
            | Call::CheckModel { .. }
            | Call::Agents {} => {
                return Err("this server has no models".into());
            }
        }
        Ok(Answer::List(self.list()))
    }

    fn edit(&self, id: &str, change: impl FnOnce(&mut Connection)) -> Result<(), Why> {
        let mut book = self.book();
        let mut connection = book.get(id).cloned().ok_or_else(gone)?;
        change(&mut connection);
        book.put(connection).map_err(|error| error.to_string())
    }

    /// Notes how `connection` is, unless the user signed in anew since.
    fn became(&self, connection: &Connection, state: State) {
        let mark = &connection.account;
        let differs = |kept: Connection| kept.account == *mark && kept.state != state;
        let change = |kept: &mut Connection| {
            if kept.account == *mark {
                kept.state = state.clone();
            }
        };
        if self.get(&connection.id).is_some_and(differs)
            && let Err(why) = self.edit(&connection.id, change)
        {
            ide_core::diag::report("keeping how a connector is", why);
        }
    }

    fn secret(&self, id: &str) -> Result<Option<Secret>, Why> {
        let kept = self.secrets.get(&account(id)).map_err(|error| error.to_string())?;
        // What is wrong with it is not told, as the message could quote it.
        kept.map(|kept| serde_json::from_str(&kept).map_err(|_| "the secret is damaged".to_owned()))
            .transpose()
    }

    fn keep(&self, id: &str, secret: &Secret) -> Result<(), Why> {
        let text = serde_json::to_string(secret).map_err(|error| error.to_string())?;
        self.secrets.set(&account(id), &text).map_err(|error| error.to_string())
    }

    fn permits(&self) -> Result<Permits, Why> {
        let kept = self.secrets.get(PERMITS).map_err(|error| error.to_string())?;
        // Without a readable list nothing is allowed, and the next permit starts it anew.
        let read = kept.and_then(|kept| {
            serde_json::from_str(&kept)
                .inspect_err(|error| ide_core::diag::report("reading what agents may use", error))
                .ok()
        });
        Ok(read.unwrap_or_default())
    }

    fn change_permits(&self, change: impl FnOnce(&mut Permits)) -> Result<(), Why> {
        let _turn = self.secrets.turn(PERMITS);
        let mut permits = self.permits()?;
        change(&mut permits);
        let text = serde_json::to_string(&permits).map_err(|error| error.to_string())?;
        self.secrets.set(PERMITS, &text).map_err(|error| error.to_string())
    }

    pub fn allows(&self, permit: &Permit) -> bool {
        self.permits().is_ok_and(|permits| permits.allow(permit))
    }

    /// Takes back what the automation `id` may do without a question, but for what it was allowed as it is with `mark`.
    pub fn forget_automation(&self, id: &str, mark: Option<&str>) -> Result<(), Why> {
        if !self.permits()?.has_automation(id) {
            return Ok(());
        }
        self.change_permits(|permits| permits.take_from_automation(id, mark))
    }

    pub fn allow(&self, permit: Permit) -> Result<(), Why> {
        self.change_permits(|permits| permits.give(permit))
    }

    /// Takes back what agents may do with a connection for good, in one project or all.
    pub fn take_back(&self, id: &str, project: Option<&Path>) -> Result<(), Why> {
        self.change_permits(|permits| permits.take_back(id, project))
    }

    /// Takes back what the agents of `server` may do for good, with the connection `id` or all of them.
    pub fn take_from(&self, server: &str, id: Option<&str>, actions: Option<Vec<String>>) -> Result<(), Why> {
        self.change_permits(|permits| permits.take_from(server, id, actions.as_deref()))
    }

    /// Asks the service of `connection` with what is in `secret`, which is sent to the address it was given for alone;
    /// into the user's own network only where the user typed that address.
    fn ask<T>(
        &self,
        connection: &Connection,
        secret: Option<&Secret>,
        silence: Duration,
        work: &dyn Fn(&dyn Peer) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        if secret.is_some_and(|secret| !secret.fits(connection)) {
            return Err(moved());
        }
        let headers = secret.map(Secret::headers).unwrap_or_default();
        let address = connection.address.as_str();
        let reaches = if connection.recipe.is_none() && typed_inward(address) {
            Reaches::Anywhere
        } else {
            Reaches::Public
        };
        let net = || (self.dial)(reaches, silence);
        match (&connection.kind, &connection.program) {
            (Kind::Mcp, _) => work(&Client::new(&*net(), address, headers)),
            (Kind::Web, _) => work(&Web {
                net: &*net(),
                address,
                headers,
            }),
            (Kind::Feed, _) => work(&Feed { net: &*net(), address }),
            (Kind::Program, Some(program)) => {
                if program.line() != connection.address {
                    return Err(moved());
                }
                let none = BTreeMap::new();
                let variables = secret.map_or(&none, |secret| &secret.variables);
                work(&self.programs.of(&connection.id, program, variables)?)
            }
            (Kind::Mail, _) => {
                let mailbox = connection.mail.as_ref();
                let key = secret.and_then(|secret| secret.key.as_ref());
                let (Some(mailbox), Some(key)) = (mailbox, key) else {
                    return Err(Failure::SignIn(Challenge::default()));
                };
                work(&Mail {
                    mailbox,
                    password: &key.value,
                    dial: &(self.mail)(silence)?,
                })
            }
            (Kind::Database, _) => {
                // The address is what the user connected; a file somebody changed must not name another one.
                let database = connection.database.as_ref();
                let database = database.filter(|database| database.address() == connection.address);
                let why = "its address changed since the user connected it, so it has to be connected anew";
                work(&Sql {
                    database: database.ok_or_else(|| Failure::Refused(why.into()))?,
                    password: secret
                        .and_then(|secret| secret.key.as_ref())
                        .map(|key| key.value.as_str()),
                    dial: &|| (self.mail)(silence),
                })
            }
            _ => Err(Failure::Refused("this version cannot speak with it".into())),
        }
    }

    /// The names of those an agent in `project` may use, each with what it is good for where a recipe says so. A service
    /// has no say in this, as an agent reads it before anything else.
    pub fn named(&self, project: &Path) -> Vec<(String, Option<&'static str>)> {
        let book = self.book();
        let of = book.all().iter().filter(|connection| connection.is_for(project));
        let purpose = |one: &Connection| match one.kind {
            Kind::Mail => Some(mail::PURPOSE),
            Kind::Feed => Some(feed::PURPOSE),
            Kind::Database => Some(sql::PURPOSE),
            _ => one.recipe().map(|recipe| recipe.purpose.as_str()),
        };
        of.map(|one| (one.name.clone(), purpose(one))).collect()
    }

    /// Which connections there are and for which projects, which is all that [`Self::named`] depends on.
    pub fn outline(&self) -> Vec<(String, String, Option<Vec<PathBuf>>)> {
        let book = self.book();
        let of = book.all().iter();
        of.map(|one| (one.id.clone(), one.name.clone(), one.projects.clone()))
            .collect()
    }

    /// Those an agent in `project` may use.
    pub fn of_project(&self, project: &Path) -> Vec<Listed> {
        let book = self.book();
        let of = book.all().iter().filter(|connection| connection.is_for(project));
        of.map(|one| self.blocks.listed(one)).collect()
    }
}

/// Whether the host of `address` itself says that it is in the user's own network, as a plain address, a number or a
/// name without a public ending does. One that merely resolves there is not what the user typed.
fn typed_inward(address: &str) -> bool {
    crate::address::bare_host(address).is_some_and(|host| crate::address::is_inward(&host))
}

/// Why nothing is asked of a connection that is not what the user connected.
fn moved() -> Failure {
    Failure::Refused("its address changed since the user signed in, so it has to be connected anew".into())
}

fn gone() -> Why {
    t("Diese Verbindung gibt es nicht mehr.").to_owned()
}

#[cfg(test)]
mod tests;
