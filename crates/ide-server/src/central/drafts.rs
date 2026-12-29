//! What the central agent writes for others (docs/phase-43.md, E628): its tools make and change drafts, and only the
//! user's own app has one sent, through the connection it was written for and just as the user saw it.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ide_central::drafts::{BYTES, FILES, Hand, Letter, Names, Sent, Undone, enclosed, name_of};
use ide_central::holds_credentials;
use ide_central::wire::{
    Draft, DraftDeed, DraftKind, DraftState, DraftText, Drafts, EntryPlace, Event, Marks, Said, WaitingEntry, WaitsFor,
};
use ide_connectors::desk::{NotUsed, Wanted};
use ide_connectors::mail::{Enclosed, SEND};
use ide_connectors::own;
use ide_connectors::rights::as_draft;
use ide_connectors::wire::Kind;
use ide_core::explain::Explained;
use ide_mcp::reading::foreign;
use ide_wire::{Refusal, refusal};
use serde_json::{Value, json};
use splat_i18n::{t, tf};

use super::kept::{self, Kept, Run, during};
use super::tools::{Answer, Refused};
use super::{reading, services};
use crate::automation_book::now;
use crate::hub::Hub;
use crate::limited::services::text_of;

/// How many drafts that no longer wait the agent is shown.
const EARLIER: usize = 5;
/// The most characters of a line that names a draft.
const TITLE: usize = 120;

/// Tells the user's app and the overview that the drafts changed.
fn changed(hub: &Hub) {
    super::tell(hub, &Event::DraftsChanged {});
    hub.central().stir();
}

fn undone(why: &Undone) -> Refusal {
    let code = if matches!(why, Undone::Gone) {
        refusal::GONE
    } else {
        refusal::FAILED
    };
    Refusal::coded(code, why.to_string())
}

/// Does `work` with the drafts and tells of the change.
fn alter<T>(hub: &Hub, work: impl FnOnce(&mut Kept) -> Result<T, Undone>) -> Result<T, Refusal> {
    let done = kept::with(hub, |kept| Ok(work(kept)))?.map_err(|why| undone(&why))?;
    changed(hub);
    Ok(done)
}

fn list(value: &Value) -> Vec<String> {
    let items = value.as_array().into_iter().flatten();
    items.filter_map(Value::as_str).map(str::to_owned).collect()
}

fn text(arguments: &Value, name: &str) -> String {
    arguments[name].as_str().unwrap_or_default().to_owned()
}

/// Which service gets what `wanted` sends; the recipients of a mail stand in the draft itself.
fn target(wanted: &Wanted) -> String {
    if wanted.connection.kind == Kind::Mail {
        wanted.connection.address.clone()
    } else {
        wanted.used.target.clone()
    }
}

pub(super) fn mail(hub: &Hub, run: &Run, arguments: &Value) -> Result<Answer, Refused> {
    let sent = json!({"to": arguments["to"], "subject": arguments["subject"], "body": arguments["text"]});
    let names = Names {
        to: Some("to".to_owned()),
        subject: Some("subject".to_owned()),
        text: "body".to_owned(),
    };
    let named = (&*text(arguments, "connection"), SEND);
    let files = list(&arguments["attachments"]);
    write(hub, run, named, (sent, names), &files)
}

pub(super) fn entry(hub: &Hub, run: &Run, arguments: &Value) -> Result<Answer, Refused> {
    let names = Names {
        to: None,
        subject: arguments["title_argument"].as_str().map(str::to_owned),
        text: text(arguments, "text_argument"),
    };
    let action = text(arguments, "action");
    if action == SEND {
        return Err("Mails are written with `write_mail`.".into());
    }
    let named = (&*text(arguments, "connection"), &*action);
    write(hub, run, named, (arguments["arguments"].clone(), names), &[])
}

/// Writes a draft for the action `named`, which takes `sent` under `names`.
fn write(
    hub: &Hub,
    run: &Run,
    named: (&str, &str),
    (sent, names): (Value, Names),
    files: &[String],
) -> Result<Answer, Refused> {
    let marks = during(hub, run, |kept| Ok(kept.history.marks()))?;
    let wanted = services::want(hub, named, sent, marks)?;
    as_draft(&wanted.used)?;
    let takes_files = wanted.takes_files();
    let files = collected(files, |file, room| released_file(hub, file, room))?;
    let mut rest = wanted.arguments.as_object().cloned().unwrap_or_default();
    let mut take = |name: &str| match rest.remove(name) {
        Some(Value::String(text)) => Ok(text),
        _ => Err(Refused::from(format!("The argument `{name}` holds no text."))),
    };
    let subject = names.subject.as_deref().map(&mut take).transpose()?;
    let text = take(&names.text)?;
    let to = names.to.as_ref().and_then(|name| rest.remove(name));
    let connection = &wanted.connection;
    let draft = Draft {
        id: crate::tabs::new_id(),
        revision: 1,
        kind: match (connection.kind == Kind::Mail, &subject) {
            (true, _) => DraftKind::Mail,
            (false, Some(_)) => DraftKind::Ticket,
            (false, None) => DraftKind::Message,
        },
        state: DraftState::Open,
        connection: connection.id.clone(),
        connection_name: connection.name.clone(),
        action: wanted.action.name.clone(),
        action_title: own::title(&connection.kind, &wanted.action.name, wanted.action.title.as_deref()).to_owned(),
        target: target(&wanted),
        to: to.as_ref().map(list).unwrap_or_default(),
        subject,
        text,
        arguments: rest,
        takes_files,
        attachments: Vec::new(),
        by_ai: true,
        marks,
        note: String::new(),
        at: now(),
    };
    let (id, title) = (draft.id.clone(), title(&draft));
    let written = during(hub, run, |kept| {
        Ok(add(kept, (draft, names, wanted.mark()), files, marks, &title))
    })?;
    written?;
    changed(hub);
    Ok(waits(&id))
}

fn add(
    kept: &mut Kept,
    (draft, names, mark): (Draft, Names, String),
    files: Vec<(String, Vec<u8>)>,
    marks: Marks,
    title: &str,
) -> Result<(), Undone> {
    let id = draft.id.clone();
    kept.drafts.add(draft, names, mark)?;
    for (name, content) in files {
        let attached = (kept.drafts).attach(&id, Hand::Agent { marks }, (&name, content), now());
        if let Err(why) = attached {
            // Without one of its files it would say what is not so.
            let revision = kept.drafts.get(&id).map_or(1, |draft| draft.revision);
            kept.drafts.discard(&id, revision)?;
            return Err(why);
        }
    }
    drafted(kept, id, title)
}

fn drafted(kept: &mut Kept, draft: String, title: &str) -> Result<(), Undone> {
    let title = title.to_owned();
    kept.history.add(Said::Drafted { draft, title }, now())?;
    Ok(())
}

fn waits(id: &str) -> Answer {
    Answer {
        text: format!(
            "The draft {id} waits for the user, who reads it, changes it and sends it or not. Nothing was sent."
        ),
        marks: Marks::default(),
        step: None,
    }
}

/// How the user tells a draft from the others.
fn title(draft: &Draft) -> String {
    let first = draft.text.lines().map(str::trim).find(|line| !line.is_empty());
    let named = (draft.subject.as_deref()).filter(|subject| !subject.trim().is_empty());
    let named: String = (named.or(first).unwrap_or_default()).chars().take(TITLE).collect();
    let service = &draft.connection_name;
    match draft.kind {
        DraftKind::Mail => tf("Mail „{}“ an {}", &[&named, &draft.to.join(", ")]),
        _ => tf("„{}“ für {}", &[&named, service]),
    }
}

/// The drafts as the agent reads them, with whose content they hold.
pub(super) fn told(hub: &Hub) -> Result<(String, Marks), Refused> {
    let drafts = kept::with(hub, |kept| Ok(kept.drafts.read().drafts))?;
    let waits = |draft: &&Draft| matches!(draft.state, DraftState::Open | DraftState::Unclear);
    let earlier = drafts.iter().filter(|draft| !waits(draft)).take(EARLIER);
    let shown: Vec<&Draft> = drafts.iter().filter(waits).chain(earlier).collect();
    if shown.is_empty() {
        return Ok(("There is no draft.".to_owned(), Marks::default()));
    }
    let marks = shown
        .iter()
        .fold(Marks::default(), |marks, draft| marks.with(draft.marks));
    let text = serde_json::to_string_pretty(&shown).map_err(|error| error.to_string())?;
    Ok((foreign("the drafts", &text), marks))
}

/// Has the agent write a draft of its own anew.
pub(super) fn rewrite(hub: &Hub, run: &Run, arguments: &Value) -> Result<Answer, Refused> {
    let id = text(arguments, "draft");
    let written = during(hub, run, |kept| {
        let marks = kept.history.marks();
        let Some(draft) = kept.drafts.get(&id) else {
            return Ok(Err(Undone::Gone));
        };
        let of = |name: &str| arguments[name].as_str().map(str::to_owned);
        let to = arguments["to"].is_array().then(|| list(&arguments["to"]));
        let text = DraftText {
            // Only a mail has recipients.
            to: to
                .filter(|_| draft.kind == DraftKind::Mail)
                .unwrap_or_else(|| draft.to.clone()),
            subject: of("subject").or_else(|| draft.subject.clone()),
            text: of("text").unwrap_or_else(|| draft.text.clone()),
            arguments: draft.arguments.clone(),
        };
        let done = kept.drafts.write(&id, Hand::Agent { marks }, text, now());
        let title = kept.drafts.get(&id).map(title).unwrap_or_default();
        Ok(done.and_then(|()| drafted(kept, id.clone(), &title)))
    })?;
    written?;
    changed(hub);
    Ok(waits(&id))
}

/// What `read` gives for each of `files`, which it gets with the bytes that are left for it.
fn collected(
    files: &[String],
    mut read: impl FnMut(&str, u64) -> Result<(String, Vec<u8>), Refused>,
) -> Result<Vec<(String, Vec<u8>)>, Refused> {
    if files.len() > FILES {
        return Err(Undone::Files.into());
    }
    let mut room = BYTES;
    let mut all = Vec::new();
    for file in files {
        let (name, content) = read(file, room)?;
        room = room.saturating_sub(content.len() as u64);
        all.push((name, content));
    }
    Ok(all)
}

/// The file at `path` in a folder the user released to the agent, with `room` bytes at most.
fn released_file(hub: &Hub, path: &str, room: u64) -> Result<(String, Vec<u8>), Refused> {
    let folders = kept::with(hub, |kept| Ok(kept.sources.chosen().folders.clone()))?;
    let out = || {
        Refused::from(format!(
            "There is no file `{path}` in a folder the user released to you."
        ))
    };
    let real = Path::new(path).canonicalize().map_err(|_| out())?;
    let is_released = |folder: &PathBuf| real.starts_with(folder) && reading::refusal(hub, folder).is_none();
    if !folders.iter().any(is_released) || holds_credentials(&real) {
        return Err(out());
    }
    let read = enclosed(&real, room)?;
    // A link put in its place meanwhile would lead out of the folder.
    let is_same = Path::new(path).canonicalize().is_ok_and(|now| now == real);
    is_same.then_some(read).ok_or_else(out)
}

/// The file a client sent as `content` in Base64.
fn uploaded(name: &str, content: &str) -> Result<(String, Vec<u8>), Refusal> {
    let failed = |why: String| Refusal::coded(refusal::FAILED, why);
    if content.len() as u64 > BYTES.div_ceil(3) * 4 {
        return Err(failed(Undone::Files.to_string()));
    }
    let name = name_of(Path::new(name)).map_err(|why| failed(why.0))?;
    let content = STANDARD.decode(content).map_err(|why| failed(why.to_string()))?;
    Ok((name, content))
}

impl From<Explained> for Refused {
    fn from(why: Explained) -> Refused {
        why.0.into()
    }
}

/// The drafts as the user's app shows them.
pub(super) fn read(hub: &Hub) -> Result<Drafts, Refusal> {
    let may_change = hub.central().is_active();
    Ok(kept::where_any(hub, |kept| {
        if may_change {
            kept.drafts.prune(now())?;
        }
        Ok(kept.drafts.read())
    })
    .unwrap_or_default())
}

pub(super) fn attachment(hub: &Hub, id: &str, attachment: &str) -> Result<(String, Vec<u8>), Refusal> {
    kept::with(hub, |kept| Ok(kept.drafts.file(id, attachment)))?.map_err(|why| undone(&why))
}

/// Does what the user wants with the draft `id`, which they saw at `revision`.
pub(super) fn deed(hub: &Hub, (id, revision): (&str, u64), deed: DraftDeed) -> Result<(), Refusal> {
    let hand = Hand::User { revision };
    match deed {
        DraftDeed::Change { content } => alter(hub, |kept| kept.drafts.write(id, hand, content, now())),
        DraftDeed::Attach { name, content } => {
            let (name, content) = uploaded(&name, &content)?;
            alter(hub, |kept| kept.drafts.attach(id, hand, (&name, content), now()))
        }
        DraftDeed::Detach { attachment } => alter(hub, |kept| kept.drafts.detach(id, hand, &attachment, now())),
        DraftDeed::Discard {} => alter(hub, |kept| kept.drafts.discard(id, revision)),
        DraftDeed::Send {} => send(hub, id, revision),
        DraftDeed::Unknown => Err(Refusal::of(refusal::UNKNOWN)),
    }
}

/// Sends the draft `id` just as it stands at `revision`. How that ended shows on the draft.
fn send(hub: &Hub, id: &str, revision: u64) -> Result<(), Refusal> {
    if !hub.central().is_on() {
        return Err(Refusal::coded(refusal::FAILED, t("Die Zentrale ist ausgeschaltet.")));
    }
    let _admitted = hub.enter();
    let Some(letter) = alter(hub, |kept| kept.drafts.take(id, revision, now()))? else {
        return Ok(());
    };
    let sent = carry(hub, &letter);
    alter(hub, |kept| kept.drafts.settle(id, sent, now()))
}

/// Hands `letter` to its service.
fn carry(hub: &Hub, letter: &Letter) -> Sent {
    let draft = &letter.draft;
    let prepared = prepare(hub, letter);
    let (wanted, files) = match prepared {
        Ok(prepared) => prepared,
        Err(why) => return Sent::Not(why.0),
    };
    if wanted.mark() != letter.mark || target(&wanted) != draft.target {
        return Sent::Changed {
            target: target(&wanted),
            mark: wanted.mark(),
            note: t("Die Verbindung hat sich geändert, seit dieser Entwurf geschrieben wurde. Prüfe, wohin er geht, und sende ihn dann noch einmal.").to_owned(),
        };
    }
    let Some(desk) = hub.connectors().desk() else {
        return Sent::Not(String::new());
    };
    match desk.carry_out_with(&wanted, &files, t("Zentrale")) {
        Ok(outcome) if outcome.failed => Sent::Not(tf("Der Dienst hat abgelehnt: {}", &[&text_of(&outcome)])),
        Ok(_) => Sent::Done,
        Err(NotUsed::Unclear(why)) => Sent::Unclear(tf("Ob das ankam, ist unklar: {}", &[&why])),
        Err(why) => Sent::Not(words(&why)),
    }
}

/// The use that sends `letter`, as the service stands now, with its files.
fn prepare(hub: &Hub, letter: &Letter) -> Result<(Wanted, Vec<Enclosed>), Explained> {
    let draft = &letter.draft;
    let desk = hub.connectors().desk();
    let released = desk.ok_or_else(|| Refused::from("This server has no connectors."));
    let released = released.and_then(|desk| services::released(hub, desk));
    let released = released.map_err(|refused| Explained(refused.why))?;
    if !released.contains(&draft.connection) {
        let why = t(
            "Diese Verbindung ist für die Zentrale nicht mehr freigegeben oder nicht mehr da. Es wurde nichts gesendet.",
        );
        return Err(Explained(why.to_owned()));
    }
    let named = (&*draft.connection, &*draft.action);
    let wanted = services::prepared(hub, named, letter.arguments.clone(), draft.marks);
    let wanted = wanted.map_err(|why| Explained(words(&why)))?;
    as_draft(&wanted.used).map_err(|_| {
        Explained(t("Diese Aktion ist ausgeschaltet oder sendet nichts mehr. Es wurde nichts gesendet.").to_owned())
    })?;
    let mut files = Vec::new();
    for file in &draft.attachments {
        let (name, content) = attachment(hub, &draft.id, &file.id).map_err(|why| Explained(why.reason))?;
        files.push(Enclosed { name, content });
    }
    Ok((wanted, files))
}

/// Why nothing was sent, as the user reads it.
fn words(why: &NotUsed) -> String {
    match why {
        NotUsed::SignIn => t("Der Dienst verlangt eine neue Anmeldung. Es wurde nichts gesendet.").to_owned(),
        NotUsed::Refused(said) => tf("Der Dienst hat abgelehnt: {}", &[said]),
        NotUsed::NotReached(why) => tf("Der Dienst war nicht erreichbar, es wurde nichts gesendet: {}", &[why]),
        NotUsed::Arguments(why) => tf("So nimmt der Dienst das nicht an: {}", &[&why.to_string()]),
        why => tf("Es wurde nichts gesendet: {}", &[&why.to_string()]),
    }
}

/// The drafts as entries of the overview, those for chats of the Mac among them.
pub(super) fn waiting(hub: &Hub, central: &str) -> Vec<WaitingEntry> {
    let place = |id: &str| EntryPlace {
        workspace: central.to_owned(),
        project: t("Zentrale").to_owned(),
        draft: Some(id.to_owned()),
        ..EntryPlace::default()
    };
    let drafts = kept::where_any(hub, |kept| Ok(kept.drafts.waiting().cloned().collect::<Vec<_>>()));
    let drafts = drafts.unwrap_or_default().into_iter().map(|draft| WaitingEntry {
        id: format!("draft:{}", draft.id),
        why: match draft.state {
            DraftState::Unclear => WaitsFor::Unclear,
            _ => WaitsFor::Draft,
        },
        title: title(&draft),
        detail: draft.note.lines().next().unwrap_or_default().to_owned(),
        agent: None,
        since: Some(draft.at),
        place: place(&draft.id),
    });
    let replies = hub.mac_sources().drafts().clone();
    let replies = replies.into_iter().map(|reply| WaitingEntry {
        id: format!("draft:{}", reply.id),
        why: WaitsFor::Draft,
        title: super::mac::title(&reply),
        detail: String::new(),
        agent: None,
        since: None,
        place: place(&reply.id),
    });
    drafts.chain(replies).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_many_files_are_refused_unread_and_each_gets_the_bytes_that_are_left() {
        let files = |count: usize| vec!["f".to_owned(); count];
        let mut read = 0;
        let refused = collected(&files(FILES + 1), |_, _| {
            read += 1;
            Ok((String::new(), Vec::new()))
        });
        assert!(refused.is_err() && read == 0);
        let mut rooms = Vec::new();
        let all = collected(&files(3), |file, room| {
            rooms.push(room);
            Ok((file.to_owned(), vec![0; 5]))
        });
        assert_eq!(all.map_err(|why| why.why).expect("read").len(), 3);
        assert_eq!(rooms, [BYTES, BYTES - 5, BYTES - 10]);
    }

    #[test]
    fn an_upload_is_named_without_its_folders_and_a_broken_or_huge_one_refused() {
        assert_eq!(
            uploaded("/tmp/a.txt", "SGFsbG8=").unwrap(),
            ("a.txt".into(), b"Hallo".to_vec())
        );
        assert!(uploaded("a.txt", "%%").is_err() && uploaded("..", "SGFsbG8=").is_err());
        let huge = "A".repeat(usize::try_from(BYTES.div_ceil(3) * 4).unwrap() + 4);
        let refused = uploaded("a.txt", &huge).unwrap_err();
        assert_eq!(refused.reason, Undone::Files.to_string());
    }
}
