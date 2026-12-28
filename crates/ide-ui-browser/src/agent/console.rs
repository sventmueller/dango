//! What a page wrote to its console since it loaded: a script in the page's own world hands each message over, so the
//! page can also make some up, but reach nothing else.

use std::cell::RefCell;
use std::collections::VecDeque;

use super::page::cut;

pub(super) const SCRIPT: &str = include_str!("console.js");
/// The handler's name in `console.js`.
pub(super) const HANDLER: &str = "agentConsole";
const KEPT: usize = 200;
const LENGTH: usize = 2000;

/// The last messages of a page.
#[derive(Default)]
pub(super) struct Log {
    lines: RefCell<VecDeque<String>>,
}

impl Log {
    /// Keeps a message of the script: its level, a line break and its text.
    pub(super) fn hear(&self, message: &str) {
        let (level, text) = message.split_once('\n').unwrap_or(("log", message));
        let level = ["info", "warn", "error", "debug"]
            .into_iter()
            .find(|known| *known == level)
            .unwrap_or("log");
        self.add(level, text);
    }

    pub(super) fn add(&self, level: &str, text: &str) {
        let mut lines = self.lines.borrow_mut();
        if lines.len() == KEPT {
            lines.pop_front();
        }
        lines.push_back(format!("[{level}] {}", cut(text, LENGTH)));
    }

    pub(super) fn clear(&self) {
        self.lines.borrow_mut().clear();
    }

    pub(super) fn text(&self) -> String {
        let lines = self.lines.borrow();
        if lines.is_empty() {
            return "(no messages since the page loaded)".to_string();
        }
        lines.iter().map(String::as_str).collect::<Vec<_>>().join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_messages_stay_each_cut() {
        let log = Log::default();
        assert!(log.text().starts_with("(no messages"));
        for number in 0..KEPT + 5 {
            log.hear(&format!("warn\nmessage {number}"));
        }
        let text = log.text();
        assert_eq!(text.lines().count(), KEPT);
        assert!(text.starts_with("[warn] message 5\n"), "{text}");
        log.clear();
        log.hear(&format!("error\n{}", "ä".repeat(LENGTH + 1)));
        assert_eq!(log.text().chars().count(), "[error] ".len() + LENGTH + 1);
    }

    #[test]
    fn a_page_cannot_make_up_a_level() {
        let log = Log::default();
        log.hear("fatal] x\nBoom");
        log.hear("no level");
        assert_eq!(log.text(), "[log] Boom\n[log] no level");
    }
}
