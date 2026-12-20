//! An agent session in the server: the stand-in agent gets a prompt, asks for a permission, which the phone's add-on or
//! the session itself gives, and answers.

use ide_companion::wire::PhoneCall;
use ide_companion::{Action, Answered, Command as PhoneCommand, Outcome, Snapshot, ThreadView};
use ide_session::{
    AgentPath, Command, HandleCall, HandleReply, Launch, PermissionReply, Prompt, Reply as SessionReply, UserChoices,
};
use ide_thread::{EntryKind, Thread};
use ide_wire::Call;
use ide_wire::capability::PHONE;

use crate::script::{Failed, Script, Step, settled, until};
use crate::{Done, WAIT};

/// Long enough to cross in pieces where both sides can.
const LONG: usize = 600_000;

/// What the agent says before it asks and once it is done.
const ASKS: &str = "look.";
const DONE: &str = "Done; reading files was refused.";

/// A command of the phone that was carried out.
pub(crate) struct Answer(PhoneCommand);

/// Runs the whole session; the phone's command where one answered, for which the session's folder must be `listed`.
pub(crate) fn run(script: &Script, listed: bool) -> Done<Option<Answer>> {
    let Some(id) = script.step("starts an agent session", start(script))? else {
        return Ok(None);
    };
    script.step("the agent's own id", own_id(script, id))?;
    script.step("the list of sessions", session_listed(script, id))?;
    let sent = script.step("sends a long prompt once", send(script, id))?;
    let asks = match sent {
        Some(()) => script.step("reads the thread up to the agent's question", reads(script, id, ASKS))?,
        None => None,
    };
    if asks.is_some() {
        script.step("the server tells of it", script.hears("feed/fed"))?;
    }
    let mut carried = None;
    if let (Some(thread), true) = (&asks, listed) {
        let shown = script.step("the phone's snapshot and thread", phone_thread(script, id))?;
        if let Some((session, view)) = shown {
            let answered = phone_answers(script, &session, &view, thread);
            carried = script.step("answers as the phone", answered)?;
        }
    }
    if let Some(thread) = &asks {
        let given = match carried {
            Some(_) => Some(()),
            None => script.step("answers in the session", answers(script, id, thread))?,
        };
        if given.is_some() {
            script.step("reads the agent's answer", reads(script, id, DONE))?;
        }
    }
    let ended = script.client.ask(Call::EndSession { id }, WAIT).map_err(Failed::from);
    script.step("ends the session", ended)?;
    Ok(carried)
}

fn start(script: &Script) -> Step<u64> {
    let this = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut agent = ide_acp::Launch::new(
        "acp-test-agent",
        "Test Agent",
        this,
        vec!["agent".into()],
        vec![("PATH".to_string(), "/usr/bin:/bin".to_string())],
        &script.folder,
    );
    agent.trusted = true;
    let path = AgentPath::Acp(Box::new(agent));
    let mut launch = Launch::new(path, &script.folder, Vec::new(), UserChoices::default());
    launch.trusted = true;
    let launch = launch.portable().ok_or("the launch does not cross")?;
    let started = settled(script.client.start_once("start-1", &launch, WAIT))?;
    let id = started.map_err(|error| format!("{error:?}"))?;
    match settled(script.client.start_once("start-1", &launch, WAIT))? {
        Ok(again) if again == id => Ok(id),
        other => Err(Failed::Other(format!("the same start gave another session: {other:?}"))),
    }
}

fn own_id(script: &Script, id: u64) -> Step {
    until("the agent's id", || {
        let asked = script.client.handle_once(id, "", &HandleCall::SessionId, WAIT);
        match settled(asked)? {
            HandleReply::Text(Some(own)) if own == ide_acp::test_agent::SESSION => Ok(Some(())),
            HandleReply::Text(None) => Ok(None),
            other => Err(Failed::Other(format!("{other:?}"))),
        }
    })
}

fn session_listed(script: &Script, id: u64) -> Step {
    let sessions = script.client.session_list(WAIT)?.sessions;
    if sessions.iter().any(|entry| entry.id == id) {
        return Ok(());
    }
    Err(Failed::Other(format!("session {id} is not among {sessions:?}")))
}

/// Runs `command` on the session under `once`.
fn command(script: &Script, id: u64, once: &str, command: &Command) -> Step<SessionReply> {
    settled(script.client.command_once(id, once, command, WAIT))
}

fn send(script: &Script, id: u64) -> Step {
    let prompt = Command::Send(Prompt::new(format!("Fix it {}", "x".repeat(LONG))));
    let sent = |once| match command(script, id, once, &prompt)? {
        SessionReply::Sent(Ok(turn)) => Ok(turn),
        other => Err(Failed::Other(format!("{other:?}"))),
    };
    let (first, again) = (sent("send-1")?, sent("send-1")?);
    if first != again {
        return Err("the same prompt went out twice".into());
    }
    Ok(())
}

/// Waits until the thread says `text` and gives it.
fn reads(script: &Script, id: u64, text: &str) -> Step<Thread> {
    until(&format!("`{text}` in the thread"), || {
        let SessionReply::Thread(thread) = command(script, id, "", &Command::Thread)? else {
            return Err("no thread".into());
        };
        let said = serde_json::to_string(&thread).map_err(|error| error.to_string())?;
        // The question comes right behind what the agent says before it.
        let waits = text != ASKS || !thread.pending_requests().is_empty();
        if said.contains(text) && waits {
            if !said.contains(&"x".repeat(LONG)) {
                return Err("the long prompt is not whole".into());
            }
            return Ok(Some(*thread));
        }
        Ok(None)
    })
}

/// Allows what the agent asks in `thread`, as a tab does.
fn answers(script: &Script, id: u64, thread: &Thread) -> Step {
    let request = (thread.pending_requests().into_iter())
        .find_map(|entry| match &entry.kind {
            EntryKind::PermissionRequest(request) => Some(request.request_id.clone()),
            _ => None,
        })
        .ok_or("the agent asks for nothing")?;
    let answer = Command::AnswerPermission {
        request,
        answer: PermissionReply::Option(0),
    };
    match command(script, id, "answer-1", &answer)? {
        SessionReply::Answered(Ok(())) => Ok(()),
        other => Err(Failed::Other(format!("{other:?}"))),
    }
}

/// The session as the phone shows it, with its id there.
fn phone_thread(script: &Script, id: u64) -> Step<(String, ThreadView)> {
    let said = script.client.addon(PHONE, &PhoneCall::Snapshot, WAIT)?;
    let snapshot: Snapshot = (said.ok_or("no snapshot")?.read()).map_err(|error| format!("the snapshot: {error}"))?;
    let session = (snapshot.sessions.iter())
        .find(|session| session.agent.is_some())
        .ok_or_else(|| format!("session {id} is not in the snapshot"))?
        .id
        .clone();
    let view = until("the request on the phone", || {
        let session = session.clone();
        let said = script.client.addon(PHONE, &PhoneCall::Thread { session }, WAIT)?;
        let view: ThreadView = (said.ok_or("no thread")?.read()).map_err(|error| format!("the thread: {error}"))?;
        Ok((!view.requests.is_empty()).then_some(view))
    })?;
    Ok((session, view))
}

fn phone_answers(script: &Script, session: &str, view: &ThreadView, thread: &Thread) -> Step<Answer> {
    let request = view.requests.first().ok_or("no request")?;
    let (allow, _) = request
        .allow_and_deny()
        .ok_or_else(|| format!("the phone cannot allow what {} asks", thread.pending_requests().len()))?;
    let sent = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs_f64()
        * 1000.0;
    let answer = Answer(PhoneCommand {
        id: "compat-1".into(),
        sent,
        action: Action::Answer {
            session: session.to_owned(),
            entry: request.entry,
            choice: allow,
            text: None,
            answers: Vec::new(),
            token: request.token.clone(),
        },
    });
    again(script, &answer)?;
    Ok(answer)
}

/// Sends the phone's command, which the server carries out once and answers alike each time.
pub(crate) fn again(script: &Script, answer: &Answer) -> Step {
    let call = PhoneCall::Command(answer.0.clone());
    let said = script.client.addon(PHONE, &call, WAIT)?;
    let answered: Answered = (said.ok_or("no answer")?.read()).map_err(|error| format!("the answer: {error}"))?;
    match answered.outcome {
        Outcome::Done => Ok(()),
        Outcome::Refused(why) => Err(Failed::Other(format!("the phone's command was refused: {why}"))),
    }
}
