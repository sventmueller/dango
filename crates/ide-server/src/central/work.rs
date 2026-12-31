//! Work the central agent hands to coding agents (docs/phase-43.md, E626). The user's own last words go out at once
//! where they typed them and they name the project or were said for it; the server judges that by the text. All else
//! becomes a card.

use std::path::PathBuf;

use ide_central::wire::{Card, CardAsk, CardState, Marks, ProjectRef, Said, TalkEntry, Task, TaskState, Way, WorkFile};
use ide_central::words::{Called, is_verbatim, named};
use ide_wire::Refusal;
use splat_i18n::{t, tf};

use super::kept::{self, Run, during};
use super::tools::{Answer, Refused};
use super::{BOTH, attached, cards, gather, projects_of, rights_of};
use crate::automation_book::now;
use crate::hub::Hub;
use crate::sessions;
use crate::tabs::Workspace;
use crate::tools::for_central::{self, NotGiven, Order};

/// A visible project in which agents may work.
pub(super) struct Place {
    pub(super) project: ProjectRef,
    pub(super) folder: PathBuf,
    /// The agents that can start there, by id and name.
    agents: Vec<(String, String)>,
    /// The agent of its newest thread, which counts as the usual one.
    usual: Option<String>,
}

fn reference(workspace: &Workspace) -> ProjectRef {
    ProjectRef {
        workspace: workspace.id.clone(),
        name: workspace.name.clone(),
        path: workspace.path.clone(),
    }
}

/// The projects it sees.
fn visible(hub: &Hub) -> Result<Vec<Workspace>, Refused> {
    let mut projects = projects_of(hub);
    let book = hub.central().book().map_err(|why| why.reason)?;
    projects.retain(|project| book.sees(&project.id, &project.folder));
    Ok(projects)
}

/// The visible project with the id `workspace`, as `Err` says to the user why it is out of reach.
pub(super) fn visible_one(hub: &Hub, workspace: &str) -> Result<ProjectRef, Refused> {
    let projects = visible(hub)?;
    let found = projects.iter().find(|project| project.id == workspace);
    found
        .map(reference)
        .ok_or_else(|| Refused::from(t("Dieses Projekt sieht die Zentrale nicht.")))
}

pub(super) fn place(hub: &Hub, workspace: &str) -> Result<Place, Refused> {
    let project = (visible(hub)?.into_iter()).find(|project| project.id == workspace);
    let project = project.ok_or_else(|| Refused::from(t("Dieses Projekt sieht die Zentrale nicht.")))?;
    if !project.trusted {
        return Err(tf(
            "Dem Ordner von „{}“ vertraust du noch nicht. Öffne das Projekt und vertraue ihm, dann kann dort ein Agent arbeiten.",
            &[&project.name],
        ).into());
    }
    let agents = sessions::running(hub.agents());
    let agents =
        agents.ok_or_else(|| Refused::from(t("Der Server antwortet gerade nicht. Versuche es noch einmal.")))?;
    let shown = gather::projects(hub, &agents).map_err(|why| why.reason)?;
    let offered = shown.into_iter().find(|(shown, _)| shown.id == project.id);
    let offered = offered
        .map(|(shown, _)| shown.shown.agents)
        .unwrap_or_default()
        .into_iter();
    let agents: Vec<(String, String)> = offered
        .filter(|agent| for_central::can_start(&agent.id))
        .map(|agent| (agent.id, agent.name))
        .collect();
    let is_offered = |agent: &&String| agents.iter().any(|(id, _)| id == *agent);
    let mut threads = project.tabs.iter().rev().filter_map(|tab| tab.agent.as_ref());
    Ok(Place {
        project: reference(&project),
        usual: threads.find(is_offered).cloned(),
        folder: project.folder,
        agents,
    })
}

impl Place {
    /// The id and name of the agent `wanted`, or of the usual one.
    pub(super) fn agent(&self, wanted: Option<&str>) -> Result<(String, String), Refused> {
        let usual = || self.usual.as_deref().or(self.agents.first().map(|(id, _)| id.as_str()));
        let id = wanted.or_else(usual);
        let found = self.agents.iter().find(|(agent, _)| Some(agent.as_str()) == id);
        found.cloned().ok_or_else(|| match wanted {
            Some(agent) => tf("Den Agenten „{}“ gibt es in diesem Projekt nicht.", &[agent]).into(),
            None => t("In diesem Projekt lässt sich kein Agent starten.").into(),
        })
    }
}

/// The visible projects the agent may mean by `wanted`, an id or a name.
fn meant(hub: &Hub, wanted: &str) -> Result<Vec<Workspace>, Refused> {
    let projects = visible(hub)?;
    if let Some(found) = projects.iter().find(|project| project.id == wanted) {
        return Ok(vec![found.clone()]);
    }
    let name = wanted.trim().to_lowercase();
    let found: Vec<Workspace> = (projects.iter())
        .filter(|project| project.name.trim().to_lowercase() == name)
        .cloned()
        .collect();
    if found.is_empty() {
        let names: Vec<&str> = projects.iter().map(|project| project.name.as_str()).collect();
        return Err(format!("You see no project `{wanted}`. You see: {}.", names.join(", ")).into());
    }
    Ok(found)
}

/// What the text says of an instruction for a project.
#[derive(Debug, PartialEq, Eq)]
enum Judged {
    /// The user's own last words, this entry, meant for just this project.
    Said(u64),
    /// Theirs too, but several projects have the name they called.
    Several(Vec<String>),
    /// Somebody else's words, or for a project they did not name.
    Written,
}

/// An instruction as the server took it apart.
struct Told {
    judged: Judged,
    /// Whose content the agent had before it, and what goes along holds.
    marks: Marks,
    files: Vec<WorkFile>,
}

/// Judges `text` for `workspace` with the files the agent `names`. Those of the user's own last words go along with them
/// in any case; others are the agent's choice, which the user has to see.
fn judge(hub: &Hub, run: &Run, workspace: &str, (text, names): (&str, &[String])) -> Result<Told, Refused> {
    // Also those it does not see: their names must not lead to another project.
    let called: Vec<Called> = (projects_of(hub).into_iter())
        .map(|project| Called {
            workspace: project.id,
            name: project.name,
        })
        .collect();
    let told = during(hub, run, |kept| {
        let marks = kept.history.marks();
        let mut files = match attached::named(kept, names)? {
            Ok(files) => files,
            Err(why) => return Ok(Err(why)),
        };
        let said = kept.history.last_input().filter(|said| is_verbatim(text, &said.text));
        let Some(said) = said else {
            return Ok(Ok((Judged::Written, marks, files)));
        };
        let is_theirs = files.iter().all(|file| said.files.contains(file));
        files.retain(|file| !said.files.contains(file));
        files.splice(..0, said.files.iter().cloned());
        // Said once, it goes to a project once.
        let is_given = kept.history.before_it().iter().any(|entry| {
            matches!(&entry.said, Said::Task(task) if task.from == Some(said.id) && task.project.workspace == workspace)
        });
        let judged = match &said.project {
            _ if is_given || !is_theirs => Judged::Written,
            Some(picked) if picked.workspace == workspace => Judged::Said(said.id),
            Some(_) => Judged::Written,
            None => match named(&said.text, &called).as_slice() {
                [only] if matches!(only.as_slice(), [id] if id == workspace) => Judged::Said(said.id),
                [several] if several.iter().any(|id| id == workspace) => Judged::Several(several.clone()),
                _ => Judged::Written,
            },
        };
        // A transcript may be wrong, so what was spoken waits until the user heard it and said yes.
        let judged = match judged {
            Judged::Said(_) if said.spoken => Judged::Written,
            judged => judged,
        };
        Ok(Ok((judged, marks, files)))
    })?;
    let (judged, marks, files) = told?;
    attached::fit(&files)?;
    let marks = if files.is_empty() { marks } else { marks.with(BOTH) };
    Ok(Told { judged, marks, files })
}

/// What a card asks for: a new thread in one of `fits`, or one more message to the thread of `tab`.
struct Wanted<'a> {
    fits: Vec<ProjectRef>,
    agent: (String, String),
    thread: Option<(&'a str, String, Way)>,
    text: &'a str,
    marks: Marks,
    files: Vec<WorkFile>,
}

fn put_card(hub: &Hub, run: &Run, wanted: Wanted<'_>) -> Result<Answer, Refused> {
    if wanted.text.trim().is_empty() || wanted.text.chars().count() > cards::TEXT {
        return Err(format!("An instruction has 1 to {} characters.", cards::TEXT).into());
    }
    let tab = wanted.thread.as_ref().map(|(tab, ..)| *tab);
    let mode = for_central::mode(hub, &wanted.agent.0, tab);
    let title = tab
        .and_then(|tab| for_central::standing(hub, tab))
        .map(|standing| standing.title);
    let (project, fits) = match wanted.fits.as_slice() {
        [only] => (Some(only.clone()), Vec::new()),
        _ => (None, wanted.fits),
    };
    let several = project.is_none();
    let (thread, way) = match wanted.thread {
        Some((_, thread, way)) => (Some(thread), way),
        None => (None, Way::Start),
    };
    let card = Card {
        state: CardState::Open,
        revision: 1,
        ask: CardAsk::Work {
            project,
            fits,
            agent: wanted.agent.0,
            agent_name: wanted.agent.1,
            mode,
            thread,
            title: title.unwrap_or_default(),
            way,
            text: wanted.text.trim().to_owned(),
            files: wanted.files,
        },
        marks: wanted.marks,
        note: String::new(),
    };
    cards::put(hub, run, card)?;
    let text = if several {
        "Several projects have this name, so a card asks the user which one they mean. Nothing started yet; do not repeat it."
    } else {
        "A card shows this to the user, who agrees, changes or discards it. Nothing was sent yet; do not repeat it."
    };
    Ok(Answer {
        text: text.to_owned(),
        marks: Marks::default(),
        step: None,
    })
}

/// Starts an agent on `text` in the project the agent calls `wanted`, or has a card ask the user.
pub(super) fn give(
    hub: &Hub,
    run: &Run,
    (wanted, agent): (&str, Option<&str>),
    (text, names): (&str, &[String]),
) -> Result<Answer, Refused> {
    let meant = meant(hub, wanted)?;
    let first = meant.first().ok_or("You see no such project.")?;
    let place = place(hub, &first.id)?;
    let chosen = place.agent(agent)?;
    let _alone = cards::deciding(hub);
    let Told { judged, marks, files } = judge(hub, run, &first.id, (text, names))?;
    let card = |fits: Vec<ProjectRef>| Wanted {
        fits,
        agent: chosen.clone(),
        thread: None,
        text,
        marks,
        files: files.clone(),
    };
    if let Judged::Several(ids) = &judged {
        let fits = visible(hub)?.into_iter().filter(|project| ids.contains(&project.id));
        return put_card(hub, run, card(fits.map(|project| reference(&project)).collect()));
    }
    let Judged::Said(from) = judged else {
        return put_card(hub, run, card(meant.iter().map(reference).collect()));
    };
    let _admitted = hub.enter();
    let order = Order {
        text,
        files: attached::handed(hub, &files)?,
        marks: rights_of(marks),
        counts: &|| hub.central().talking.is_latest(run),
    };
    let given = for_central::start(hub, &chosen.0, &place.folder, &order);
    note(hub, run, given, (place.project, chosen.1), (text, from))
}

/// Notes what became of an instruction that went out without a card.
fn note(
    hub: &Hub,
    run: &Run,
    given: Result<for_central::Given, NotGiven>,
    (project, agent): (ProjectRef, String),
    (text, from): (&str, u64),
) -> Result<Answer, Refused> {
    let given = given.map_err(|why| match why {
        NotGiven::Full => {
            "Three of your threads work already. Tell the user; it can start once one of them is done.".to_owned()
        }
        NotGiven::Not(why) => why,
        NotGiven::Unclear(why) => format!("Nobody knows whether it was sent, so do not repeat it: {why}"),
    })?;
    let thread = given.thread.clone();
    let entry = Said::Task(Task {
        project,
        thread: given.thread,
        tab: given.tab,
        agent,
        title: String::new(),
        state: TaskState::Running,
        line: String::new(),
        text: text.to_owned(),
        from: Some(from),
    });
    during(hub, run, |kept| kept.history.add(entry, now()))?;
    Ok(Answer {
        text: format!("Sent word for word. The thread is {thread}; the overview shows how it goes on."),
        marks: Marks::default(),
        step: None,
    })
}

/// The tab of its thread `thread`, which it may have had another name in before a restart.
pub(super) fn tab_of(hub: &Hub, thread: &str) -> Result<String, Refused> {
    if let Some(tab) = for_central::tab_of(hub, thread) {
        return Ok(tab);
    }
    let known = kept::with(hub, |kept| {
        let mut known = None;
        for id in kept.history.follows() {
            if let Some(Said::Task(task)) = kept.history.get(id)?.map(|entry| entry.said)
                && task.thread == thread
            {
                known = Some(task.tab);
            }
        }
        Ok(known)
    });
    let known = known.map_err(|why| why.reason)?;
    known
        .filter(|tab| for_central::led(hub, tab).is_some())
        .ok_or_else(|| Refused::from(t("Der Thread ist nicht mehr offen.")))
}

/// Writes `text` on to its thread `thread`, or has a card ask the user.
pub(super) fn go_on(hub: &Hub, run: &Run, thread: &str, (text, names): (&str, &[String])) -> Result<Answer, Refused> {
    let tab = tab_of(hub, thread).map_err(|_| "You started no open thread with this id.".to_owned())?;
    let (workspace, kept_tab) = for_central::led(hub, &tab).ok_or("You started no open thread with this id.")?;
    let place = place(hub, &workspace.id)?;
    let agent = kept_tab.agent.clone().unwrap_or_default();
    let agent = (agent.clone(), ide_server_cloud::catalogue::name(&agent));
    let _alone = cards::deciding(hub);
    let Told { judged, marks, files } = judge(hub, run, &workspace.id, (text, names))?;
    let Judged::Said(from) = judged else {
        let is_running = for_central::standing(hub, &tab).is_some_and(|standing| standing.state.is_some());
        let way = if is_running { Way::Send } else { Way::Resume };
        let wanted = Wanted {
            fits: vec![place.project],
            agent,
            thread: Some((&tab, thread.to_owned(), way)),
            text,
            marks,
            files,
        };
        return put_card(hub, run, wanted);
    };
    let _admitted = hub.enter();
    let order = Order {
        text,
        files: attached::handed(hub, &files)?,
        marks: rights_of(marks),
        counts: &|| hub.central().talking.is_latest(run),
    };
    let given = for_central::go_on(hub, &tab, &order);
    note(hub, run, given, (place.project, agent.1), (text, from))
}

/// Whether the user hides the project from it that `task` goes on in; `seen` are those it sees.
fn is_hidden(hub: &Hub, seen: &[Workspace], task: &Task) -> bool {
    let place = for_central::led(hub, &task.tab).map(|(workspace, _)| workspace.id);
    let place = place.as_ref().unwrap_or(&task.project.workspace);
    !seen.iter().any(|project| project.id == *place)
}

/// `entries` as the agent may read them now: without how work goes on in a project the user hid from it since.
pub(super) fn readable(hub: &Hub, mut entries: Vec<TalkEntry>) -> Result<Vec<TalkEntry>, Refusal> {
    let seen = visible(hub)?;
    for entry in &mut entries {
        if let Said::Task(task) = &mut entry.said
            && is_hidden(hub, &seen, task)
        {
            task.title.clear();
            "The user does not show you this project any more.".clone_into(&mut task.line);
        }
    }
    Ok(entries)
}

/// Brings the work it gave in projects it sees up to date, by no more than what the server knows of the threads.
pub(super) fn follow(hub: &Hub) {
    if !hub.central().is_active() {
        return;
    }
    let tasks = kept::where_any(hub, |kept| {
        let mut tasks = Vec::new();
        for id in kept.history.follows() {
            if let Some(Said::Task(task)) = kept.history.get(id)?.map(|entry| entry.said) {
                tasks.push((id, task));
            }
        }
        Ok(tasks)
    });
    let tasks = tasks.unwrap_or_default();
    if tasks.is_empty() {
        return;
    }
    let seen = match visible(hub) {
        Ok(seen) => seen,
        Err(why) => return ide_core::diag::report("which projects the central agent sees", why.why),
    };
    // Of a thread that is gone only this is noted, so its project may be hidden.
    let may_follow = |task: &Task| for_central::led(hub, &task.tab).is_none() || !is_hidden(hub, &seen, task);
    // The threads are asked while the conversation is free, as they may take a while to answer.
    let changed: Vec<(u64, Task, Task)> = (tasks.into_iter())
        .filter(|(_, task)| may_follow(task))
        .filter_map(|(id, task)| {
            let now = as_it_stands(hub, &task);
            (now != task).then_some((id, task, now))
        })
        .collect();
    if changed.is_empty() {
        return;
    }
    let noted = kept::with(hub, |kept| {
        for (id, was, task) in changed {
            kept.history.change(id, |said| {
                // Another look may have been faster and know more.
                if matches!(said, Said::Task(now) if *now == was) {
                    *said = Said::Task(task);
                }
            })?;
        }
        Ok(())
    });
    if let Err(why) = noted {
        ide_core::diag::report("noting how work goes on", why.reason);
    }
}

fn as_it_stands(hub: &Hub, task: &Task) -> Task {
    let Some(standing) = for_central::standing(hub, &task.tab) else {
        return Task {
            state: TaskState::Closed,
            ..task.clone()
        };
    };
    let (state, line) = match standing.state {
        Some(state) => (state, standing.line),
        // It rests since the server ended or its agent did, in the middle of the work or after it.
        None if matches!(task.state, TaskState::Running | TaskState::Waits) => {
            (TaskState::Failed, t("Der Thread wurde unterbrochen.").to_owned())
        }
        None => (task.state, task.line.clone()),
    };
    Task {
        state,
        line,
        thread: standing.thread.unwrap_or_else(|| task.thread.clone()),
        title: standing.title,
        ..task.clone()
    }
}
