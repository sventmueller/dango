//! What a program pushes and pops: titles (CSI 22 t and 23 t) and the flags of the kitty keyboard protocol.

/// The most titles kept pushed; the oldest goes first.
const MOST_TITLES: usize = 4096;
/// The most keyboard flags kept pushed; the oldest go first.
const MOST_FLAGS: usize = 16;

/// The title the program set last, and those it pushed.
#[derive(Debug, Default)]
pub(super) struct Titles {
    title: Option<String>,
    pushed: Vec<Option<String>>,
}

impl Titles {
    pub(super) fn current(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub(super) fn set(&mut self, title: String) {
        self.title = Some(title);
    }

    pub(super) fn push(&mut self) {
        if self.pushed.len() >= MOST_TITLES {
            self.pushed.remove(0);
        }
        self.pushed.push(self.title.clone());
    }

    /// Brings back the title pushed last; it, where one was pushed.
    pub(super) fn pop(&mut self) -> Option<Option<String>> {
        let title = self.pushed.pop()?;
        self.title.clone_from(&title);
        Some(title)
    }
}

/// The kitty keyboard protocol's flags, as a stack the program pushes and pops.
#[derive(Debug, Default)]
pub(super) struct Keyboard(Vec<u16>);

impl Keyboard {
    /// The flags in force.
    pub(super) fn flags(&self) -> u16 {
        self.0.last().copied().unwrap_or(0)
    }

    pub(super) fn push(&mut self, flags: u16) {
        if self.0.len() >= MOST_FLAGS {
            self.0.remove(0);
        }
        self.0.push(flags);
    }

    pub(super) fn pop(&mut self, count: usize) {
        let keep = self.0.len().saturating_sub(count);
        self.0.truncate(keep);
    }

    /// Changes the flags in force as `how` says: 1 sets them to `flags`, 2 adds those, 3 takes those away.
    pub(super) fn set(&mut self, flags: u16, how: u16) {
        let current = self.flags();
        let flags = match how {
            2 => current | flags,
            3 => current & !flags,
            _ => flags,
        };
        match self.0.last_mut() {
            Some(last) => *last = flags,
            None => self.0.push(flags),
        }
    }
}
