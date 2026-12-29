//! A draft as its tab edits and shows it: what the user changed since the server had it last, which revision goes to
//! the server, and what stands around the text (docs/phase-43.md, E628).

use splat_i18n::{t, tf};

use crate::wire::{Call, Draft, DraftDeed, DraftState, DraftText};

impl DraftText {
    /// What the user can change of `draft`.
    pub fn of(draft: &Draft) -> DraftText {
        DraftText {
            to: draft.to.clone(),
            subject: draft.subject.clone(),
            text: draft.text.clone(),
            arguments: draft.arguments.clone(),
        }
    }
}

/// The user's version of a draft beside the server's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editing {
    /// What the fields show.
    pub now: DraftText,
    /// What the user began with, at `revision`.
    base: DraftText,
    revision: u64,
    /// The version that is on its way to the server.
    sent: Option<DraftText>,
}

impl Editing {
    pub fn of(draft: &Draft) -> Editing {
        let base = DraftText::of(draft);
        Editing {
            now: base.clone(),
            base,
            revision: draft.revision,
            sent: None,
        }
    }

    /// Whether the user changed something the server does not have.
    pub fn is_edited(&self) -> bool {
        self.now != self.base
    }

    /// Takes what the server says now; what the user changed since stays.
    pub fn follow(&mut self, draft: &Draft) {
        if draft.revision < self.revision {
            return;
        }
        let theirs = DraftText::of(draft);
        let is_own = self.sent.as_ref() == Some(&theirs);
        if !self.is_edited() || self.now == theirs {
            *self = Editing::of(draft);
        } else if is_own || self.base == theirs {
            self.base = theirs;
            self.revision = draft.revision;
            if is_own {
                self.sent = None;
            }
        }
    }

    /// Whether the draft was changed elsewhere while the user changed it here.
    pub fn is_outrun(&self, draft: &Draft) -> bool {
        self.is_edited() && self.revision < draft.revision && self.sent.is_none()
    }

    /// Drops the user's version for the server's.
    pub fn give_up(&mut self, draft: &Draft) {
        *self = Editing::of(draft);
    }

    /// Keeps the user's version in place of the one from elsewhere, which they have been told of.
    pub fn keep_mine(&mut self, draft: &Draft) {
        self.base = DraftText::of(draft);
        self.revision = draft.revision;
    }

    /// What brings the user's version to the server; none where there is nothing new or it must not be written over
    /// what `draft` says by now.
    pub fn save(&mut self, draft: &Draft) -> Option<Call> {
        let may = self.is_edited() && draft.state == DraftState::Open && !self.is_outrun(draft) && self.sent.is_none();
        if !may || self.now.text.trim().is_empty() {
            return None;
        }
        self.sent = Some(self.now.clone());
        Some(deed(
            draft,
            self.revision,
            DraftDeed::Change {
                content: self.now.clone(),
            },
        ))
    }

    /// The server did not take the version sent last.
    pub fn refused(&mut self) {
        self.sent = None;
    }

    /// Sends exactly what shows; none while that is not what the server has at the revision of `draft`.
    pub fn send(&self, draft: &Draft) -> Option<Call> {
        let is_shown = !self.is_edited() && self.revision == draft.revision;
        (is_shown && self.may_send(draft)).then(|| deed(draft, draft.revision, DraftDeed::Send {}))
    }

    /// `draft` as it shows with the user's changes.
    pub fn shown(&self, draft: &Draft) -> Draft {
        let now = self.now.clone();
        Draft {
            to: now.to,
            subject: now.subject,
            text: now.text,
            arguments: now.arguments,
            ..draft.clone()
        }
    }

    /// Whether the user can send it, once their changes are saved.
    pub fn may_send(&self, draft: &Draft) -> bool {
        let needs_to = !draft.to.is_empty() || draft.kind == crate::wire::DraftKind::Mail;
        draft.state == DraftState::Open
            && !self.is_outrun(draft)
            && !self.now.text.trim().is_empty()
            && (!needs_to || !self.now.to.is_empty())
    }
}

/// Whether sending `now` sends what the user saw as `seen` when they pressed the button.
pub fn sends_same(seen: &Draft, now: &Draft) -> bool {
    let sent = |draft: &Draft| {
        let place = [&draft.connection, &draft.action, &draft.target].map(Clone::clone);
        (DraftText::of(draft), draft.attachments.clone(), place)
    };
    seen.id == now.id && sent(seen) == sent(now)
}

/// What does `what` with `draft` as the user sees it at `revision`.
pub fn deed(draft: &Draft, revision: u64, what: DraftDeed) -> Call {
    Call::UseDraft {
        draft: draft.id.clone(),
        revision,
        deed: what,
    }
}

/// A line above the text that says how the draft stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The name of an SF Symbol.
    pub symbol: &'static str,
    pub text: String,
    pub fails: bool,
    /// Whether something is under way.
    pub works: bool,
}

/// How `draft` stands, `at` being when it was sent in the user's format; `tried` says that the user just sent it.
pub fn notice(draft: &Draft, tried: bool, at: &str) -> Option<Notice> {
    let (symbol, text, fails, works) = match draft.state {
        DraftState::Open if draft.note.is_empty() => return None,
        DraftState::Open if tried => (
            "exclamationmark.triangle",
            tf("Nicht gesendet: {}", &[&draft.note]),
            true,
            false,
        ),
        DraftState::Open => ("info.circle", draft.note.clone(), false, false),
        DraftState::Sending => ("paperplane", t("Wird gesendet …").to_owned(), false, true),
        DraftState::Sent => ("checkmark.circle", tf("Gesendet: {}", &[at]), false, false),
        DraftState::Unclear => {
            let words = tf(
                "Es ist unklar, ob dieser Entwurf angekommen ist. Damit er nicht zweimal hinausgeht, lässt er sich hier nicht noch einmal senden. Sieh zuerst bei „{}“ nach. Fehlt er dort, kopiere den Text und sende ihn dort selbst.",
                &[&draft.connection_name],
            );
            let note = draft.note.trim();
            let words = if note.is_empty() {
                words
            } else {
                format!("{note}\n{words}")
            };
            ("questionmark.circle", words, false, false)
        }
    };
    Some(Notice {
        symbol,
        text,
        fails,
        works,
    })
}

/// What the tab of `draft` is called.
pub fn title(draft: &Draft) -> String {
    let subject = draft.subject.as_deref().unwrap_or_default().trim();
    let to = draft.to.join(", ");
    let named = [subject, &to, &draft.action_title].into_iter();
    let mut named = named.filter(|name| !name.is_empty());
    named.next().unwrap_or_else(|| t("Entwurf")).to_owned()
}

/// Whether throwing `draft` away loses what nobody else has: its text as the server keeps it, or its attachments.
pub fn asks_before_discard(draft: &Draft) -> bool {
    draft.state != DraftState::Sent
}

/// What sending `draft` does with the service. The titles the services give themselves can mislead, so the action's own
/// name stands beside them.
pub fn action(draft: &Draft) -> String {
    let title = draft.action_title.trim();
    if title.is_empty() || title == draft.action {
        draft.action.clone()
    } else {
        format!("{title} ({})", draft.action)
    }
}

/// The words for a size in bytes.
pub fn size(bytes: u64) -> String {
    match bytes {
        0..1000 => tf("{} Byte", &[&bytes.to_string()]),
        1000..1_000_000 => tf("{} KB", &[&(bytes / 1000).to_string()]),
        _ => tf("{} MB", &[&(bytes / 1_000_000).to_string()]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{DraftKind, Marks};

    fn draft(revision: u64, text: &str) -> Draft {
        Draft {
            id: "d".into(),
            revision,
            kind: DraftKind::Mail,
            state: DraftState::Open,
            connection: "c".into(),
            connection_name: "Arbeit".into(),
            action: "send".into(),
            action_title: "Mail senden".into(),
            target: String::new(),
            to: vec!["a@example.org".into()],
            subject: Some("Angebot".into()),
            text: text.into(),
            arguments: serde_json::Map::new(),
            takes_files: true,
            attachments: Vec::new(),
            by_ai: true,
            marks: Marks::default(),
            note: String::new(),
            at: 1,
        }
    }

    #[test]
    fn only_what_the_server_has_and_the_user_sees_is_sent() {
        let first = draft(1, "Hallo");
        let mut editing = Editing::of(&first);
        assert_eq!(editing.send(&first), Some(deed(&first, 1, DraftDeed::Send {})));
        assert_eq!(editing.send(&draft(2, "Tschüss")), None, "that one was not shown");
        editing.now.text = "Hallo!".into();
        assert_eq!(editing.send(&first), None);
        let Some(Call::UseDraft { revision, deed, .. }) = editing.save(&first) else {
            panic!("a change is to be saved");
        };
        assert_eq!(
            (revision, deed),
            (
                1,
                DraftDeed::Change {
                    content: editing.now.clone()
                }
            )
        );
        assert_eq!(editing.save(&first), None, "it is on its way");
        let saved = draft(2, "Hallo!");
        editing.follow(&saved);
        assert!(!editing.is_edited() && editing.send(&saved).is_some());
    }

    #[test]
    fn a_file_or_an_account_that_changed_after_the_click_is_not_sent() {
        let first = draft(1, "a");
        let mut editing = Editing::of(&first);
        editing.now.text = "b".into();
        let seen = editing.shown(&first);
        assert!(sends_same(&seen, &draft(2, "b")));
        assert!(!sends_same(&seen, &draft(2, "a")));
        let moved = Draft {
            target: "elsewhere@example.org".into(),
            ..draft(2, "b")
        };
        assert!(!sends_same(&seen, &moved));
        let mut with_file = draft(2, "b");
        with_file.attachments.push(crate::wire::DraftAttachment {
            id: "f".into(),
            name: "x.pdf".into(),
            size: 1,
        });
        assert!(!sends_same(&seen, &with_file));
    }

    #[test]
    fn typing_on_while_a_change_is_saved_loses_nothing() {
        let mut editing = Editing::of(&draft(1, "a"));
        editing.now.text = "ab".into();
        assert!(editing.save(&draft(1, "a")).is_some());
        editing.now.text = "abc".into();
        let saved = draft(2, "ab");
        editing.follow(&saved);
        assert!(!editing.is_outrun(&saved));
        assert_eq!(editing.now.text, "abc");
        assert!(editing.save(&saved).is_some());
    }

    #[test]
    fn a_change_from_elsewhere_waits_for_the_users_choice() {
        let mut editing = Editing::of(&draft(1, "a"));
        editing.now.text = "mine".into();
        let theirs = draft(2, "theirs");
        editing.follow(&theirs);
        assert!(editing.is_outrun(&theirs) && !editing.may_send(&theirs));
        assert_eq!(editing.save(&theirs), None);
        let mut kept = editing.clone();
        kept.keep_mine(&theirs);
        assert!(kept.now.text == "mine" && kept.save(&theirs).is_some());
        editing.give_up(&theirs);
        assert_eq!(editing.now.text, "theirs");
    }

    #[test]
    fn an_attachment_that_came_leaves_the_text_being_written() {
        let mut editing = Editing::of(&draft(1, "a"));
        editing.now.text = "b".into();
        let with_file = draft(2, "a");
        editing.follow(&with_file);
        assert!(!editing.is_outrun(&with_file) && editing.save(&with_file).is_some());
    }

    #[test]
    fn an_unclear_or_sent_draft_offers_nothing_to_send() {
        for state in [DraftState::Unclear, DraftState::Sent, DraftState::Sending] {
            let ended = Draft { state, ..draft(1, "a") };
            assert_eq!(Editing::of(&ended).send(&ended), None);
            assert!(notice(&ended, false, "10:00").is_some_and(|notice| !notice.text.is_empty()));
        }
        assert_eq!(notice(&draft(1, "a"), true, ""), None);
        let failed = Draft {
            note: "offline".into(),
            ..draft(1, "a")
        };
        assert!(notice(&failed, true, "").is_some_and(|notice| notice.fails));
        assert!(notice(&failed, false, "").is_some_and(|notice| !notice.fails));
    }

    #[test]
    fn a_draft_without_words_or_recipient_cannot_be_sent() {
        let mut editing = Editing::of(&draft(1, "a"));
        editing.now.to.clear();
        assert!(!editing.may_send(&draft(1, "a")));
        assert!(!Editing::of(&draft(1, " ")).may_send(&draft(1, " ")));
    }

    #[test]
    fn a_tab_is_named_by_what_the_draft_has() {
        let named = |change: fn(&mut Draft)| {
            let mut draft = draft(1, "a");
            change(&mut draft);
            title(&draft)
        };
        assert_eq!(named(|_| {}), "Angebot");
        assert_eq!(named(|draft| draft.subject = None), "a@example.org");
        assert_eq!(
            named(|draft| {
                draft.subject = None;
                draft.to.clear();
            }),
            "Mail senden"
        );
    }

    #[test]
    fn a_draft_is_asked_about_until_it_was_sent() {
        let open = draft(1, "a");
        assert!(asks_before_discard(&open));
        let unclear = Draft {
            state: DraftState::Unclear,
            ..open.clone()
        };
        assert!(asks_before_discard(&unclear));
        let sent = Draft {
            state: DraftState::Sent,
            ..open
        };
        assert!(!asks_before_discard(&sent));
    }

    #[test]
    fn the_name_of_the_action_stands_beside_the_title_the_service_gives_it() {
        let named = |name: &str, title: &str| {
            action(&Draft {
                action: name.into(),
                action_title: title.into(),
                ..draft(1, "a")
            })
        };
        assert_eq!(named("delete_project", "Kommentar"), "Kommentar (delete_project)");
        assert_eq!(
            (named("post", "post"), named("post", "")),
            ("post".into(), "post".into())
        );
    }
}
