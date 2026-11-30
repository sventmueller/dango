//! The field's suggestions (E8), as Warp shows them: the rest of the best line faint right after the text, the
//! history first and then the spec's best candidate, and the delayed stage after it, whose answer shows only while
//! the field still holds the same text. With nothing typed, the history's next command shows at once and a fix or the
//! project's next step replaces it when the pool finds one. Tab takes a suggestion that is the one line meant;
//! ⌃Space, or Tab otherwise, opens the completion menu (`menu`).

use std::cell::RefCell;
use std::collections::HashMap;

use objc2::DefinedClass;
use splat_i18n::tf;
use term_suggest::{Candidate, Completion, Next, Reason};

use super::InputField;
use crate::TerminalView;

thread_local! {
    /// The delayed stage's last answer per view, for Tab and the menu.
    static LATER: RefCell<HashMap<u64, Later>> = RefCell::new(HashMap::new());
    /// The line each view last asked the delayed stage about, so that the passes over one line ask once.
    static ASKED: RefCell<HashMap<u64, String>> = RefCell::new(HashMap::new());
}

/// What the delayed stage found for a line: its completion, with the dynamic sources, and every candidate at the
/// place of the word being typed, which scattered letters choose from.
#[derive(Debug, Clone)]
pub(super) struct Later {
    line: String,
    pub(super) completion: Completion,
    pub(super) every: Vec<Candidate>,
}

/// The fewest characters typed before a suggestion shows; after a single letter it mostly guesses wrong (owner's
/// decision, 2026-11-25).
const FEWEST_TYPED: usize = 2;

/// Whether enough of `text` is typed for a suggestion to show.
pub(crate) fn typed_enough(text: &str) -> bool {
    text.trim_start().chars().count() >= FEWEST_TYPED
}

/// What of `line` shows after `text`: its rest, or nothing when it does not continue the text.
fn rest_of<'l>(text: &str, line: &'l str) -> Option<&'l str> {
    line.strip_prefix(text)
        .and_then(|rest| rest.lines().next())
        .filter(|rest| !rest.is_empty())
}

fn next_hint(next: &Next) -> String {
    match next.reason {
        Reason::Typo => tf("{}  (Tippfehler?)  →", &[&next.line]),
        Reason::Install => tf("{}  (nicht installiert)  →", &[&next.line]),
        Reason::Project => tf("{}  (Lockfile geändert)  →", &[&next.line]),
    }
}

/// The line the best candidate of `completion` makes of `text`; none for a path, which Tab completes.
fn best_line(completion: &Completion, text: &str) -> Option<String> {
    let best = completion.candidates.first()?;
    if completion.word.is_empty() && best.kind == term_suggest::Kind::Path {
        return None;
    }
    let line = completion.apply(text, &best.text).trim_end().to_string();
    (line != text.trim_end()).then_some(line)
}

/// The line whose completion lists every candidate at the place of the word `completion` completes in `text`.
pub(super) fn place_line(text: &str, completion: &Completion) -> String {
    let mut head = text.get(..completion.start).unwrap_or_default().to_string();
    if completion.word.starts_with('-') {
        head.push('-');
    }
    head
}

/// Whether the instant stage's `completion` lacks what only the delayed stage can add: a spec, a folder's names, or
/// what the dynamic sources find, which a shell on another machine (`remote`) has its own of.
pub(super) fn wants_later(completion: &Completion, remote: bool) -> bool {
    completion.missing_spec.is_some() || completion.needs_listing.is_some() || (completion.wanted.is_some() && !remote)
}

/// Whether the instant stage's `completion` is the one the delayed stage would give but for the dynamic sources, as
/// Tab may take it.
pub(super) fn complete_enough(completion: &Completion) -> bool {
    completion.missing_spec.is_none() && completion.needs_listing.is_none()
}

impl TerminalView {
    /// What the delayed stage answered for `text`, if it answered for that line.
    pub(super) fn later_for(&self, text: &str) -> Option<Later> {
        let id = self.id();
        LATER.with(|later| later.borrow().get(&id).filter(|later| later.line == text).cloned())
    }

    /// The completion of `text` the instant stage has from memory, which touches no disk.
    pub(super) fn instant_completion(&self, text: &str) -> Completion {
        term_suggest::complete(text, &self.cwd(), &term_base::home(), false)
    }

    /// The candidates for the word being typed in `text`: the delayed stage's where it answered for this line, else
    /// the instant stage's, the delayed stage asked where it can add to them; `raw` for the line at the shell's
    /// prompt.
    pub(super) fn completion_for(&self, text: &str, raw: bool) -> Completion {
        if let Some(later) = self.later_for(text) {
            return later.completion;
        }
        let completion = self.instant_completion(text);
        if wants_later(&completion, self.ivars().shell.borrow().remote) {
            self.ask_later(raw, text, false);
        }
        completion
    }

    /// The line the instant stage suggests for `text` at the shell's prompt: the history's, else the best candidate,
    /// and whether it is the one line meant rather than one candidate of several.
    pub(crate) fn instant_line(&self, text: &str) -> Option<(String, bool)> {
        if let Some(line) = crate::host().suggest(self.id(), text) {
            return Some((line, true));
        }
        let completion = self.completion_for(text, true);
        let sure = completion.candidates.len() == 1;
        best_line(&completion, text).map(|line| (line, sure))
    }

    /// The suggestion for `text` in `field`: the instant stage now, the delayed one asked for.
    pub(super) fn field_suggest(&self, field: &InputField, text: &str) {
        let id = self.id();
        let history = crate::host().suggest(id, text);
        let mut suggestion = history.clone();
        let mut sure = history.is_some();
        if !crate::host().config().input.suggestions {
            self.cancel_later();
        } else if text.trim().is_empty() {
            self.ask_next(id);
        } else if !typed_enough(text) {
            suggestion = None;
            self.cancel_later();
            term_suggest::warm_spec(text.trim());
        } else {
            if !text.contains(char::is_whitespace) {
                term_suggest::warm_spec(text);
            }
            let later = self.later_for(text);
            let completion = later
                .as_ref()
                .map_or_else(|| self.instant_completion(text), |later| later.completion.clone());
            if history.is_none() {
                suggestion = best_line(&completion, text);
                sure = completion.candidates.len() == 1;
            }
            if later.is_none() && wants_later(&completion, self.ivars().shell.borrow().remote) {
                self.ask_later(false, text, false);
            } else {
                self.cancel_later();
            }
        }
        let rest = suggestion.as_deref().and_then(|line| rest_of(text, line));
        field.set_ghost(rest);
        let shows = rest.is_some();
        *self.ivars().suggestion.borrow_mut() = suggestion.filter(|_| shows);
        self.ivars().suggestion_sure.set(shows && sure);
    }

    /// Makes the delayed stage's requests of this view stale.
    fn cancel_later(&self) {
        let id = self.id();
        ASKED.with(|asked| asked.borrow_mut().remove(&id));
        term_suggest::cancel(id);
    }

    /// Asks the delayed stage for `text`, the field's or with `raw` the line at the shell's prompt, unless it was
    /// asked for that line last or `again`. Its pool thread also finds every candidate at the word's place, for the
    /// menu.
    pub(super) fn ask_later(&self, raw: bool, text: &str, again: bool) {
        let id = self.id();
        let asked = ASKED.with(|asked| asked.borrow_mut().insert(id, text.to_string()));
        if !again && asked.as_deref() == Some(text) {
            return;
        }
        let (folder, home) = (self.cwd(), term_base::home());
        let line = text.to_string();
        term_suggest::complete_later(id, line.clone(), folder.clone(), home.clone(), move |completion| {
            let every = term_suggest::complete(&place_line(&line, &completion), &folder, &home, true).candidates;
            let later = Later {
                line,
                completion,
                every,
            };
            term_base::main_soon(move || {
                if let Some(view) = crate::find(id) {
                    view.later_came(raw, later);
                }
            });
        });
    }

    /// The delayed stage answered: it is kept while the line is still the one asked about, and what shows follows.
    fn later_came(&self, raw: bool, later: Later) {
        let line = later.line.clone();
        let current = if raw {
            self.raw_line().as_deref() == Some(line.as_str())
        } else {
            self.field_with_text(&line).is_some()
        };
        if !current {
            return;
        }
        let id = self.id();
        LATER.with(|kept| kept.borrow_mut().insert(id, later));
        self.run_waiting_tab(&line, false);
        if raw {
            self.raw_suggest();
        } else {
            self.field_later(&line);
        }
    }

    /// The field's suggestion and colours once the delayed stage answered for its `line`, unless the history has one.
    fn field_later(&self, line: &str) {
        let Some(field) = self.field_with_text(line) else {
            return;
        };
        if self.menu_is_open() {
            drop(field);
            self.menu_follow(line);
            return;
        }
        if crate::host().suggest(self.id(), line).is_some() {
            return;
        }
        if let Some(later) = self.later_for(line)
            && let Some(suggested) = best_line(&later.completion, line)
            && let Some(rest) = rest_of(line, &suggested)
        {
            field.set_ghost(Some(rest));
            *self.ivars().suggestion.borrow_mut() = Some(suggested);
            self.ivars().suggestion_sure.set(later.completion.candidates.len() == 1);
        }
        self.field_colour(&field, line);
    }

    fn ask_next(&self, id: u64) {
        let Some(context) = crate::host().context(id) else {
            self.cancel_later();
            return;
        };
        ASKED.with(|asked| asked.borrow_mut().remove(&id));
        term_suggest::next_later(id, context, move |next| {
            let Some(next) = next else { return };
            term_base::main_soon(move || {
                let Some(view) = crate::find(id) else { return };
                if let Some(field) = view.field_with_text("") {
                    field.set_ghost(Some(&next_hint(&next)));
                    *view.ivars().suggestion.borrow_mut() = Some(next.line);
                    view.ivars().suggestion_sure.set(true);
                }
            });
        });
    }

    /// The field while it shows and holds `text`, else none: an answer for older text is stale.
    fn field_with_text(&self, text: &str) -> Option<std::cell::Ref<'_, InputField>> {
        let field = self.ivars().field.try_borrow().ok()?;
        let field = std::cell::Ref::filter_map(field, Option::as_ref).ok()?;
        (field.is_visible() && field.text().trim() == text.trim()).then_some(field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggestion_waits_for_the_second_character() {
        assert!(!typed_enough("g"));
        assert!(!typed_enough("  g"));
        assert!(typed_enough("gi"));
        assert!(typed_enough("ä😀"));
    }

    #[test]
    fn the_rest_shows_only_where_the_line_continues_the_text() {
        assert_eq!(rest_of("git st", "git status"), Some("atus"));
        assert_eq!(rest_of("git status", "git status"), None);
        assert_eq!(rest_of("ls", "cd x"), None);
        assert_eq!(rest_of("echo", "echo a\nb"), Some(" a"), "the first line only");
    }

    #[test]
    fn the_best_candidate_completes_the_line_but_not_a_bare_path() {
        let dir = std::env::temp_dir().join(format!("field-suggest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "").unwrap();
        let completion = term_suggest::complete("git comm", &dir, &dir, true);
        assert_eq!(best_line(&completion, "git comm").as_deref(), Some("git commit"));
        let bare = term_suggest::complete("cat ", &dir, &dir, true);
        assert_eq!(best_line(&bare, "cat "), None);
    }
}
