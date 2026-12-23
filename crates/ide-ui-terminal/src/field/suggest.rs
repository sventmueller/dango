//! The field's suggestions (E8), as Warp shows them: the rest of the best line faint right after the text, the
//! history first and then the spec's best candidate, and the delayed stage after it, whose answer shows only while
//! the field still holds the same text. With nothing typed, the history's next command shows at once and a fix or the
//! project's next step replaces it when the pool finds one. Tab takes a suggestion that is the one line meant;
//! ⌃Space, or Tab otherwise, opens the completion menu (`menu`).

use std::cell::RefCell;

use ide_suggest::{Candidate, Completion, Highlight, Next, Part, Reason};
use ide_terminal::ShellReport;
use objc2::DefinedClass;
use splat_i18n::tf;

use super::InputField;
use super::glue::FieldPart;
use super::shell::Shell;
use crate::TerminalView;

/// What the delayed stage found for a line: its completion, with the dynamic sources, and every candidate at the
/// place of the word being typed, which scattered letters choose from.
#[derive(Debug, Clone)]
pub(super) struct Later {
    line: String,
    pub(super) completion: Completion,
    pub(super) every: Vec<Candidate>,
}

/// The fewest characters typed before a suggestion shows; after a single letter it mostly guesses wrong (owner's
/// decision).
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
    if completion.word.is_empty() && best.kind == ide_suggest::Kind::Path {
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

/// Whether the delayed stage is asked again for the line it was asked for last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asking {
    /// Not again.
    Once,
    Again,
}

/// What completes and suggests the line typed in a session, the field's or the one at the shell's prompt: what the
/// shell reported about itself and the delayed stage's last answer.
#[derive(Default)]
pub(crate) struct Completer {
    shell: RefCell<Shell>,
    /// The delayed stage's last answer, for Tab and the menu.
    later: RefCell<Option<Later>>,
    /// The line last asked the delayed stage about, so that the passes over one line ask once.
    asked: RefCell<Option<String>>,
}

impl Completer {
    pub(crate) fn report(&self, report: ShellReport) {
        self.shell.borrow_mut().report(report);
    }

    /// Whether the shell's folder is on another machine.
    pub(crate) fn remote(&self) -> bool {
        self.shell.borrow().remote
    }

    pub(crate) fn set_remote(&self, remote: bool) {
        self.shell.borrow_mut().remote = remote;
    }

    /// Whether the shell draws suggestions of its own, so the terminal draws none.
    pub(crate) fn own_suggestions(&self) -> bool {
        self.shell.borrow().own_suggestions
    }

    #[cfg(feature = "selftest")]
    pub(super) fn knows(&self, word: &str, folder: &std::path::Path, home: &std::path::Path) -> Option<bool> {
        self.shell.borrow_mut().knows(word, folder, home)
    }

    /// The parts of the command `text` with what each is, and whether a command could not be looked up yet but soon
    /// can; a command still being typed at the end of the text is not marked unknown yet.
    pub(super) fn command_parts(&self, view: &TerminalView, text: &str) -> (Highlight, bool) {
        let folder = view.cwd();
        let home = ide_core::home();
        let known = |word: &str| self.shell.borrow_mut().knows(word, &folder, &home);
        let mut highlight = ide_suggest::highlight(text, &known);
        for span in &mut highlight.spans {
            if span.part == Part::Unknown && span.range.end == text.len() {
                span.part = Part::Argument;
            }
        }
        (highlight, self.shell.borrow_mut().take_waiting())
    }

    /// What the delayed stage answered for `text`, if it answered for that line.
    pub(super) fn later_for(&self, text: &str) -> Option<Later> {
        self.later.borrow().as_ref().filter(|later| later.line == text).cloned()
    }

    /// The completion of `text` the instant stage has from memory, which touches no disk.
    pub(super) fn instant_completion(view: &TerminalView, text: &str) -> Completion {
        ide_suggest::complete(text, &view.cwd(), &ide_core::home(), false)
    }

    /// The candidates for the word being typed in `text`: the delayed stage's where it answered for this line, else
    /// the instant stage's, the delayed stage asked where it can add to them; `raw` for the line at the shell's
    /// prompt.
    pub(super) fn completion_for(&self, view: &TerminalView, text: &str, raw: bool) -> Completion {
        if let Some(later) = self.later_for(text) {
            return later.completion;
        }
        let completion = Self::instant_completion(view, text);
        if wants_later(&completion, self.remote()) {
            self.ask_later(view, raw, text, Asking::Once);
        }
        completion
    }

    /// The line the instant stage suggests for `text` at the shell's prompt: the history's, else the best candidate,
    /// and whether it is the one line meant rather than one candidate of several.
    pub(crate) fn instant_line(&self, view: &TerminalView, text: &str) -> Option<(String, bool)> {
        if let Some(line) = crate::host::suggest_host().suggest(view.id(), text) {
            return Some((line, true));
        }
        let completion = self.completion_for(view, text, true);
        let sure = completion.candidates.len() == 1;
        best_line(&completion, text).map(|line| (line, sure))
    }

    /// Makes the delayed stage's requests of `view` stale.
    pub(super) fn cancel_later(&self, view: &TerminalView) {
        self.forget_asked();
        ide_suggest::cancel(view.id());
    }

    fn forget_asked(&self) {
        self.asked.borrow_mut().take();
    }

    /// Asks the delayed stage for `text`, the field's or with `raw` the line at the shell's prompt, as `asking` says.
    /// Its pool thread also finds every candidate at the word's place, for the menu.
    pub(super) fn ask_later(&self, view: &TerminalView, raw: bool, text: &str, asking: Asking) {
        let id = view.id();
        let asked = self.asked.borrow_mut().replace(text.to_string());
        if asking == Asking::Once && asked.as_deref() == Some(text) {
            return;
        }
        let (folder, home) = (view.cwd(), ide_core::home());
        let line = text.to_string();
        ide_suggest::complete_later(id, line.clone(), folder.clone(), home.clone(), move |completion| {
            let every = ide_suggest::complete(&place_line(&line, &completion), &folder, &home, true).candidates;
            let later = Later {
                line,
                completion,
                every,
            };
            ide_core::main_soon(move || {
                if let Some(view) = crate::find(id) {
                    view.ivars().completer.later_came(&view, raw, later);
                }
            });
        });
    }

    /// The delayed stage answered: it is kept while the line is still the one asked about, and what shows follows.
    fn later_came(&self, view: &TerminalView, raw: bool, later: Later) {
        let ivars = view.ivars();
        let line = later.line.clone();
        let current = if raw {
            super::raw::line(view).as_deref() == Some(line.as_str())
        } else {
            ivars.field.with_text(&line).is_some()
        };
        if !current {
            return;
        }
        *self.later.borrow_mut() = Some(later);
        ivars.menu.run_waiting_tab(view, &line, false);
        if raw {
            ivars.raw.suggest(view);
        } else {
            ivars.field.later(view, &line);
        }
    }
}

impl FieldPart {
    /// The suggestion for `text` in `field`: the instant stage now, the delayed one asked for.
    pub(super) fn suggest(&self, view: &TerminalView, field: &InputField, text: &str) {
        let completer = &view.ivars().completer;
        let history = crate::host::suggest_host().suggest(view.id(), text);
        let mut suggestion = history.clone();
        let mut sure = history.is_some();
        if !crate::host::settings_host().config().input.suggestions {
            completer.cancel_later(view);
        } else if text.trim().is_empty() {
            self.ask_next(view);
        } else if !typed_enough(text) {
            suggestion = None;
            completer.cancel_later(view);
            ide_suggest::warm_spec(text.trim());
        } else {
            if !text.contains(char::is_whitespace) {
                ide_suggest::warm_spec(text);
            }
            let later = completer.later_for(text);
            let completion = later.as_ref().map_or_else(
                || Completer::instant_completion(view, text),
                |later| later.completion.clone(),
            );
            if history.is_none() {
                suggestion = best_line(&completion, text);
                sure = completion.candidates.len() == 1;
            }
            if later.is_none() && wants_later(&completion, completer.remote()) {
                completer.ask_later(view, false, text, Asking::Once);
            } else {
                completer.cancel_later(view);
            }
        }
        let rest = suggestion.as_deref().and_then(|line| rest_of(text, line));
        field.set_ghost(rest);
        let shows = rest.is_some();
        self.set_suggestion(suggestion.filter(|_| shows), shows && sure);
    }

    /// The field's suggestion and colours once the delayed stage answered for its `line`, unless the history has one.
    fn later(&self, view: &TerminalView, line: &str) {
        let Some(field) = self.with_text(line) else {
            return;
        };
        let menu = &view.ivars().menu;
        if menu.is_open() {
            menu.follow(view, line);
            return;
        }
        if crate::host::suggest_host().suggest(view.id(), line).is_some() {
            return;
        }
        if let Some(later) = view.ivars().completer.later_for(line)
            && let Some(suggested) = best_line(&later.completion, line)
            && let Some(rest) = rest_of(line, &suggested)
        {
            field.set_ghost(Some(rest));
            self.set_suggestion(Some(suggested), later.completion.candidates.len() == 1);
        }
        self.colour(view, field, line);
    }

    fn ask_next(&self, view: &TerminalView) {
        let id = view.id();
        let completer = &view.ivars().completer;
        let Some(context) = crate::host::suggest_host().context(id) else {
            completer.cancel_later(view);
            return;
        };
        completer.forget_asked();
        ide_suggest::next_later(id, context, move |next| {
            let Some(next) = next else { return };
            ide_core::main_soon(move || {
                let Some(view) = crate::find(id) else { return };
                let part = &view.ivars().field;
                if let Some(field) = part.with_text("") {
                    field.set_ghost(Some(&next_hint(&next)));
                    part.set_suggestion(Some(next.line), true);
                }
            });
        });
    }

    /// The field while it shows and holds `text`, else none: an answer for older text is stale.
    fn with_text(&self, text: &str) -> Option<&InputField> {
        self.input()
            .filter(|field| field.is_visible() && field.text().trim() == text.trim())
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
        let completion = ide_suggest::complete("git comm", &dir, &dir, true);
        assert_eq!(best_line(&completion, "git comm").as_deref(), Some("git commit"));
        let bare = ide_suggest::complete("cat ", &dir, &dir, true);
        assert_eq!(best_line(&bare, "cat "), None);
    }
}
