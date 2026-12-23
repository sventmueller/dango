//! Panics are seen: the text a panic carries, and threads that read a child process's output kept from ending without
//! a word when one panics, so whoever waits for the process to end still hears of it.

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The text `payload`, what a panic carries, says.
pub fn message(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("a panic without a message")
}

/// How many characters of a panic's text a report keeps.
const LOGGED: usize = 300;

/// `message`, a panic's text, as the system log may hold it: what std quotes between backticks, such as the string a
/// slice out of bounds was taken of, which may be a file's text, left out, secrets masked and at most [`LOGGED`]
/// characters long.
pub fn for_log(message: &str) -> String {
    let outside: String = message
        .split('`')
        .enumerate()
        .map(|(n, part)| if n % 2 == 1 { "`…`" } else { part })
        .collect();
    let masked = crate::redact::redact(&outside);
    match masked.char_indices().nth(LOGGED) {
        Some((end, _)) => format!("{}…", masked.get(..end).unwrap_or_default()),
        None => masked.into_owned(),
    }
}

/// Runs `f`; `None` if it panicked.
pub fn contained<T>(f: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()
}

/// Runs `body`, the whole of a thread that reads what a session's process says; when it panics, reports `what` with
/// the panic's text and runs `ended`, which ends the session as the process's exit would.
pub fn contain(what: &str, body: impl FnOnce(), ended: impl FnOnce()) {
    let Err(payload) = catch_unwind(AssertUnwindSafe(body)) else {
        return;
    };
    crate::diag::report(what, message(&*payload));
    if let Err(payload) = catch_unwind(AssertUnwindSafe(ended)) {
        crate::diag::report(what, format_args!("ending after the panic: {}", message(&*payload)));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_panicking_reader_still_ends_and_a_quiet_one_ends_as_it_does() {
        let ended = Cell::new(0);
        contain("panic test", || panic!("in the mapper"), || ended.set(ended.get() + 1));
        assert_eq!(ended.get(), 1);
        contain("panic test", || {}, || ended.set(ended.get() + 1));
        assert_eq!(ended.get(), 1, "a reader that returns ends the session itself");
        contain("panic test", || panic!("again"), || panic!("and in the end"));
    }

    #[test]
    fn the_text_of_a_panic_is_read_whatever_it_carries() {
        let formatted = catch_unwind(|| panic!("index {} out of range", 3)).unwrap_err();
        assert_eq!(message(&*formatted), "index 3 out of range");
        let plain = catch_unwind(|| panic!("plain")).unwrap_err();
        assert_eq!(message(&*plain), "plain");
        let other = catch_unwind(|| std::panic::panic_any(7_u8)).unwrap_err();
        assert_eq!(message(&*other), "a panic without a message");
    }

    #[test]
    fn a_panic_is_logged_without_quoted_text_or_secrets_and_cut_short() {
        assert_eq!(
            for_log("byte index 9 is out of bounds of `let x = 1;`"),
            "byte index 9 is out of bounds of `…`"
        );
        assert_eq!(for_log("a `b` c `d"), "a `…` c `…`", "an unclosed quote hides the rest");
        assert_eq!(for_log("no quotes"), "no quotes");
        assert!(!for_log("failed: PASSWORD=hunter22").contains("hunter22"));
        let long = for_log(&"ä".repeat(LOGGED + 10));
        assert_eq!(long.chars().count(), LOGGED + 1);
        assert!(long.ends_with('…'));
    }
}
