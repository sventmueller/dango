//! What the user picks in the sheet of a question request, and the answers that makes, without UIKit.

use ide_companion::{Asked, Request};
use splat_i18n::{t, tf};

/// The options picked and the own words typed for each question of a request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Picks {
    chosen: Vec<Vec<usize>>,
    own: Vec<String>,
}

impl Picks {
    pub(crate) fn new(questions: &[Asked]) -> Self {
        Self {
            chosen: vec![Vec::new(); questions.len()],
            own: vec![String::new(); questions.len()],
        }
    }

    /// Picks option `option` of question `question`, or drops it again where several may be picked; one option
    /// alone replaces the own words, as the Mac's card sends one or the other.
    pub(crate) fn toggle(&mut self, questions: &[Asked], question: usize, option: usize) {
        let (Some(asked), Some(chosen)) = (questions.get(question), self.chosen.get_mut(question)) else {
            return;
        };
        if option >= asked.options.len() {
            return;
        }
        if asked.multi {
            match chosen.iter().position(|o| *o == option) {
                Some(at) => {
                    chosen.remove(at);
                }
                None => chosen.push(option),
            }
        } else {
            *chosen = vec![option];
            if let Some(own) = self.own.get_mut(question) {
                own.clear();
            }
        }
    }

    /// Takes `text` as the own words for question `question`; where one option alone counts, typing drops it.
    pub(crate) fn type_own(&mut self, questions: &[Asked], question: usize, text: &str) {
        let Some(own) = self.own.get_mut(question) else { return };
        text.clone_into(own);
        let single = questions.get(question).is_some_and(|asked| !asked.multi);
        if single
            && !text.trim().is_empty()
            && let Some(chosen) = self.chosen.get_mut(question)
        {
            chosen.clear();
        }
    }

    pub(crate) fn picked(&self, question: usize, option: usize) -> bool {
        self.chosen.get(question).is_some_and(|chosen| chosen.contains(&option))
    }

    pub(crate) fn own(&self, question: usize) -> &str {
        self.own.get(question).map_or("", String::as_str)
    }

    /// The answer to each question: the labels picked in the order the question lists them, then the own words,
    /// joined as the Mac's card joins them; `None` while a question has neither.
    pub(crate) fn answers(&self, questions: &[Asked]) -> Option<Vec<String>> {
        questions
            .iter()
            .enumerate()
            .map(|(n, asked)| {
                let mut parts: Vec<&str> = (asked.options.iter().enumerate())
                    .filter(|(o, _)| self.picked(n, *o))
                    .map(|(_, option)| option.label.as_str())
                    .collect();
                let own = self.own(n).trim();
                if !own.is_empty() {
                    parts.push(own);
                }
                (!parts.is_empty()).then(|| parts.join(", "))
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Decided {
    /// The answer to each question in turn.
    Answers(Vec<String>),
    /// The question is declined.
    Cancel,
}

/// The panel of a question request: what the user picked, and whether the answer is on its way, which leaves the panel
/// as it is until the Mac took it.
#[derive(Debug)]
pub(crate) struct Panel {
    request: Request,
    picks: Picks,
    sending: bool,
}

impl Panel {
    pub(crate) fn new(request: Request) -> Panel {
        Panel {
            picks: Picks::new(&request.questions),
            request,
            sending: false,
        }
    }

    /// The entry of the request the panel answers.
    pub(crate) fn entry(&self) -> u64 {
        self.request.entry
    }

    pub(crate) fn questions(&self) -> &[Asked] {
        &self.request.questions
    }

    /// The line over question `question`: which of how many it is, its title, and whether it takes several options;
    /// `None` where there is none of that to say.
    pub(crate) fn caption(&self, question: usize) -> Option<String> {
        let questions = self.questions();
        let asked = questions.get(question)?;
        let mut parts = Vec::new();
        if questions.len() > 1 {
            parts.push(tf(
                "Frage {} von {}",
                &[&(question + 1).to_string(), &questions.len().to_string()],
            ));
        }
        parts.extend(asked.header.clone());
        if asked.multi {
            parts.push(t("Mehrere möglich").to_owned());
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    /// The title of the button that sends.
    pub(crate) fn send_title(&self) -> &'static str {
        if self.questions().len() > 1 {
            t("Antworten senden")
        } else {
            t("Antwort senden")
        }
    }

    pub(crate) fn declinable(&self) -> bool {
        self.request.declinable
    }

    pub(crate) fn sending(&self) -> bool {
        self.sending
    }

    /// Notes whether the answer is on its way; whether that changes the panel.
    pub(crate) fn set_sending(&mut self, sending: bool) -> bool {
        std::mem::replace(&mut self.sending, sending) != sending
    }

    /// Picks option `option` of question `question` or drops it again; gives the own words left in its field.
    pub(crate) fn pick(&mut self, question: usize, option: usize) -> &str {
        self.picks.toggle(&self.request.questions, question, option);
        self.picks.own(question)
    }

    pub(crate) fn type_own(&mut self, question: usize, text: &str) {
        self.picks.type_own(&self.request.questions, question, text);
    }

    pub(crate) fn picked(&self, question: usize, option: usize) -> bool {
        self.picks.picked(question, option)
    }

    /// What sending decides; `None` while a question has no answer or an answer is on its way.
    pub(crate) fn submit(&self) -> Option<Decided> {
        (!self.sending)
            .then(|| self.picks.answers(&self.request.questions))?
            .map(Decided::Answers)
    }

    /// What closing the panel decides; `None` where the agent cannot decline or an answer is on its way.
    pub(crate) fn cancel(&self) -> Option<Decided> {
        (self.request.declinable && !self.sending).then_some(Decided::Cancel)
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::{Offered, RequestKind};

    use super::*;

    fn asked(multi: bool) -> Asked {
        Asked {
            question: "Which?".into(),
            header: None,
            options: ["Tabs", "Spaces", "Both"]
                .map(|label| Offered {
                    label: label.into(),
                    description: None,
                })
                .to_vec(),
            multi,
        }
    }

    #[test]
    fn one_option_or_the_own_words_answer_a_single_choice() {
        let questions = [asked(false)];
        let mut picks = Picks::new(&questions);
        assert_eq!(picks.answers(&questions), None);
        picks.toggle(&questions, 0, 1);
        picks.toggle(&questions, 0, 0);
        assert_eq!(picks.answers(&questions), Some(vec!["Tabs".into()]));
        picks.type_own(&questions, 0, "  two spaces ");
        assert!(!picks.picked(0, 0));
        assert_eq!(picks.answers(&questions), Some(vec!["two spaces".into()]));
        picks.toggle(&questions, 0, 2);
        assert_eq!(
            (picks.own(0), picks.answers(&questions)),
            ("", Some(vec!["Both".into()]))
        );
        picks.toggle(&questions, 0, 9);
        assert!(picks.picked(0, 2));
    }

    #[test]
    fn several_options_and_the_own_words_answer_together_and_every_question_needs_one() {
        let questions = [asked(true), asked(false)];
        let mut picks = Picks::new(&questions);
        picks.toggle(&questions, 0, 2);
        picks.toggle(&questions, 0, 0);
        picks.toggle(&questions, 0, 1);
        picks.toggle(&questions, 0, 1);
        picks.type_own(&questions, 0, "tabs in Makefiles");
        assert_eq!(picks.answers(&questions), None);
        picks.type_own(&questions, 1, "none");
        assert_eq!(
            picks.answers(&questions),
            Some(vec!["Tabs, Both, tabs in Makefiles".into(), "none".into()])
        );
        picks.type_own(&questions, 1, "   ");
        assert_eq!(picks.answers(&questions), None);
    }

    fn panel(questions: Vec<Asked>, declinable: bool) -> Panel {
        Panel::new(Request {
            entry: 7,
            kind: RequestKind::Question,
            title: "Which?".into(),
            detail: String::new(),
            choices: Vec::new(),
            takes_text: true,
            questions,
            token: "token".into(),
            declinable,
            reads: false,
        })
    }

    #[test]
    fn the_panel_sends_once_every_question_has_an_answer_and_only_once() {
        let mut panel = panel(vec![asked(false)], true);
        assert_eq!((panel.entry(), panel.questions().len(), panel.submit()), (7, 1, None));
        panel.type_own(0, "none");
        assert_eq!(panel.pick(0, 1), "", "an option takes the place of the own words");
        assert!(panel.picked(0, 1));
        let decided = Some(Decided::Answers(vec!["Spaces".into()]));
        assert_eq!(panel.submit(), decided);
        assert!(panel.set_sending(true) && !panel.set_sending(true));
        assert!(panel.sending() && panel.declinable());
        assert_eq!((panel.submit(), panel.cancel()), (None, None));
        panel.set_sending(false);
        assert_eq!(panel.submit(), decided, "a refused answer can go again");
    }

    #[test]
    fn a_question_says_which_of_how_many_it_is_and_whether_it_takes_several_options() {
        let alone = panel(vec![asked(false)], true);
        assert_eq!((alone.caption(0), alone.send_title()), (None, "Antwort senden"));
        let titled = Asked {
            header: Some("Indent".into()),
            ..asked(true)
        };
        let two = panel(vec![titled, asked(false)], true);
        assert_eq!(
            two.caption(0).as_deref(),
            Some("Frage 1 von 2 · Indent · Mehrere möglich")
        );
        assert_eq!(two.caption(1).as_deref(), Some("Frage 2 von 2"));
        assert_eq!((two.caption(2), two.send_title()), (None, "Antworten senden"));
    }

    #[test]
    fn only_a_question_the_agent_can_decline_is_declined() {
        assert_eq!(panel(Vec::new(), true).cancel(), Some(Decided::Cancel));
        assert_eq!(panel(Vec::new(), false).cancel(), None);
    }
}
