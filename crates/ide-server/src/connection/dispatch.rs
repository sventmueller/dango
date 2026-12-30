//! Which part of the server answers a client's call: each subject has its handler, which knows every call of it.

use std::sync::Arc;

use ide_companion::wire::{PhoneCall, UNKNOWN_COMMAND, WindowCall};
use ide_companion::{Action, Report};
use ide_rpc::Place;
use ide_server_common::seats::Seats;
use ide_session::{Command, HandleCall};
use ide_thread::actor::{self, Actor};
use ide_wire::capability::{
    ACCOUNTS, AUTOMATIONS, CENTRAL, CI, CONNECTORS, MAC_CONTROL, MAC_SOURCES, ORDERS, PHONE, SERVERS, TERMINALS, TOOLS,
    WINDOW,
};
use ide_wire::session::{Kind, Verb};
use ide_wire::{Call, Content, FACTORY_SESSIONS, Reach, Refusal, Reply, SERVER_SESSIONS, TerminalSpec, refusal};

use super::{Connection, order_services};
use crate::agents::{Caller, Told};
use crate::calls::{self, AddonCall, ServerCall, SessionCall, Subject, TabCall, TerminalCall, WorkspaceCall};
use crate::clients::Client;
use crate::cloud;
use crate::factory::OnSession;
use crate::hub::{Ending, Hub};
use crate::origin::Origin;
use crate::restart_gate::Admitted;
use crate::tabs::workspace_list::Asker;
use crate::{tab_calls, workspaces};

impl Connection {
    /// Answers `call`, holding leave to begin work until it is answered where it may begin some; how the server ends,
    /// where the call asks for that.
    pub(super) fn answer(&self, hub: &Arc<Hub>, id: i64, call: Call) -> Option<Ending> {
        let greeted = self.info().is_some();
        let barred = match call.reach() {
            Reach::Local(what) if matches!(self.origin, Origin::Device(_)) => Some(what),
            Reach::Local(_) | Reach::Anywhere => None,
        };
        let place = crate::send_order::of_answer(&call);
        let call = Subject::of(call);
        let admitted = (greeted && barred.is_none() && call.begins_work()).then(|| hub.enter());
        match call {
            Subject::Hello(_) if greeted => {
                self.refuse(id, refusal::OUT_OF_TURN, "the handshake happened already");
            }
            Subject::Hello(hello) => self.hello(hub, id, hello),
            Subject::Unknown(name) => self.reply(id, Reply::Refused(calls::unknown(&name))),
            _ if !greeted => self.refuse(id, refusal::OUT_OF_TURN, "the handshake must come first"),
            _ if let Some(what) = barred => {
                self.refuse(
                    id,
                    refusal::LOCAL_ONLY,
                    format!("{what} is not offered over the network"),
                );
            }
            Subject::Server(call) => return self.answer_server(hub, (id, place), &call),
            Subject::Session(call, verb) => {
                let answer = self.answering(place, id, call.may_come_again(), admitted);
                self.answer_session(hub, call, told_as(verb, answer));
            }
            Subject::Terminal(call) => self.answer_terminal(hub, (id, place), call, admitted),
            Subject::Workspace(call) => {
                self.answer_workspace(hub, call, self.answering(Place::control(), id, false, admitted));
            }
            Subject::Tab(call) => self.answer_tab(hub, call, self.answering(Place::control(), id, false, admitted)),
            Subject::Network(call) => self.reply(id, hub.network().answer(call)),
            Subject::Addon(call) => self.answer_addon(hub, (id, place), call, admitted),
        }
        None
    }

    fn answer_server(&self, hub: &Hub, (id, place): (i64, Place), call: &ServerCall) -> Option<Ending> {
        match *call {
            ServerCall::Ping => {
                self.lives();
                self.tell_alive(hub);
                let instance = hub.instance().to_string();
                self.reply_at(place, id, Reply::Pong { instance });
                None
            }
            ServerCall::Status => {
                self.tell_alive(hub);
                self.reply_at(place, id, Reply::Status(hub.everything_running().told_in(hub.status())));
                None
            }
            ServerCall::Restart { if_idle } => self.restart(hub, id, if_idle),
            ServerCall::Shutdown => {
                self.reply(id, Reply::Done);
                Some(Ending::Quit)
            }
        }
    }

    /// Hands a session call to the registry's thread, which answers it once the session did, or to the factory where its
    /// session is one of the factory's.
    fn answer_session(&self, hub: &Hub, call: SessionCall, answer: Told) {
        let agents = hub.agents();
        let caller = Caller {
            client: self.id(),
            actor: self.origin.actor(),
            here: matches!(self.origin, Origin::Local),
            proven: crate::tools::is_proven(hub, self.id()),
        };
        match call {
            SessionCall::List => agents.list_told(answer),
            SessionCall::Start { launch, once } => agents.start_once(caller, (&once, self.clock()), &launch, answer),
            SessionCall::After(earlier) => {
                agents.after(earlier, self.clock(), &|reply| still_holds(hub, reply), answer);
            }
            SessionCall::Command { id, command, once } if is_factory(id) => match command.read_call::<Command>() {
                Ok(command) => {
                    let once = once.filter(|_| !command.reads()).map(|once| (Kind::Command, once));
                    let command = OnSession::Command(Box::new(command), self.origin.actor());
                    self.ask_factory(hub, id, (command, once), answer);
                }
                Err(why) => answer(Reply::Refused(why)),
            },
            SessionCall::Command { id, command, once } => match once {
                Some(once) => agents.command_once((caller, id), &command, (&once, self.clock()), answer),
                None => agents.command_told(caller, id, &command, answer),
            },
            SessionCall::Handle { id, call, once } if is_factory(id) => match call.read_call::<HandleCall>() {
                Ok(call) => {
                    let once = once.filter(|_| !call.reads()).map(|once| (Kind::Agent, once));
                    self.ask_factory(hub, id, (OnSession::Handle(Box::new(call)), once), answer);
                }
                Err(why) => answer(Reply::Refused(why)),
            },
            SessionCall::Handle { id, call, once } => match once {
                Some(once) => agents.handle_once((caller.actor, id), &call, (&once, self.clock()), answer),
                None => agents.handle_told(id, &call, answer),
            },
            SessionCall::End { id } if is_factory(id) => {
                let ended = Box::new(move |_| answer(Reply::Done));
                hub.factory().session(self.id(), id, OnSession::End, ended);
            }
            SessionCall::End { id } => agents.end_told(caller, id, answer),
        }
    }

    /// Asks the factory `call` of its session `id`, at most once where it carries an id of the client.
    fn ask_factory(&self, hub: &Hub, id: u64, (call, once): (OnSession, Option<(Kind, String)>), answer: Told) {
        let client = self.id();
        let run = move |answer: Told| {
            let answered = or_gone("the server runs no such session", answer);
            hub.factory().session(client, id, call, answered);
        };
        match once {
            Some((kind, once)) => {
                let once = (crate::agents::key_of_kind(kind), once.as_str(), self.clock());
                (hub.agents()).elsewhere_once(self.origin.actor(), once, &|_| true, answer, run);
            }
            None => run(answer),
        }
    }

    fn answer_terminal(
        &self,
        hub: &Arc<Hub>,
        (id, place): (i64, Place),
        call: TerminalCall,
        admitted: Option<Admitted>,
    ) {
        let terminals = hub.terminals();
        let reply = match call {
            TerminalCall::Open { spec, once } => {
                return self.open_terminal(hub, (spec, &once), self.answering(place, id, false, admitted));
            }
            TerminalCall::List => Reply::Terminals(terminals.asked()),
            TerminalCall::Attach => Reply::refused_as(refusal::OUT_OF_TURN, "attaching takes a connection of its own"),
            TerminalCall::Resize { id, columns, rows } => done_if(terminals.resize(id, columns, rows), id),
            TerminalCall::Close { id } => done_if(terminals.close(id), id),
        };
        self.reply(id, reply);
    }

    /// Opens a terminal off the reader, as the first one waits for the login shell's environment. A repeat of its id
    /// finds the first still running, and nobody can name the terminal before its answer went out.
    fn open_terminal(&self, hub: &Arc<Hub>, (spec, once): (TerminalSpec, &str), answer: Told) {
        let (served, by) = (Arc::clone(hub), self.origin.actor());
        let open = move |answer| {
            aside(&self.aside, "server-terminal", answer, move || {
                open_terminal(&served, spec, &by)
            });
        };
        let once = (TERMINALS, once, self.clock());
        (hub.agents()).elsewhere_once(self.origin.actor(), once, &|_| true, answer, open);
    }

    fn answer_workspace(&self, hub: &Arc<Hub>, call: WorkspaceCall, answer: Told) {
        let (served, connection, slow) = (Arc::clone(hub), self.id(), call.is_slow());
        let work = move || workspaces::answer(served.work(), served.factory(), call, &asker(&served, connection));
        aside_if(&self.aside, slow, answer, work);
    }

    /// Answers a call about the tabs, at most once where it makes a tab under an id of the client.
    fn answer_tab(&self, hub: &Arc<Hub>, call: TabCall, answer: Told) {
        let (served, connection, once) = (Arc::clone(hub), self.id(), call.once());
        let run = move |answer| {
            let slow = call.is_slow();
            aside_if(&self.aside, slow, answer, move || {
                tab_calls::answer(served.work(), call, &asker(&served, connection).actor)
            });
        };
        match once {
            Some((of, once)) => {
                let once = (of, once.as_str(), self.clock());
                let holds = |reply: &Reply| still_holds(hub, reply);
                (hub.agents()).elsewhere_once(self.origin.actor(), once, &holds, answer, run);
            }
            None => run(answer),
        }
    }

    fn answer_addon(&self, hub: &Arc<Hub>, (id, place): (i64, Place), call: AddonCall, admitted: Option<Admitted>) {
        let answered = match call {
            AddonCall::Phone(call) => {
                let (served, connection) = (Arc::clone(hub), self.id());
                // Every other call waits for the agents or a client, whose answers the reader takes.
                let slow = call.method().is_none_or(|name| name != "bridge");
                let answer = self.answering(Place::control(), id, false, admitted);
                return aside_if(&self.aside, slow, answer, move || {
                    reply_of(phone(&served, connection, &call).map(Some))
                });
            }
            AddonCall::Orders(call) => {
                return self.answer_factory(hub, &call, self.answering(place, id, false, admitted));
            }
            AddonCall::Window(call) => calls::read_addon(WINDOW, &call).and_then(|call| {
                let WindowCall::Report(report) = call;
                take_report(hub, self.id(), report)
            }),
            AddonCall::Ci(call) => calls::read_addon(CI, &call).and_then(|call| take_rules(hub, self.id(), call)),
            AddonCall::Accounts(call) => {
                return self.answer_accounts(hub, &call, self.answering(Place::control(), id, false, admitted));
            }
            AddonCall::Automations(call) => {
                return self.answer_automations(hub, &call, self.answering(Place::control(), id, false, admitted));
            }
            AddonCall::Connectors(call) => {
                return self.answer_connectors(hub, &call, self.answering(Place::control(), id, false, admitted));
            }
            AddonCall::Central(call) => {
                return self.answer_central(hub, &call, self.answering(Place::control(), id, false, admitted));
            }
            AddonCall::Servers(call) => {
                return self.answer_servers(hub, &call, self.answering(Place::control(), id, false, admitted));
            }
            AddonCall::MacSources(call) => {
                return self.answer_mac_sources(hub, &call, self.answering(Place::control(), id, false, admitted));
            }
            AddonCall::MacControl(call) => {
                return self.answer_mac_control(hub, &call, self.answering(Place::control(), id, false, admitted));
            }
            AddonCall::Tools(call) => {
                return self.answer_tools(hub, &call, self.answering(Place::control(), id, false, admitted));
            }
            AddonCall::Unknown(addon) => Err(calls::no_addon(&addon)),
        };
        self.reply(id, reply_of(answered.map(|()| None)));
    }

    /// Answers a call about the agents' accounts off the reader, as a new one waits for the login shell's environment.
    fn answer_accounts(&self, hub: &Arc<Hub>, call: &Content, answer: Told) {
        use ide_accounts::wire::Call;
        let call: Call = match calls::read_addon(ACCOUNTS, call) {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        if !matches!(call, Call::List {})
            && let Err(why) = with_windows(
                hub,
                self.id(),
                "only a client with windows of the user changes the accounts",
            )
        {
            return answer(Reply::Refused(why));
        }
        let once = call.once().map(str::to_owned);
        let served = Arc::clone(hub);
        let run = move |answer| {
            aside(&self.aside, "server-accounts", answer, move || {
                let env = match call {
                    Call::Add { .. } => served.agents().login_environment().to_vec(),
                    _ => Vec::new(),
                };
                reply_of(served.accounts().answer(call, &env).map(Some))
            });
        };
        self.at_most_once(hub, (ACCOUNTS, once), answer, run);
    }

    /// Answers a call about the automations off the reader, as it writes their file.
    fn answer_automations(&self, hub: &Arc<Hub>, call: &Content, answer: Told) {
        use ide_automations::wire::Call;
        let call: Call = match calls::read_addon(AUTOMATIONS, call) {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        let reads = matches!(
            call,
            Call::List {} | Call::Output { .. } | Call::Runs { .. } | Call::Project { .. } | Call::Targets {}
        );
        if !reads
            && let Err(why) = with_windows(
                hub,
                self.id(),
                "only a client with windows of the user changes automations",
            )
        {
            return answer(Reply::Refused(why));
        }
        let once = call.once().map(str::to_owned);
        let by = crate::automations::By::Client {
            knows: self.can(CONNECTORS),
            proven: crate::tools::is_proven(hub, self.id()),
        };
        let served = Arc::clone(hub);
        let run = move |answer| {
            aside(&self.aside, "server-automations", answer, move || {
                reply_of(crate::automations::answer(&served, call, by).map(Some))
            });
        };
        self.at_most_once(hub, (AUTOMATIONS, once), answer, run);
    }

    /// Answers a call about the connectors off the reader, as it may wait for a service. What they are for and what was
    /// used of them is told to the user's own app alone, as it alone changes them.
    fn answer_connectors(&self, hub: &Arc<Hub>, call: &Content, answer: Told) {
        let call = match calls::read_addon(CONNECTORS, call) {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        if !crate::tools::is_proven(hub, self.id()) {
            return answer(Reply::Refused("only the user's own app reaches the connectors".into()));
        }
        let served = Arc::clone(hub);
        aside(&self.aside, "server-connectors", answer, move || {
            reply_of(crate::connectors::answer(&served, call).map(Some))
        });
    }

    /// Answers a call about the central workspace off the reader, as the overview asks the agents and the factory.
    /// Whoever it does not reach hears what a server without one says.
    fn answer_central(&self, hub: &Arc<Hub>, call: &Content, answer: Told) {
        let phone = !crate::central::reaches(hub, self.id());
        if phone && !crate::central::talks(hub, self.id()) {
            return answer(Reply::Refused(calls::no_addon(CENTRAL)));
        }
        let call = match calls::read_addon(CENTRAL, call) {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        if phone && !crate::central::is_for_phones(&call) {
            return answer(Reply::Refused("only the app on the Mac changes that".into()));
        }
        let served = Arc::clone(hub);
        aside(&self.aside, "server-central", answer, move || {
            reply_of(crate::central::answer(&served, call).map(Some))
        });
    }

    /// Answers a call about the other servers off the reader, as an invitation looks up this one's name in the tailnet.
    fn answer_servers(&self, hub: &Arc<Hub>, call: &Content, answer: Told) {
        if !crate::linked::may_manage(hub, self.id()) {
            return answer(Reply::Refused("only the user's own app connects servers".into()));
        }
        let call = match calls::read_addon(SERVERS, call) {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        let served = Arc::clone(hub);
        aside(&self.aside, "server-servers", answer, move || {
            reply_of(match call {
                ide_peering::wire::Call::Central { step } => crate::central::crossing::answer(&served, step).map(Some),
                call => crate::linked::answer(&served, call).map(Some),
            })
        });
    }

    /// Answers a call about the Mac's sources off the reader, as macOS may ask the user first. They belong to the central
    /// workspace, so whoever that does not reach hears what a server without them says.
    fn answer_mac_sources(&self, hub: &Arc<Hub>, call: &Content, answer: Told) {
        if !crate::central::reaches(hub, self.id()) {
            return answer(Reply::Refused(calls::no_addon(MAC_SOURCES)));
        }
        let call = match calls::read_addon(MAC_SOURCES, call) {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        let served = Arc::clone(hub);
        aside(&self.aside, "server-mac-sources", answer, move || {
            reply_of(crate::mac_sources::answer(&served, call).map(Some))
        });
    }

    /// Answers a call about the use of other apps off the reader, as their program may have to start first.
    fn answer_mac_control(&self, hub: &Arc<Hub>, call: &Content, answer: Told) {
        if !crate::central::reaches(hub, self.id()) {
            return answer(Reply::Refused(calls::no_addon(MAC_CONTROL)));
        }
        let call = match calls::read_addon(MAC_CONTROL, call) {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        let served = Arc::clone(hub);
        aside(&self.aside, "server-mac-control", answer, move || {
            reply_of(crate::mac_control::answer(&served, call).map(Some))
        });
    }

    /// Answers a call about the agents' tools off the reader, as the user may have to decide first.
    fn answer_tools(&self, hub: &Arc<Hub>, call: &Content, answer: Told) {
        let call = match calls::read_addon(TOOLS, call) {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        let why = "only a client with windows of the user decides about the agents' tools";
        if let Err(why) = with_windows(hub, self.id(), why) {
            return answer(Reply::Refused(why));
        }
        let (served, id) = (Arc::clone(hub), self.id());
        aside(&self.aside, "server-tools", answer, move || {
            reply_of(crate::tools::answer(&served, id, call).map(Some))
        });
    }

    /// Runs a call of the add-on `of`, once where it carries the client's id `once`.
    fn at_most_once(&self, hub: &Hub, (of, once): (&str, Option<String>), answer: Told, run: impl FnOnce(Told)) {
        match once {
            Some(once) => {
                let once = (of, once.as_str(), self.clock());
                (hub.agents()).elsewhere_once(self.origin.actor(), once, &|_| true, answer, run);
            }
            None => run(answer),
        }
    }

    /// Hands `call` to the factory, at most once where it carries an id of the client; an order it has no answer for did
    /// not change, so that call may come again.
    fn answer_factory(&self, hub: &Arc<Hub>, call: &Content, answer: Told) {
        let call = match hub.factory().read(call) {
            Ok(call) => call,
            Err(why) => return answer(Reply::Refused(why)),
        };
        if call.folder().is_some_and(|folder| hub.tabs().is_apart(folder)) {
            return answer(Reply::refused(crate::tabs::set_apart()));
        }
        let once = call.once().map(str::to_owned);
        let run = move |answer: Told| {
            let by = order_services::By {
                knows: self.can(CONNECTORS),
                proven: crate::tools::is_proven(hub, self.id()),
            };
            order_services::call(hub, &self.aside, call, by, answer);
        };
        let Some(once) = once else {
            return run(answer);
        };
        let once = (ORDERS, once.as_str(), self.clock());
        (hub.agents()).elsewhere_once(self.origin.actor(), once, &|_| true, answer, run);
    }
}

/// `answer` for a call whose result reads as `verb` says, where it is a method on a session.
fn told_as(verb: Option<&'static Verb>, answer: Told) -> Told {
    let Some(verb) = verb else {
        return answer;
    };
    Box::new(move |reply| {
        answer(verb.told(reply).unwrap_or_else(|error| {
            ide_core::diag::report("server: a session's answer cannot be told", &error);
            Reply::refused_as(refusal::FAILED, error.to_string())
        }));
    })
}

/// `answer` for what the factory says, refused as gone with `why` where it says nothing.
pub(super) fn or_gone(why: &'static str, answer: Told) -> crate::factory::Answer {
    Box::new(move |answered: Option<Content>| {
        answer(match answered {
            Some(answered) => Reply::Answer(Some(answered)),
            None => Reply::refused_as(refusal::GONE, why),
        });
    })
}

fn reply_of(answered: Result<Option<Content>, Refusal>) -> Reply {
    answered.map_or_else(Reply::Refused, Reply::Answer)
}

/// Answers with `work` on a thread of its own named `name`, so the connection's reader takes the answers it may wait
/// for; without a free one of `threads` the call is put off, which every client knows by [`Refusal::passing`].
pub(super) fn aside(threads: &Seats, name: &'static str, answer: Told, work: impl FnOnce() -> Reply + Send + 'static) {
    let Some(seat) = threads.take() else {
        let why = "too many calls of this client still run; the call did not run";
        return answer(Reply::refused_as(refusal::BUSY, why));
    };
    let run = move |answer: Told| {
        let reply = work();
        drop(seat);
        answer(reply);
    };
    ide_core::thread::detach_answering(name, answer, run, |answer, error| {
        ide_core::diag::report("server", format!("no thread for a client's call: {error}"));
        let why = "the server has no thread for the call; it did not run";
        answer(Reply::refused_as(refusal::NOT_RUN, why));
    });
}

/// [`aside`] where the call is `slow`, else at once.
fn aside_if(threads: &Seats, slow: bool, answer: Told, work: impl FnOnce() -> Reply + Send + 'static) {
    if slow {
        aside(threads, "server-companion", answer, work);
    } else {
        answer(work());
    }
}

/// Whether the answer `reply` of a call is still true: a tab that runs no more or as another session or terminal, as
/// after a restart of the server, is asked for anew when its call comes again, while one that was closed stays closed.
fn still_holds(hub: &Hub, reply: &Reply) -> bool {
    match reply {
        Reply::Tab(entry) if entry.runs() => (hub.tabs().entry_of(&entry.id))
            .is_none_or(|now| now.runs() && (now.session, now.terminal) == (entry.session, entry.terminal)),
        _ => true,
    }
}

fn is_factory(id: u64) -> bool {
    (FACTORY_SESSIONS + 1..=SERVER_SESSIONS).contains(&id)
}

/// Starts the terminal of `spec` for `by`, unless nothing may run in its folder, as for a tab's.
fn open_terminal(hub: &Hub, spec: TerminalSpec, by: &Actor) -> Reply {
    if !crate::tabs::place::may_run_in(hub.tabs(), &spec.cwd) {
        return Reply::refused_as(refusal::UNTRUSTED, crate::tabs::place::not_trusted());
    }
    match hub.terminals().open(spec, by) {
        Ok(opened) => Reply::Terminal(opened),
        Err(error) => Reply::refused_as(refusal::NOT_STARTED, format!("the terminal did not start: {error}")),
    }
}

fn done_if(known: bool, id: u64) -> Reply {
    if known {
        Reply::Done
    } else {
        Reply::refused_as(refusal::GONE, format!("there is no terminal {id}"))
    }
}

/// Who the client of `connection` is; one that is gone by now has no origin, so it counts as the one that may least.
fn asker(hub: &Hub, connection: u64) -> Asker {
    (hub.connected().get(connection)).map_or_else(
        || Asker::phone(Actor::of(actor::PHONE)),
        |client| client.origin().asker(),
    )
}

/// The refusal of a phone's command that `call` carries, where the server does not know its action.
fn unknown_action(call: &Content) -> Option<Refusal> {
    #[derive(serde::Deserialize)]
    struct Sent {
        params: Carried,
    }
    #[derive(serde::Deserialize)]
    struct Carried {
        action: Content,
    }
    let why = (call.read::<Sent>().ok()?.params.action).read_call::<Action>().err()?;
    (why.is(refusal::UNKNOWN)).then(|| Refusal::coded(UNKNOWN_COMMAND, "the server does not know the command"))
}

fn phone(hub: &Hub, connection: u64, call: &Content) -> Result<Content, Refusal> {
    let read: PhoneCall = calls::read_addon(PHONE, call).map_err(|why| unknown_action(call).unwrap_or(why))?;
    let decides = matches!(&read, PhoneCall::Command(command) if matches!(command.action, Action::Answer { .. }));
    if decides && hub.agents().asks_guarded() && !crate::tools::is_proven(hub, connection) {
        return Err("only the user's own app answers now".into());
    }
    cloud::direct::phone(hub, read, asker(hub, connection).actor)
}

/// Whether the client of `connection` shows the user's windows, or `why` it may not.
fn with_windows(hub: &Hub, connection: u64, why: &'static str) -> Result<(), Refusal> {
    if (hub.connected().get(connection)).is_some_and(|client| client.has_windows()) {
        Ok(())
    } else {
        Err(why.into())
    }
}

pub(crate) fn take_report(hub: &Hub, connection: u64, report: Report) -> Result<(), Refusal> {
    with_windows(hub, connection, "only a client with windows of the user reports them")?;
    hub.tabs().report(connection, report);
    hub.companion().changed();
    hub.central().stir();
    Ok(())
}

/// Takes the user's CI host rules, which decide where tokens go, so only from the user's own desktop client.
fn take_rules(hub: &Hub, connection: u64, call: ide_ci::wire::Call) -> Result<(), Refusal> {
    let ide_ci::wire::Call::HostRules { revision, entries } = call;
    with_windows(hub, connection, "only a client with windows of the user sets the rules")?;
    hub.ci_hosts().take(revision, entries);
    Ok(())
}
