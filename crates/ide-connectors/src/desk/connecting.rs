//! Connecting a service: with nothing, with a key or through the browser, and forgetting it again.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ide_core::LockRepairing;
use ide_net::Reaches;
use ide_oauth::{Returned, redirect_uri};
use splat_i18n::{t, tf};

use super::{CALLBACK_PORT, Desk, SILENCE, Secret, Why, account, gone, moved, typed_inward};
use crate::address::{host_of, is_https, split};
use crate::book::Connection;
use crate::feed;
use crate::mail;
use crate::mcp::{Challenge, Failure, Listed};
use crate::recipe::{self, Action, SignIn};
use crate::signin::{self, NotSignedIn, Pending, Registered};
use crate::sql;
use crate::web;
use crate::wire::{Key, Kind, OwnClient, Service, State, Step};

/// How long a browser may take to come back.
const PATIENCE: Duration = Duration::from_secs(900);
/// How many sign-ins wait at once, the oldest leaving first.
const MOST: usize = 20;

/// A sign-in whose browser is open.
pub(super) struct UnderWay {
    pending: Pending,
    draft: Draft,
    since: Instant,
}

#[derive(Clone)]
struct Draft {
    connection: Connection,
    /// Whether it is connected already and only signs in anew.
    is_there: bool,
}

/// What the user gave to connect a service.
pub(super) struct Given {
    pub(super) key: Option<Key>,
    pub(super) client: Option<OwnClient>,
    pub(super) variables: BTreeMap<String, String>,
    /// That they agreed to what [`Step::Confirm`] says.
    pub(super) confirmed: bool,
}

impl Desk {
    pub(super) fn is_signing_in(&self) -> bool {
        (self.under_way().iter()).any(|waiting| waiting.since.elapsed() < PATIENCE)
    }

    pub(super) fn connect(
        &self,
        service: Service,
        name: &str,
        projects: Option<Vec<PathBuf>>,
        given: Given,
    ) -> Result<Step, Why> {
        let (mut mail, mut database) = (None, None);
        let (kind, address, recipe, program) = match service {
            Service::Recipe(id) => {
                let recipe = recipe::find(&id).filter(|recipe| recipe.is_offered());
                let recipe = recipe.ok_or_else(|| t("Diesen Dienst kennt der Server nicht.").to_owned())?;
                (Kind::Mcp, recipe.address.clone(), Some(recipe), None)
            }
            Service::Address(address) => (Kind::Mcp, typed(&address)?, None, None),
            Service::Web(address) => (Kind::Web, typed(&address)?, None, None),
            Service::Feed(address) => (Kind::Feed, typed(&address)?, None, None),
            Service::Program(program) if program.command.trim().is_empty() => {
                return Err(t("Es fehlt der Befehl, der das Programm startet.").to_owned());
            }
            Service::Program(program) => (Kind::Program, program.line(), None, Some(program)),
            Service::Mail(mailbox) => {
                let mailbox = mail.insert(mailbox.checked()?);
                (Kind::Mail, mailbox.address(), None, None)
            }
            Service::Database(typed) => {
                let database = database.insert(typed.checked()?);
                (Kind::Database, database.address(), None, None)
            }
        };
        let usual = || match (&mail, &database, recipe) {
            (Some(mailbox), ..) => mailbox.sender.clone(),
            (_, Some(database), _) => database.usual_name(),
            (.., Some(recipe)) => recipe.name.clone(),
            _ if kind == Kind::Program => address.clone(),
            _ => self.free_name(host_of(&address)),
        };
        let name = Some(name.trim()).filter(|name| !name.is_empty());
        let connection = Connection {
            id: mark()?,
            name: name.map_or_else(usual, str::to_owned),
            address,
            kind,
            program,
            mail,
            database,
            recipe: recipe.map(|recipe| recipe.id.clone()),
            sign_in: SignIn::None,
            target: None,
            account: String::new(),
            projects,
            actions: Vec::new(),
            settings: BTreeMap::new(),
            state: State::Connected,
        };
        let draft = Draft {
            connection,
            is_there: false,
        };
        self.begin(draft, given)
    }

    /// `name`, numbered where a connection has it already, as an agent could mean either then.
    fn free_name(&self, name: &str) -> String {
        let book = self.book();
        let is_free = |name: &String| !book.all().iter().any(|one| one.name.eq_ignore_ascii_case(name));
        let numbered = (2..).map(|number| format!("{name} {number}"));
        let mut names = std::iter::once(name.to_owned()).chain(numbered);
        names.find(is_free).unwrap_or_else(|| name.to_owned())
    }

    pub(super) fn again(
        &self,
        id: &str,
        (key, client): (Option<Key>, Option<OwnClient>),
        confirmed: bool,
    ) -> Result<Step, Why> {
        let connection = self.get(id).ok_or_else(gone)?;
        let secret = self.secret(id)?;
        if (secret.as_ref()).is_some_and(|secret| !secret.variables.is_empty() && !secret.fits(&connection)) {
            return Err(in_words(&moved()));
        }
        let variables = secret.map(|secret| secret.variables).unwrap_or_default();
        let draft = Draft {
            connection,
            is_there: true,
        };
        let given = Given {
            key,
            client,
            variables,
            confirmed,
        };
        self.begin(draft, given)
    }

    fn begin(&self, draft: Draft, given: Given) -> Result<Step, Why> {
        (self.blocks.may_connect(&draft.connection)).map_err(|hold| hold.words())?;
        let Given {
            key,
            client,
            variables,
            confirmed,
        } = given;
        if client.as_ref().is_some_and(|client| !is_client(client)) {
            return Err(
                t("Die Client-ID oder das Client-Secret enthält Zeichen, die dort nicht vorkommen.").to_owned(),
            );
        }
        let asks_first = !confirmed && self.lies_open && !self.exposes();
        let connection = &draft.connection;
        let by_recipe = connection.recipe();
        if key.is_none() && (by_recipe.is_some_and(|recipe| recipe.sign_in == SignIn::Key)) {
            return Ok(wants_key());
        }
        let is_mail = connection.kind == Kind::Mail;
        if is_mail && key.is_none() {
            return Ok(wants_password());
        }
        let is_database = connection.kind == Kind::Database;
        let takes_password = is_mail || is_database;
        if key.is_some() && (connection.database.as_ref()).is_some_and(|database| !database.takes_password()) {
            return Err(t("Eine SQLite-Datei hat kein Passwort.").to_owned());
        }
        if takes_password && key.as_ref().is_some_and(|key| !mail::is_password(&key.value)) {
            return Err(t("Das Passwort ist leer oder enthält Zeichen, die sich nicht senden lassen.").to_owned());
        }
        if !takes_password && key.as_ref().is_some_and(|key| !is_sendable(key)) {
            return Err(t("Der Schlüssel enthält Zeichen, die sich nicht senden lassen.").to_owned());
        }
        let with_key = key.is_some();
        if asks_first && (with_key || !variables.is_empty()) {
            return Ok(Step::Confirm);
        }
        let secret = (with_key || !variables.is_empty()).then(|| Secret {
            address: connection.address.clone(),
            key,
            grant: None,
            client: None,
            variables,
            program: connection.program.clone(),
            target: None,
            account: String::new(),
        });
        match self.meet(connection, secret.as_ref()) {
            Ok(tools) => {
                let sign_in = if with_key { SignIn::Key } else { SignIn::None };
                self.settle(draft, tools, sign_in, secret)
            }
            Err(Failure::SignIn(_)) if is_mail => {
                Err(t("Der Mailserver hat den Benutzernamen oder das Passwort abgelehnt.").to_owned())
            }
            Err(Failure::SignIn(_)) if is_database && with_key => {
                Err(t("Die Datenbank hat den Benutzernamen oder das Passwort abgelehnt.").to_owned())
            }
            Err(Failure::SignIn(_)) if is_database => Ok(wants_password()),
            Err(Failure::SignIn(_)) if with_key => Err(t("Der Dienst hat den Schlüssel abgelehnt.").to_owned()),
            Err(Failure::SignIn(_)) if connection.kind == Kind::Web => Ok(wants_key()),
            Err(Failure::SignIn(_)) if asks_first => Ok(Step::Confirm),
            Err(Failure::SignIn(challenge)) => self.send_to_browser(draft, &challenge, client),
            Err(failure) => Err(in_words(&failure)),
        }
    }

    /// What the service can do, which also shows that it takes the sign-in.
    fn meet(&self, connection: &Connection, secret: Option<&Secret>) -> Result<Vec<Listed>, Failure> {
        // A program with other variables than the one that runs is another program.
        self.programs.end(&connection.id);
        let met = self.ask(connection, secret, SILENCE, &|peer| {
            peer.ready()?;
            peer.tools()
        });
        if met.is_err() {
            self.programs.end(&connection.id);
        }
        met
    }

    fn send_to_browser(&self, draft: Draft, challenge: &Challenge, own: Option<OwnClient>) -> Result<Step, Why> {
        let connection = &draft.connection;
        let recipe = connection.recipe();
        let net = (self.dial)(Reaches::Public, SILENCE);
        let scopes = recipe.map(|recipe| recipe.scopes.as_slice()).unwrap_or_default();
        let redirect = redirect_uri(CALLBACK_PORT);
        let before = self.secret(&connection.id)?.and_then(|secret| secret.client);
        let begun = signin::find(&*net, &connection.address, challenge, scopes).and_then(|target| {
            let own = own.map(|own| Registered {
                issuer: target.issuer.issuer.clone(),
                id: own.id,
                secret: own.secret,
            });
            let before = own.or(before);
            let client = signin::client(
                &*net,
                &target.issuer,
                before.as_ref(),
                Some(ide_product::CLIENT_DOCUMENT),
                &redirect,
            )?;
            Pending::new(target, client, &redirect)
        });
        let pending = match begun {
            Ok(pending) => pending,
            // One of the user's own that wants a sign-in without saying which takes a key.
            Err(NotSignedIn::Unknown(_)) if recipe.is_none() => return Ok(wants_key()),
            Err(NotSignedIn::NeedsClient) => {
                return Ok(Step::Client {
                    redirect,
                    or_key: recipe.is_none(),
                });
            }
            Err(why) => return Err(not_signed_in(&why)),
        };
        let step = Step::Browser {
            address: pending.address(),
            port: CALLBACK_PORT,
            state: pending.state().to_owned(),
        };
        let mut under_way = self.under_way();
        under_way.retain(|waiting| waiting.since.elapsed() < PATIENCE);
        let too_many = (under_way.len() + 1).saturating_sub(MOST);
        under_way.drain(..too_many);
        under_way.push(UnderWay {
            pending,
            draft,
            since: Instant::now(),
        });
        Ok(step)
    }

    fn under_way(&self) -> std::sync::MutexGuard<'_, Vec<UnderWay>> {
        self.under_way.lock_repairing("the sign-ins under way", Vec::clear)
    }

    pub(super) fn returned(&self, state: &str, code: String, issuer: Option<String>) -> Result<Step, Why> {
        let found = {
            let mut under_way = self.under_way();
            let place = under_way.iter().position(|waiting| waiting.pending.state() == state);
            place.map(|place| under_way.remove(place))
        };
        let found = found.filter(|found| found.since.elapsed() < PATIENCE);
        let UnderWay { pending, draft, .. } =
            found.ok_or_else(|| t("Diese Anmeldung ist abgelaufen. Beginne sie noch einmal.").to_owned())?;
        (self.blocks.may_connect(&draft.connection)).map_err(|hold| hold.words())?;
        let net = (self.dial)(Reaches::Public, SILENCE);
        let grant = pending
            .finish(&*net, &Returned { code, issuer })
            .map_err(|why| not_signed_in(&why))?;
        let secret = Secret {
            address: draft.connection.address.clone(),
            key: None,
            grant: Some(grant),
            client: Some(pending.client),
            variables: BTreeMap::new(),
            program: None,
            target: Some(pending.target.clone()),
            account: String::new(),
        };
        let tools = self
            .meet(&draft.connection, Some(&secret))
            .map_err(|failure| in_words(&failure))?;
        self.settle(draft, tools, SignIn::Oauth, Some(secret))
    }

    pub(super) fn give_up(&self, state: &str) {
        self.under_way().retain(|waiting| waiting.pending.state() != state);
    }

    /// Keeps what works. The connection counts as signed out until its secret is kept, and where that fails it is again
    /// what it was, so that neither stands for another account than the other.
    fn settle(
        &self,
        draft: Draft,
        tools: Vec<Listed>,
        sign_in: SignIn,
        mut secret: Option<Secret>,
    ) -> Result<Step, Why> {
        let Draft {
            mut connection,
            is_there,
        } = draft;
        let id = connection.id.clone();
        let actions = judged(&connection, tools);
        let account_mark = mark()?;
        if let Some(secret) = &mut secret {
            secret.account.clone_from(&account_mark);
        }
        connection.target = secret.as_ref().and_then(|secret| secret.target.clone());
        let target = connection.target.clone();
        // Whoever reads the secret waits until the connection says the same.
        let _turn = self.secrets.turn(&account(&id));
        let before = self.get(&id).filter(|_| is_there);
        let renewed = |connection: &mut Connection| {
            connection.account = account_mark;
            connection.target = target;
            connection.actions = actions;
            connection.sign_in = sign_in;
            connection.state = State::SignIn;
        };
        if is_there {
            self.edit(&id, renewed)?;
        } else {
            renewed(&mut connection);
            self.book().put(connection).map_err(|error| error.to_string())?;
        }
        let kept = match &secret {
            Some(secret) => self.keep(&id, secret),
            None => (self.secrets.delete(&account(&id))).map_err(|error| error.to_string()),
        };
        if let Err(why) = kept {
            match before {
                Some(before) => self.put_back(before),
                None => self.forget(&id),
            }
            return Err(why);
        }
        self.read_now(&id);
        self.edit(&id, |connection| connection.state = State::Connected)
            .unwrap_or_else(|why| ide_core::diag::report("keeping how a connector is", why));
        Ok(Step::Done { id })
    }

    /// Has the connection stand for the sign-in it had `before`, whose secret is still the one that is kept.
    fn put_back(&self, before: Connection) {
        self.programs.end(&before.id);
        let id = before.id.clone();
        let put = self.edit(&id, |kept| {
            kept.account = before.account;
            kept.target = before.target;
            kept.actions = before.actions;
            kept.sign_in = before.sign_in;
            kept.state = before.state;
        });
        if let Err(why) = put {
            ide_core::diag::report("putting a connector back as it was", why);
        }
    }

    fn forget(&self, id: &str) {
        self.programs.end(id);
        if let Err(error) = self.book().remove(id) {
            ide_core::diag::report("forgetting a connector", error);
        }
    }

    pub(super) fn disconnect(&self, id: &str) -> Result<(), Why> {
        let connection = self.get(id).ok_or_else(gone)?;
        self.under_way().retain(|waiting| waiting.draft.connection.id != id);
        let secret = {
            // Held to the end, or a sign-in that ends now would leave a secret nobody knows of.
            let _turn = self.secrets.turn(&account(id));
            // A damaged one is deleted all the same.
            let secret = self.secret(id).ok().flatten();
            (self.secrets.delete(&account(id))).map_err(|error| error.to_string())?;
            self.take_back(id, None)?;
            self.programs.end(id);
            self.book().remove(id).map_err(|error| error.to_string())?;
            secret
        };
        // One the file names otherwise may be anybody's, so nothing is sent to either.
        let secret = secret.filter(|secret| secret.target == connection.target);
        let signed_in = secret.and_then(|secret| Some((secret.grant?, secret.client?, secret.target?)));
        if let Some((grant, client, target)) = signed_in {
            let net = (self.dial)(Reaches::Public, Duration::from_secs(10));
            if let Err(why) = signin::revoke(&*net, &target, &client, &grant) {
                ide_core::diag::report("having a service forget a sign-in", not_signed_in(&why));
            }
        }
        Ok(())
    }
}

/// The actions of `connection` as they are judged.
pub(super) fn judged(connection: &Connection, tools: Vec<Listed>) -> Vec<Action> {
    if connection.kind == Kind::Web {
        return web::actions();
    }
    if connection.kind == Kind::Feed {
        return feed::actions();
    }
    if connection.kind == Kind::Mail {
        return mail::actions();
    }
    if let Some(database) = &connection.database {
        return sql::actions(database);
    }
    let recipe = connection.recipe();
    tools.into_iter().map(|tool| Action::judged(tool, recipe)).collect()
}

/// A new mark that no other has.
fn mark() -> Result<String, Why> {
    ide_oauth::random(12).map_err(|why| format!("{why:?}"))
}

fn wants_key() -> Step {
    Step::Key {
        header: "Authorization".into(),
    }
}

fn wants_password() -> Step {
    Step::Key {
        header: "Password".into(),
    }
}

fn is_client(client: &OwnClient) -> bool {
    let is_plain = |text: &str| !text.is_empty() && text.bytes().all(|byte| (0x21..0x7f).contains(&byte));
    is_plain(&client.id) && client.secret.as_deref().is_none_or(is_plain)
}

fn is_sendable(key: &Key) -> bool {
    let is_name = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
    !key.header.is_empty()
        && key.header.bytes().all(is_name)
        && !key.value.is_empty()
        && key.value.bytes().all(|byte| (0x20..0x7f).contains(&byte))
}

/// An address the user typed; over plain HTTP only into their own network, as a key could be read on the way.
fn typed(address: &str) -> Result<String, Why> {
    let address = address.trim();
    if split(address).is_none() {
        return Err(t("Das ist keine Webadresse. Sie beginnt mit https://.").to_owned());
    }
    if !is_https(address) && !typed_inward(address) {
        return Err(t("Ohne https:// geht es nur zu Adressen im eigenen Netz.").to_owned());
    }
    Ok(address.to_owned())
}

fn in_words(failure: &Failure) -> Why {
    match failure {
        Failure::NotSent(why) => tf("Der Dienst ist nicht erreichbar: {}", &[why]),
        Failure::Malformed(why) if why == crate::feed::NO_FEED => {
            t("Unter dieser Adresse ist kein lesbarer RSS- oder Atom-Feed.").to_owned()
        }
        Failure::Unclear(why) | Failure::Malformed(why) => tf("Der Dienst antwortet nicht wie erwartet: {}", &[why]),
        Failure::SignIn(_) => t("Der Dienst nimmt die Anmeldung nicht an.").to_owned(),
        Failure::Scope(_) => t("Die Anmeldung erlaubt zu wenig.").to_owned(),
        Failure::Refused(why) => tf("Der Dienst lehnt ab: {}", &[why]),
        Failure::TooMighty(roles) => tf(
            "Dieser Datenbankbenutzer darf auf dem Server mehr als Tabellen lesen und ändern ({}). Lege einen eigenen an, der nur die nötigen Tabellen lesen darf, und verbinde die Datenbank damit.",
            &[roles],
        ),
        Failure::Busy(_) => t("Der Dienst ist überlastet. Versuche es später noch einmal.").to_owned(),
    }
}

fn not_signed_in(why: &NotSignedIn) -> Why {
    match why {
        NotSignedIn::Network(why) => tf("Der Dienst ist nicht erreichbar: {}", &[why]),
        NotSignedIn::Unknown(why) => tf("Die Anmeldung beim Dienst ist nicht möglich: {}", &[why]),
        NotSignedIn::NeedsClient => t("Der Dienst nimmt nur Apps an, die er schon kennt.").to_owned(),
        NotSignedIn::OtherIssuer => {
            t("Die Antwort kam von einer anderen Stelle als der, bei der du dich anmelden wolltest.").to_owned()
        }
        NotSignedIn::Refused(why) => tf("Der Dienst lehnt ab: {}", &[why]),
    }
}
