//! What an agent finds and does with the connections of its project. Whether the user has to be asked in between is the
//! server's part; what was agreed to is checked once more as it is carried out.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ide_core::LockRepairing;
use ide_net::Reaches;
use serde_json::Value;

use super::connecting::judged;
use super::{Desk, SILENCE, Secret, account};
use crate::address::split;
use crate::book::{Connection, DAY_CALLS};
use crate::mail::{self, Enclosed};
use crate::mcp::{self, Failure, Outcome, Peer};
use crate::news::{News, Since};
use crate::recipe::{Action, Class, Topic};
use crate::rights::{Automated, Marks, Permit, Role, Scope, Setting, Use};
use crate::schema::{self, Misfit};
use crate::signin::{self, NotSignedIn};
use crate::wire::{Ended, Hold, Kind, State, Used};

/// How long a list of actions counts before it is read again.
const FRESH: Duration = Duration::from_secs(600);
/// How long a search waits for a service that is slow to list its actions.
const SOON: Duration = Duration::from_secs(10);
/// How long before its end a token is renewed, in seconds.
const EARLY: i64 = 60;
/// The most actions a search brings.
const HITS: usize = 8;

/// An action an agent found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The connection by the name an agent calls it by.
    pub connection: String,
    pub action: Action,
}

/// Whose connections an agent has.
#[derive(Debug, Clone, Copy)]
pub enum Reach<'a> {
    Project(&'a Path),
    /// The central agent's: those of these ids, whatever projects they are for.
    Released(&'a [String]),
}

impl Reach<'_> {
    fn holds(self, connection: &Connection) -> bool {
        match self {
            Reach::Project(project) => connection.is_for(project),
            Reach::Released(ids) => ids.contains(&connection.id),
        }
    }
}

/// One use an agent wants, whose arguments fit.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub connection: Connection,
    pub action: Action,
    pub arguments: Value,
    pub project: PathBuf,
    pub role: Role,
    pub used: Use,
}

impl Wanted {
    /// What the user would allow for good with `scope`: for reading, every action of the connection that only reads,
    /// as the question names the connection and not the action. It holds for the project's automations as well.
    pub fn permit(&self, scope: Scope) -> Permit {
        let reads = |action: &&Action| action.class == Class::Read || self.connection.setting(action) == Setting::Reads;
        Permit {
            role: match self.role {
                Role::Automation => Role::Thread,
                role => role,
            },
            project: self.project.clone(),
            server: None,
            connection: self.connection.id.clone(),
            account: self.connection.account.clone(),
            scope,
            actions: self
                .connection
                .actions
                .iter()
                .filter(reads)
                .map(Action::print)
                .collect(),
            automation: None,
        }
    }

    /// What this use alone needs.
    pub fn need(&self, scope: Scope) -> Permit {
        Permit {
            actions: vec![self.action.print()],
            ..self.permit(scope)
        }
    }

    /// What the user would allow `automation` alone for good: this action, whatever it is called with.
    pub fn permit_automation(&self, automation: &Automated) -> Permit {
        Permit {
            role: Role::Automation,
            automation: Some(automation.clone()),
            ..self.need(Scope::Target(self.used.target.clone()))
        }
    }

    /// What the user would allow every agent of `server` for good: this action alone.
    pub fn permit_from(&self, server: &str) -> Permit {
        Permit {
            role: Role::Server,
            server: Some(server.to_owned()),
            ..self.need(Scope::Connection)
        }
    }

    /// Whether another server's agents can be allowed the action for good. Nobody knows what a service without a recipe
    /// holds, so only a public feed can do without one.
    pub fn lasts_elsewhere(&self) -> bool {
        let is_checked = self.action.judged
            && (self.connection.recipe()).is_some_and(|recipe| !matches!(recipe.topic, Topic::Mail | Topic::Other));
        self.action.is_wordless() && (is_checked || self.connection.kind == Kind::Feed)
    }

    /// The mark of who does what, as [`Desk::chosen`] gives it.
    pub fn mark(&self) -> String {
        mark_of(&self.connection, &self.action)
    }

    /// Whether it takes files besides its arguments.
    pub fn takes_files(&self) -> bool {
        self.connection.kind == Kind::Mail && self.action.name == mail::SEND
    }

    pub fn marks(&self) -> Marks {
        Marks {
            private: self.action.private,
            foreign: self.action.foreign,
        }
    }
}

/// Which limit of calls to services that charge for each is used up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// That of one run of an automation, with how many calls it has.
    Run(usize),
    /// That of a connection within 24 hours.
    Day,
}

/// Why nothing came of a use, in English as the agent reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotUsed {
    /// There is no such connection or action here.
    Missing(String),
    /// The arguments are not what the action takes.
    Arguments(Misfit),
    /// The connection or the action is not what it was when the user was asked.
    Changed,
    /// The user has to sign in anew.
    SignIn,
    /// Nothing was sent, as every call costs and no more of them are allowed now.
    Spent(Limit),
    /// Nothing reached the service.
    NotReached(String),
    /// It was sent, and nobody knows what became of it.
    Unclear(String),
    /// The service said no, in its own words.
    Refused(String),
    /// It is blocked or pauses for want of a fresh block list.
    Held(Hold),
}

impl From<Hold> for NotUsed {
    fn from(hold: Hold) -> NotUsed {
        NotUsed::Held(hold)
    }
}

impl fmt::Display for NotUsed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotUsed::Missing(why) => f.write_str(why),
            NotUsed::Arguments(why) => why.fmt(f),
            NotUsed::Changed => f.write_str(
                "The connection or this action changed while the user was asked. Look it up again before you repeat it.",
            ),
            NotUsed::SignIn => {
                f.write_str("The user has to sign in at this service again, in the settings under Connectors.")
            }
            NotUsed::Spent(Limit::Run(most)) => write!(
                f,
                "Nothing was sent: this service charges for every call, and the {most} such calls one run may make are \
                 used up. Do not try again; finish with what you have and say what is missing."
            ),
            NotUsed::Spent(Limit::Day) => write!(
                f,
                "Nothing was sent: this service charges for every call, and the {DAY_CALLS} calls allowed within 24 \
                 hours are used up. Do not try again now; tell the user."
            ),
            NotUsed::NotReached(why) => write!(f, "The service was not reached, so nothing happened: {why}"),
            NotUsed::Unclear(why) => write!(
                f,
                "It was sent, but nobody knows whether it was carried out: {why}. Do not repeat it; see first what \
                 became of it, or ask the user."
            ),
            NotUsed::Refused(why) => write!(f, "The service refused: {why}"),
            NotUsed::Held(hold) => f.write_str(&hold.told()),
        }
    }
}

impl Desk {
    /// The actions an agent in `project` may use that fit `query` best; those of `connection` alone where it names one.
    pub fn search(&self, project: &Path, query: &str, connection: Option<&str>) -> Vec<Found> {
        self.search_in(Reach::Project(project), query, connection)
    }

    /// [`Self::search`] among the connections of `reach`.
    pub fn search_in(&self, reach: Reach<'_>, query: &str, connection: Option<&str>) -> Vec<Found> {
        let mut here = self.connections_in(reach);
        here.retain(|found| connection.is_none_or(|wanted| is_called(found, wanted)));
        self.refresh(&here);
        let query = query.to_lowercase();
        let words: Vec<&str> = (query.split(|letter: char| !letter.is_alphanumeric()))
            .filter(|word| word.chars().count() > 1)
            .collect();
        let mut found = Vec::new();
        for connection in self.connections_in(reach) {
            if !here.iter().any(|kept| kept.id == connection.id) {
                continue;
            }
            for action in &connection.actions {
                let rank = rank(&connection, action, &words);
                if connection.setting(action) != Setting::Off && (rank > 0 || words.is_empty()) {
                    let action = action.clone();
                    found.push((rank, connection.name.clone(), action));
                }
            }
        }
        found.sort_by_key(|(rank, ..)| std::cmp::Reverse(*rank));
        let found = found.into_iter().take(HITS);
        found
            .map(|(_, connection, action)| Found { connection, action })
            .collect()
    }

    fn connections_in(&self, reach: Reach<'_>) -> Vec<Connection> {
        let book = self.book();
        let of = book.all().iter().filter(|connection| reach.holds(connection));
        of.cloned().collect()
    }

    /// The marks of `uses`, each a connection's id and an action, as an automation of `project` has them now; what the
    /// user agreed to holds only while they stay the same.
    pub fn chosen<'a>(
        &self,
        project: &Path,
        uses: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Result<Vec<String>, NotUsed> {
        self.chosen_in(Reach::Project(project), uses)
    }

    /// [`Self::chosen`] among the connections of `reach`.
    pub fn chosen_in<'a>(
        &self,
        reach: Reach<'_>,
        uses: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Result<Vec<String>, NotUsed> {
        let uses: Vec<_> = uses.collect();
        let mut here = self.connections_in(reach);
        here.retain(|found| uses.iter().any(|(id, _)| *id == found.id));
        self.refresh(&here);
        self.known_in(reach, uses.into_iter())
    }

    /// The same marks as they are known now, without asking a service.
    pub fn known<'a>(
        &self,
        project: &Path,
        uses: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Result<Vec<String>, NotUsed> {
        self.known_in(Reach::Project(project), uses)
    }

    fn known_in<'a>(
        &self,
        reach: Reach<'_>,
        uses: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Result<Vec<String>, NotUsed> {
        let mark = |(id, name): (&str, &str)| {
            let connection = self.get(id).filter(|found| reach.holds(found));
            let connection =
                connection.ok_or_else(|| NotUsed::Missing("A chosen service is no longer connected.".into()))?;
            let missing = || NotUsed::Missing(format!("{} has no action `{name}`.", connection.name));
            let action = connection.actions.iter().find(|action| action.name == name);
            Ok(mark_of(&connection, action.ok_or_else(missing)?))
        };
        uses.map(mark).collect()
    }

    /// Prepares the use of `action`, checking first that it is there and takes `arguments`.
    pub fn want(
        &self,
        (role, project, context): (Role, &Path, Marks),
        named: (&str, &str),
        arguments: Value,
    ) -> Result<Wanted, NotUsed> {
        self.want_in((role, project, context), Reach::Project(project), named, arguments)
    }

    /// [`Self::want`] among the connections of `reach`; `project` is what the log of uses names then.
    pub fn want_in(
        &self,
        (role, project, context): (Role, &Path, Marks),
        reach: Reach<'_>,
        (connection, action): (&str, &str),
        arguments: Value,
    ) -> Result<Wanted, NotUsed> {
        let mut here = self.connections_in(reach);
        let names: Vec<String> = here.iter().map(|connection| connection.name.clone()).collect();
        here.retain(|found| is_called(found, connection));
        let one = match here.len() {
            1 => here.remove(0),
            0 if names.is_empty() => return Err(NotUsed::Missing("No service is connected here.".into())),
            0 => {
                let why = format!(
                    "There is no connection `{connection}`. There are: {}.",
                    names.join(", ")
                );
                return Err(NotUsed::Missing(why));
            }
            _ => {
                let why = format!("Several connections are called `{connection}`; the user has to rename one.");
                return Err(NotUsed::Missing(why));
            }
        };
        self.refresh(std::slice::from_ref(&one));
        let connection = self.get(&one.id).ok_or(NotUsed::Changed)?;
        self.blocks.check(&connection, false)?;
        let missing = || NotUsed::Missing(format!("{} has no action `{action}`.", connection.name));
        let action = (connection.actions.iter()).find(|found| found.name == action);
        let action = action.cloned().ok_or_else(missing)?;
        self.blocks.check(&connection, writes(&connection, &action))?;
        schema::check(&action.schema, &arguments).map_err(NotUsed::Arguments)?;
        let recipients = mail::recipients(&connection, &action, &arguments);
        let own = || split(&connection.address).map_or_else(|| connection.address.clone(), |(origin, _)| origin);
        let used = Use {
            class: action.class,
            reach: action.reach(&arguments),
            target: action.target(&arguments).or(recipients).unwrap_or_else(own),
            setting: connection.setting(&action),
            context,
        };
        Ok(Wanted {
            action,
            arguments,
            project: project.to_owned(),
            role,
            used,
            connection,
        })
    }

    /// Carries `wanted` out for the agent that is called `by`, unless something of it changed since.
    pub fn carry_out(&self, wanted: &Wanted, by: &str) -> Result<Outcome, NotUsed> {
        self.carry_out_with(wanted, &[], by)
    }

    /// [`Self::carry_out`] with files besides the arguments, which only a mail takes.
    pub fn carry_out_with(&self, wanted: &Wanted, files: &[Enclosed], by: &str) -> Result<Outcome, NotUsed> {
        let reads = wanted.used.class == Class::Read;
        let ended = |outcome: &Result<Outcome, NotUsed>| {
            Some(match outcome {
                Ok(outcome) if !outcome.failed => Ended::Done,
                Err(NotUsed::Unclear(_)) => Ended::Unclear,
                _ => Ended::Failed,
            })
        };
        let call = |peer: &dyn Peer, tool: &mcp::Listed| peer.call_with(tool, &wanted.arguments, files);
        self.at_peer((wanted, by), reads, &call, &ended)
    }

    /// What may be new at the source `wanted` stands for, which was read as far as `since`. The log of uses leaves
    /// out the looks that found nothing.
    pub fn news(&self, wanted: &Wanted, by: &str, since: Option<&Since>) -> Result<News, NotUsed> {
        let trigger = wanted.action.trigger.as_ref();
        let trigger = trigger.filter(|_| wanted.used.class == Class::Read);
        let trigger = trigger.ok_or_else(|| NotUsed::Refused("this action does not tell what is new".into()))?;
        let charges = self.charges(&wanted.connection);
        let ended = |news: &Result<News, NotUsed>| match news {
            Ok(News::After { entries, .. }) if !entries.is_empty() => Some(Ended::Done),
            Ok(_) => charges.then_some(Ended::Done),
            Err(_) => Some(Ended::Failed),
        };
        let look = |peer: &dyn Peer, tool: &mcp::Listed| peer.news((tool, trigger), &wanted.arguments, since);
        self.at_peer((wanted, by), true, &look, &ended)
    }

    /// Has `work` ask the service of `wanted` for the agent that is called `by`, unless something of it changed since,
    /// and keeps how it `ended` in the log of uses, if at all.
    fn at_peer<T>(
        &self,
        (wanted, by): (&Wanted, &str),
        reads: bool,
        work: &dyn Fn(&dyn Peer, &mcp::Listed) -> Result<T, Failure>,
        ended: &dyn Fn(&Result<T, NotUsed>) -> Option<Ended>,
    ) -> Result<T, NotUsed> {
        let id = &wanted.connection.id;
        let connection = self.get(id).ok_or(NotUsed::Changed)?;
        let now = connection
            .actions
            .iter()
            .find(|action| action.name == wanted.action.name);
        let same = connection.account == wanted.connection.account
            && connection.address == wanted.connection.address
            // Whoever acts for the central agent looks itself whether the user still releases the connection.
            && (wanted.role == Role::Central || connection.is_for(&wanted.project))
            && connection.setting(&wanted.action) == wanted.used.setting
            && now.is_some_and(|action| action.print() == wanted.action.print());
        if !same {
            return Err(NotUsed::Changed);
        }
        self.blocks.check(&connection, writes(&connection, &wanted.action))?;
        let used = used(wanted, by);
        if self.charges(&connection) {
            // Counted before it is sent, so that neither calls at the same time nor an end of the server hide it.
            let counted = self.book().count(id, used.clone());
            let uncounted = |error| NotUsed::NotReached(format!("its calls could not be counted: {error}"));
            if !counted.map_err(uncounted)? {
                return Err(NotUsed::Spent(Limit::Day));
            }
        }
        let tool = mcp::Listed {
            name: wanted.action.name.clone(),
            title: None,
            description: String::new(),
            schema: wanted.action.schema.clone(),
            says_it_reads: false,
        };
        let needs_no_greeting = matches!(connection.kind, Kind::Web | Kind::Mail | Kind::Feed | Kind::Database);
        let outcome = self.send(&connection, SILENCE, reads, &|peer: &dyn Peer| {
            // A failure to agree on how to speak leaves no doubt: nothing was asked for yet.
            let ready = if needs_no_greeting { Ok(()) } else { peer.ready() };
            ready.map_err(|failure| match failure {
                Failure::Unclear(why) => Failure::NotSent(why),
                other => other,
            })?;
            work(peer, &tool)
        });
        if let Some(ended) = ended(&outcome) {
            self.note(&connection, used, ended);
        }
        outcome
    }

    /// Notes that the user did not allow `wanted` for the agent that is called `by`.
    pub fn decline(&self, wanted: &Wanted, by: &str) {
        let id = &wanted.connection.id;
        let declined = Used {
            ended: Ended::Declined,
            ..used(wanted, by)
        };
        if self.get(id).is_some()
            && let Err(error) = self.book().note(id, declined)
        {
            ide_core::diag::report("noting the use of a connector", error);
        }
    }

    /// Keeps how the use `used` of `connection` ended.
    fn note(&self, connection: &Connection, used: Used, ended: Ended) {
        let noted = if self.charges(connection) {
            self.book().settle(&connection.id, &used, ended)
        } else {
            self.book().note(&connection.id, Used { ended, ..used })
        };
        if let Err(error) = noted {
            ide_core::diag::report("noting the use of a connector", error);
        }
    }

    pub(super) fn read_now(&self, id: &str) {
        self.read_at().insert(id.to_owned(), Instant::now());
    }

    fn read_at(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, Instant>> {
        self.read.lock_repairing("when connectors were read", |_| {})
    }

    /// Reads the actions of `connections` again where that was a while ago, all at once. One that does not answer keeps
    /// the actions it had.
    fn refresh(&self, connections: &[Connection]) {
        let is_old = |connection: &&Connection| {
            let read = self.read_at().get(&connection.id).copied();
            connection.state != State::SignIn && read.is_none_or(|read| read.elapsed() >= FRESH)
        };
        let old: Vec<&Connection> = connections.iter().filter(is_old).collect();
        std::thread::scope(|scope| {
            for connection in old {
                scope.spawn(|| self.refresh_one(connection));
            }
        });
    }

    fn refresh_one(&self, connection: &Connection) {
        let Ok(tools) = self.send(connection, SOON, true, &|peer: &dyn Peer| peer.tools()) else {
            return;
        };
        let actions = judged(connection, tools);
        let read = self.edit(&connection.id, |kept| {
            if kept.account == connection.account {
                kept.actions = actions;
            }
        });
        if read.is_ok() {
            self.read_now(&connection.id);
        }
    }

    /// Has `work` ask the service, with a token renewed where it is about to end or is refused. Only what reads is
    /// asked a second time after a failure.
    fn send<T>(
        &self,
        connection: &Connection,
        silence: Duration,
        reads: bool,
        work: &dyn Fn(&dyn Peer) -> Result<T, Failure>,
    ) -> Result<T, NotUsed> {
        // Here for what reads without a use, such as the list of actions.
        self.blocks.check(connection, false)?;
        // A repeated call may be charged twice.
        let (mut refused, mut may_repeat) = (None, reads && !self.charges(connection));
        loop {
            let secret = self.current(connection, refused.as_deref())?;
            let failure = match self.ask(connection, secret.as_ref(), silence, work) {
                Ok(done) => {
                    self.became(connection, State::Connected);
                    return Ok(done);
                }
                Err(failure) => failure,
            };
            match failure {
                // The service did nothing with a request it did not let in.
                Failure::SignIn(_) => {
                    let token = secret.and_then(|secret| secret.grant).map(|grant| grant.token);
                    if refused.is_some() || token.is_none() {
                        self.became(connection, State::SignIn);
                        return Err(NotUsed::SignIn);
                    }
                    refused = token;
                }
                Failure::NotSent(_) | Failure::Unclear(_) if may_repeat => may_repeat = false,
                Failure::NotSent(why) => {
                    self.became(connection, State::Trouble(why.clone()));
                    return Err(NotUsed::NotReached(why));
                }
                Failure::Unclear(why) | Failure::Malformed(why) if reads => return Err(NotUsed::NotReached(why)),
                Failure::Unclear(why) | Failure::Malformed(why) => return Err(NotUsed::Unclear(why)),
                Failure::Refused(why) => return Err(NotUsed::Refused(why)),
                Failure::TooMighty(roles) => {
                    let why = format!(
                        "nothing was asked, as the user of this database may do more on its server than work with \
                         tables ({roles}); the user has to connect it with one that may not"
                    );
                    return Err(NotUsed::Refused(why));
                }
                Failure::Scope(_) => {
                    let why = "the sign-in does not reach as far as this action needs".to_owned();
                    return Err(NotUsed::Refused(why));
                }
                Failure::Busy(wait) => {
                    let wait = wait.map(|wait| format!(" for {wait} seconds")).unwrap_or_default();
                    return Err(NotUsed::Refused(format!("too many requests; wait{wait}")));
                }
            }
        }
    }

    /// The secret of `connection` as it can be sent now, whose token is not the one that was `refused`; never that of
    /// another sign-in than the one `connection` stands for.
    pub(super) fn current(&self, connection: &Connection, refused: Option<&str>) -> Result<Option<Secret>, NotUsed> {
        let id = &connection.id;
        let unread = |why: String| NotUsed::NotReached(format!("its sign-in could not be read: {why}"));
        let _turn = self.secrets.turn(&account(id));
        if self.get(id).is_none_or(|now| now.account != connection.account) {
            return Err(NotUsed::Changed);
        }
        let Some(mut secret) = self.secret(id).map_err(unread)? else {
            return if connection.sign_in == crate::recipe::SignIn::None {
                Ok(None)
            } else {
                Err(NotUsed::SignIn)
            };
        };
        let signed_out = || {
            self.became(connection, State::SignIn);
            Err(NotUsed::SignIn)
        };
        if secret.account != connection.account {
            return signed_out();
        }
        let Some(grant) = &secret.grant else {
            return Ok(Some(secret));
        };
        let now = i64::try_from(ide_core::clock::now_ms() / 1000).unwrap_or(i64::MAX);
        let ends = grant
            .expires
            .is_some_and(|expires| expires <= now.saturating_add(EARLY));
        if !ends && refused != Some(grant.token.as_str()) {
            return Ok(Some(secret));
        }
        let renewable = grant
            .refresh
            .as_ref()
            .zip(secret.client.as_ref())
            .zip(secret.target.as_ref())
            .filter(|(_, target)| connection.target.as_ref() == Some(*target));
        let Some(((refresh, client), target)) = renewable else {
            return signed_out();
        };
        let net = (self.dial)(Reaches::Public, SILENCE);
        match signin::renew(&*net, target, client, refresh) {
            Ok(renewed) => secret.grant = Some(renewed),
            Err(NotSignedIn::Network(why)) => return Err(NotUsed::NotReached(why)),
            Err(_) => return signed_out(),
        }
        if let Err(why) = self.keep(id, &secret) {
            ide_core::diag::report("keeping a renewed sign-in", why);
        }
        Ok(Some(secret))
    }
}

/// The use of `wanted` by the agent called `by`, whose end is not known yet.
fn used(wanted: &Wanted, by: &str) -> Used {
    Used {
        at: ide_core::clock::now_ms() / 1000,
        project: wanted.project.clone(),
        by: by.to_owned(),
        action: wanted.action.name.clone(),
        target: (wanted.used.class != Class::Read).then(|| wanted.used.target.clone()),
        ended: Ended::Unclear,
    }
}

/// Whether `action` does more than read, by its recipe and by what the user says of it.
fn writes(connection: &Connection, action: &Action) -> bool {
    action.class != Class::Read && connection.setting(action) != Setting::Reads
}

fn mark_of(connection: &Connection, action: &Action) -> String {
    let whole = serde_json::json!([connection.id, connection.account, connection.address, action.print()]);
    crate::recipe::mark(&whole.to_string())
}

/// Whether an agent means `connection` by `name`.
fn is_called(connection: &Connection, name: &str) -> bool {
    connection.id == name || connection.name.eq_ignore_ascii_case(name.trim())
}

/// How well `action` fits the `words` of a search; its name counts most.
fn rank(connection: &Connection, action: &Action, words: &[&str]) -> usize {
    let holds = |text: &str| {
        let text = text.to_lowercase();
        words.iter().filter(|word| text.contains(**word)).count()
    };
    4 * holds(&action.name)
        + 2 * holds(action.title.as_deref().unwrap_or_default())
        + 2 * holds(&connection.name)
        + holds(&action.description)
}
