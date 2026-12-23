//! The number that tells a document's texts apart.

/// How many changes a document's text has had: every edit raises it by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Revision(u64);

impl Revision {
    /// The revision of a document no edit changed yet.
    pub const FIRST: Revision = Revision(0);

    /// The revision `number` changes in, as a language server or a recovery copy names it.
    pub const fn new(number: u64) -> Revision {
        Revision(number)
    }

    /// The number of changes.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The revision after one more edit.
    #[must_use]
    pub(crate) const fn next(self) -> Revision {
        Revision(self.0 + 1)
    }
}
