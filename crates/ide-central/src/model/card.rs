//! The cards of the conversation: what one shows, what the user wrote on it, and what a click asks of the server. A
//! click only ever sends what the card shows at that moment (docs/phase-43.md, E626).

use splat_i18n::{t, tf};

use crate::wire::{Call, Card, CardAsk, CardState, ProjectRef, Task, TaskState, Way};

/// A labelled row of a card.
pub type Row = (&'static str, String);

/// What became of a card the user no longer decides on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// The name of an SF Symbol.
    pub symbol: &'static str,
    pub text: String,
    pub fails: bool,
}

/// A card as it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    /// What it is about, which VoiceOver reads first.
    pub title: String,
    /// Below the project, whose row the view makes itself where the user has to choose one.
    pub rows: Vec<Row>,
    /// The button that agrees.
    pub agree: &'static str,
    /// None while the card waits for the user.
    pub outcome: Option<Outcome>,
}

impl Face {
    pub fn of(card: &Card) -> Face {
        let (title, rows, agree) = match &card.ask {
            CardAsk::Work {
                agent_name,
                mode,
                title,
                way,
                files,
                ..
            } => {
                let mut rows = vec![(t("Agent"), agent_name.clone()), (t("Modus"), mode.clone())];
                if !title.is_empty() && *way != Way::Start {
                    rows.insert(0, (t("Thread"), title.clone()));
                }
                let names: Vec<&str> = files.iter().map(|file| file.file.name.as_str()).collect();
                rows.push((t("Anhänge"), names.join(", ")));
                rows.retain(|(_, value)| !value.is_empty());
                let agree = if *way == Way::Start {
                    t("Agent starten")
                } else {
                    t("Anweisung senden")
                };
                let title = if *way == Way::Start {
                    t("Neuer Auftrag")
                } else {
                    t("Anweisung an einen Thread")
                };
                (title.to_owned(), rows, agree)
            }
            CardAsk::Search {
                connection,
                action,
                target,
                ..
            } => {
                let rows = vec![
                    (t("Dienst"), connection.clone()),
                    (t("Aktion"), action.clone()),
                    (t("Empfänger"), target.clone()),
                ];
                (tf("Suche in {}", &[connection]), rows, t("Suche senden"))
            }
            CardAsk::Calendar { question, .. } => (question.clone(), Vec::new(), t("Eintragen")),
            CardAsk::Unknown => (
                t("Dieser Eintrag braucht eine neuere Version der App.").to_owned(),
                Vec::new(),
                "",
            ),
        };
        Face {
            title,
            rows,
            agree,
            outcome: outcome(card),
        }
    }
}

fn outcome(card: &Card) -> Option<Outcome> {
    let done = match &card.ask {
        CardAsk::Work { way: Way::Start, .. } => t("Agent gestartet"),
        CardAsk::Search { .. } => t("Suche gesendet"),
        CardAsk::Calendar { .. } => t("Eingetragen"),
        _ => t("Anweisung gesendet"),
    };
    let (symbol, text, fails) = match card.state {
        CardState::Open => return None,
        CardState::Taken => ("arrow.up.circle", t("Wird ausgeführt …"), false),
        CardState::Done => ("checkmark.circle", done, false),
        CardState::Failed => ("exclamationmark.triangle", t("Nicht ausgeführt"), true),
        CardState::Discarded => ("xmark.circle", t("Verworfen"), false),
        CardState::Unclear => (
            "questionmark.circle",
            t("Unklar, ob es ausgeführt wurde. Sieh im Projekt nach, bevor du es wiederholst."),
            false,
        ),
        CardState::Unknown => (
            "questionmark.square.dashed",
            t("Dieser Eintrag braucht eine neuere Version der App."),
            false,
        ),
    };
    Some(Outcome {
        symbol,
        text: text.to_owned(),
        fails,
    })
}

/// What the labelled rows of a card show, by which a view knows whether to draw them anew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub face: Face,
    /// The project it is for and those to choose from, whole, as two can have the same name.
    project: Option<ProjectRef>,
    fits: Vec<ProjectRef>,
}

impl Head {
    pub fn of(card: &Card, draft: &Draft) -> Head {
        let project = match &card.ask {
            CardAsk::Work { project, .. } => project.clone(),
            _ => None,
        };
        Head {
            face: Face::of(card),
            project,
            fits: draft.fits.clone(),
        }
    }
}

/// The text the user has before them on an open card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// The words of the user, or the server's while they changed nothing.
    pub text: String,
    /// What the server's card said when the user began to change it.
    base: String,
    /// The projects to choose from, which the server forgets once one is chosen.
    pub fits: Vec<ProjectRef>,
}

fn text_of(card: &Card) -> &str {
    match &card.ask {
        CardAsk::Work { text, .. } | CardAsk::Calendar { text, .. } => text,
        CardAsk::Search { arguments, .. } => arguments,
        CardAsk::Unknown => "",
    }
}

impl Draft {
    pub fn of(card: &Card) -> Draft {
        let fits = match &card.ask {
            CardAsk::Work { fits, .. } => fits.clone(),
            _ => Vec::new(),
        };
        Draft {
            text: text_of(card).to_owned(),
            base: text_of(card).to_owned(),
            fits,
        }
    }

    fn is_edited(&self) -> bool {
        self.text.trim() != self.base.trim()
    }

    /// Follows the server's card: its new text shows unless the user is changing the old one.
    pub fn follow(&mut self, card: &Card) {
        let now = text_of(card);
        if !self.is_edited() || self.text.trim() == now.trim() {
            now.clone_into(&mut self.text);
            now.clone_into(&mut self.base);
        }
        if let CardAsk::Work { fits, .. } = &card.ask
            && !fits.is_empty()
        {
            self.fits.clone_from(fits);
        }
    }

    /// Whether the card got another text elsewhere while the user was changing this one.
    pub fn is_outrun(&self, card: &Card) -> bool {
        self.base.trim() != text_of(card).trim()
    }

    /// Takes the server's text in place of the user's.
    pub fn give_up(&mut self, card: &Card) {
        text_of(card).clone_into(&mut self.text);
        text_of(card).clone_into(&mut self.base);
    }

    /// Whether the user may agree to `card` with this text now.
    pub fn may_go(&self, card: &Card) -> bool {
        let is_known = match &card.ask {
            CardAsk::Work { project, way, .. } => project.is_some() && *way != Way::Unknown,
            CardAsk::Search { .. } | CardAsk::Calendar { .. } => true,
            CardAsk::Unknown => false,
        };
        card.state == CardState::Open && is_known && !self.text.trim().is_empty()
    }

    /// What the click on the agreeing button asks first: that the card takes the user's text, or that it goes.
    pub fn agree(&self, id: u64, card: &Card) -> Option<Call> {
        if !self.may_go(card) {
            return None;
        }
        if self.text.trim() == text_of(card).trim() {
            return Some(answer(id, card, true));
        }
        let CardAsk::Work {
            project: Some(project), ..
        } = &card.ask
        else {
            return None;
        };
        self.change(id, card, &project.workspace)
    }

    /// The card with this text in `project`.
    pub fn change(&self, id: u64, card: &Card, project: &str) -> Option<Call> {
        let CardAsk::Work { agent, .. } = &card.ask else {
            return None;
        };
        Some(Call::ChangeCard {
            card: id,
            revision: card.revision,
            text: self.text.clone(),
            project: project.to_owned(),
            agent: agent.clone(),
        })
    }

    /// What follows once the server took the user's text: that the card goes, if `now` it shows this text and
    /// otherwise all that `seen` did when the user clicked.
    pub fn agree_after(&self, id: u64, seen: &Card, now: &Card) -> Option<Call> {
        let same_text = text_of(now).trim() == self.text.trim();
        let is_same =
            same_text && now.state == CardState::Open && Face::of(now) == Face::of(seen) && place(now) == place(seen);
        is_same.then(|| answer(id, now, true))
    }
}

/// Where a card sends its text, by ids.
fn place(card: &Card) -> Option<(Option<&str>, &str, Option<&str>)> {
    match &card.ask {
        CardAsk::Work {
            project, agent, thread, ..
        } => Some((
            project.as_ref().map(|project| project.workspace.as_str()),
            agent,
            thread.as_deref(),
        )),
        _ => None,
    }
}

/// The user's decision on `card` as it shows now.
pub fn answer(id: u64, card: &Card, go: bool) -> Call {
    Call::AnswerCard {
        card: id,
        revision: card.revision,
        go,
        spoken: false,
    }
}

/// A project as a menu names it, with its folder where another in `among` has the same name.
pub fn project_title(project: &ProjectRef, among: &[ProjectRef]) -> String {
    let same = among.iter().filter(|other| other.name == project.name).count();
    if same > 1 && !project.path.is_empty() {
        format!("{} ({})", project.name, project.path)
    } else {
        project.name.clone()
    }
}

/// A task as its card shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskFace {
    /// The name of an SF Symbol.
    pub symbol: &'static str,
    pub title: String,
    /// Project, agent and state.
    pub below: String,
    /// What it said or does last; may be empty.
    pub line: String,
    pub fails: bool,
    /// Whether its thread can still be opened.
    pub opens: bool,
}

impl TaskFace {
    pub fn of(task: &Task) -> TaskFace {
        let state = match task.state {
            TaskState::Running => t("arbeitet"),
            TaskState::Waits => t("wartet auf dich"),
            TaskState::Failed => t("fehlgeschlagen"),
            TaskState::Done => t("fertig"),
            TaskState::Closed => t("geschlossen"),
            TaskState::Unknown => "",
        };
        let fails = task.state == TaskState::Failed;
        let title = if task.title.trim().is_empty() {
            task.text.trim().lines().next().unwrap_or_default().to_owned()
        } else {
            task.title.clone()
        };
        let parts = [task.project.name.as_str(), &task.agent, state].into_iter();
        TaskFace {
            symbol: if fails { "exclamationmark.triangle" } else { "sparkles" },
            title,
            below: parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · "),
            line: task.line.trim().to_owned(),
            fails,
            opens: task.state != TaskState::Closed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Marks;

    fn project(id: &str, name: &str) -> ProjectRef {
        ProjectRef {
            workspace: id.into(),
            name: name.into(),
            path: format!("~/{id}"),
        }
    }

    fn work(revision: u64, text: &str, project: Option<ProjectRef>) -> Card {
        Card {
            state: CardState::Open,
            revision,
            ask: CardAsk::Work {
                fits: Vec::new(),
                project,
                agent: "claude".into(),
                agent_name: "Claude".into(),
                mode: "Fragen".into(),
                thread: None,
                title: String::new(),
                way: Way::Start,
                text: text.into(),
                files: Vec::new(),
            },
            marks: Marks::default(),
            note: String::new(),
        }
    }

    fn shop() -> Option<ProjectRef> {
        Some(project("p", "shop"))
    }

    #[test]
    fn an_unchanged_card_goes_as_it_shows() {
        let card = work(3, "Look at it", shop());
        let draft = Draft::of(&card);
        let expected = Call::AnswerCard {
            card: 7,
            revision: 3,
            go: true,
            spoken: false,
        };
        assert_eq!(draft.agree(7, &card), Some(expected));
    }

    #[test]
    fn a_changed_text_is_on_the_card_before_it_goes() {
        let card = work(3, "Look at it", shop());
        let mut draft = Draft::of(&card);
        draft.text = "Look at it, no push".into();
        let Some(Call::ChangeCard { revision, text, .. }) = draft.agree(7, &card) else {
            panic!("it is changed first");
        };
        assert_eq!((revision, text.as_str()), (3, "Look at it, no push"));
        let now = work(4, "Look at it, no push", shop());
        assert_eq!(draft.agree_after(7, &card, &now), Some(answer(7, &now, true)));
    }

    #[test]
    fn a_card_that_shows_anything_else_after_the_change_waits_for_another_click() {
        let card = work(3, "a", shop());
        let mut draft = Draft::of(&card);
        draft.text = "b".into();
        let elsewhere = work(5, "c", shop());
        assert_eq!(draft.agree_after(7, &card, &elsewhere), None);
        let mut freer = work(4, "b", shop());
        if let CardAsk::Work { mode, .. } = &mut freer.ask {
            *mode = "Alles".into();
        }
        assert_eq!(draft.agree_after(7, &card, &freer), None);
        assert_eq!(
            draft.agree_after(7, &card, &work(4, "b", Some(project("q", "shop")))),
            None
        );
        let settled = Card {
            state: CardState::Discarded,
            ..work(4, "b", shop())
        };
        assert_eq!(draft.agree_after(7, &card, &settled), None);
    }

    #[test]
    fn without_a_project_or_a_text_and_once_settled_nothing_goes() {
        let open = work(1, "a", None);
        assert_eq!(Draft::of(&open).agree(7, &open), None);
        let blank = work(1, " ", shop());
        assert_eq!(Draft::of(&blank).agree(7, &blank), None);
        let done = Card {
            state: CardState::Done,
            ..work(1, "a", shop())
        };
        assert_eq!(Draft::of(&done).agree(7, &done), None);
        assert!(Face::of(&done).outcome.is_some_and(|outcome| !outcome.fails));
        assert_eq!(Face::of(&open).outcome, None);
    }

    #[test]
    fn a_text_changed_elsewhere_shows_unless_the_user_is_writing() {
        let mut draft = Draft::of(&work(1, "a", shop()));
        let changed = work(2, "b", shop());
        draft.follow(&changed);
        assert_eq!((draft.text.as_str(), draft.is_outrun(&changed)), ("b", false));
        draft.text = "mine".into();
        let again = work(3, "c", shop());
        draft.follow(&again);
        assert_eq!((draft.text.as_str(), draft.is_outrun(&again)), ("mine", true));
        draft.give_up(&again);
        assert_eq!((draft.text.as_str(), draft.is_outrun(&again)), ("c", false));
    }

    #[test]
    fn the_projects_to_choose_from_stay_after_one_was_chosen() {
        let mut asks = work(1, "a", None);
        if let CardAsk::Work { fits, .. } = &mut asks.ask {
            *fits = vec![project("p", "shop"), project("q", "shop")];
        }
        let mut draft = Draft::of(&asks);
        draft.follow(&work(2, "a", shop()));
        let titles: Vec<_> = (draft.fits.iter()).map(|one| project_title(one, &draft.fits)).collect();
        assert_eq!(titles, ["shop (~/p)", "shop (~/q)"]);
        assert_eq!(project_title(&project("p", "shop"), &[]), "shop");
    }

    #[test]
    fn another_project_of_the_same_name_has_the_rows_drawn_anew() {
        let card = |id: &str| {
            let mut card = work(1, "a", Some(project(id, "shop")));
            if let CardAsk::Work { fits, .. } = &mut card.ask {
                *fits = vec![project("p", "shop"), project("q", "shop")];
            }
            card
        };
        let (first, second) = (card("p"), card("q"));
        let draft = Draft::of(&first);
        assert_eq!(Face::of(&first), Face::of(&second), "they read the same");
        assert_ne!(Head::of(&first, &draft), Head::of(&second, &draft));
        let mut others = draft.clone();
        others.fits.remove(0);
        assert_ne!(Head::of(&first, &draft), Head::of(&first, &others));
        assert_eq!(Head::of(&first, &draft), Head::of(&card("p"), &draft));
    }

    #[test]
    fn a_task_says_project_agent_and_state() {
        let task = Task {
            project: project("p", "shop"),
            thread: "t".into(),
            tab: "x".into(),
            agent: "Claude".into(),
            title: String::new(),
            state: TaskState::Waits,
            line: " Which one? ".into(),
            text: "Check the login\nand more".into(),
            from: None,
        };
        let face = TaskFace::of(&task);
        assert_eq!(face.title, "Check the login");
        assert_eq!(face.below, format!("shop · Claude · {}", t("wartet auf dich")));
        assert_eq!(
            (face.line.as_str(), face.fails, face.opens),
            ("Which one?", false, true)
        );
    }

    #[test]
    fn a_card_names_the_files_that_go_along() {
        use crate::wire::{DraftAttachment, WorkFile};
        let mut card = work(1, "Look", shop());
        let rows = Face::of(&card).rows.len();
        if let CardAsk::Work { files, .. } = &mut card.ask {
            files.extend(["a.png", "b.pdf"].map(|name| WorkFile {
                entry: 1,
                file: DraftAttachment {
                    id: name.into(),
                    name: name.into(),
                    size: 1,
                },
            }));
        }
        let face = Face::of(&card);
        assert_eq!(face.rows.len(), rows + 1);
        assert_eq!(face.rows.last(), Some(&(t("Anhänge"), "a.png, b.pdf".to_owned())));
    }
}
