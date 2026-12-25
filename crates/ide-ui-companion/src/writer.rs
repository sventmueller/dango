//! Who writes this Mac's workspaces to iCloud: this app or the bridge of its server, never both, as the iPhone would
//! list the Mac twice.

/// Who writes, and through how many servers that went away.
#[derive(Debug, Default)]
pub(crate) struct Writer {
    side: Side,
    /// Counts the graces, so that only the end of the last one has this app take over.
    graces: u64,
}

/// `bridged` says whether a server's bridge wrote last, so that this app's own record is gone or to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Side {
    #[default]
    App,
    /// A server connected and did not say yet whether its bridge writes, so this app holds still.
    Unknown { bridged: bool },
    /// The bridge of the connected server.
    Server,
    /// The server went away, whose record outlives a restart, so this app holds still for a while (F13).
    Grace { bridged: bool },
}

/// What this app does as the writer is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Handover {
    Nothing,
    /// The server writes under a prefix of its own, so this app's record goes.
    Yields,
    /// This app goes on with the record it wrote before the server connected.
    Resumes,
    /// This app writes its record anew.
    TakesOver,
}

impl Writer {
    pub(crate) fn connected(&mut self) {
        self.side = Side::Unknown {
            bridged: self.is_bridged(),
        };
    }

    /// The server went away; the grace that begins, or `None` where this app writes anyway.
    pub(crate) fn lost(&mut self) -> Option<u64> {
        if self.is_app() {
            return None;
        }
        self.side = Side::Grace {
            bridged: self.is_bridged(),
        };
        self.graces += 1;
        Some(self.graces)
    }

    /// Whether grace `grace` still runs, so that its end has this app take over.
    pub(crate) fn is_in_grace(&self, grace: u64) -> bool {
        matches!(self.side, Side::Grace { .. }) && self.graces == grace
    }

    /// Whether the server's bridge writes is known now.
    pub(crate) fn settled(&mut self, server: bool) -> Handover {
        let before = self.side;
        self.side = if server { Side::Server } else { Side::App };
        match (before, server) {
            (Side::App, false)
            | (Side::Server | Side::Unknown { bridged: true } | Side::Grace { bridged: true }, true) => {
                Handover::Nothing
            }
            (Side::App | Side::Unknown { bridged: false } | Side::Grace { bridged: false }, true) => Handover::Yields,
            (Side::Unknown { bridged: false } | Side::Grace { bridged: false }, false) => Handover::Resumes,
            (Side::Server | Side::Unknown { bridged: true } | Side::Grace { bridged: true }, false) => {
                Handover::TakesOver
            }
        }
    }

    pub(crate) fn is_app(&self) -> bool {
        self.side == Side::App
    }

    /// Whether the connected server is still to say whether its bridge writes.
    pub(crate) fn is_unknown(&self) -> bool {
        matches!(self.side, Side::Unknown { .. })
    }

    /// Whether a server's bridge writes, or was the last to.
    pub(crate) fn is_bridged(&self) -> bool {
        match self.side {
            Side::App => false,
            Side::Server => true,
            Side::Unknown { bridged } | Side::Grace { bridged } => bridged,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_app_holds_still_until_the_server_says_who_writes() {
        let mut writer = Writer::default();
        assert!(writer.is_app());
        writer.connected();
        assert!(!writer.is_app() && writer.is_unknown() && !writer.is_bridged());
        assert_eq!(writer.settled(false), Handover::Resumes);
        assert!(writer.is_app());
        assert_eq!(writer.settled(false), Handover::Nothing);
        assert_eq!(writer.settled(true), Handover::Yields);
        assert!(!writer.is_app() && writer.is_bridged());
        assert_eq!(writer.settled(true), Handover::Nothing);
        assert_eq!(writer.settled(false), Handover::TakesOver);
    }

    #[test]
    fn a_server_back_in_time_goes_on_writing_and_one_that_no_longer_does_hands_back() {
        for (server, follows) in [(true, Handover::Nothing), (false, Handover::TakesOver)] {
            let mut writer = Writer::default();
            writer.connected();
            assert_eq!(writer.settled(true), Handover::Yields);
            let grace = writer.lost().unwrap();
            assert!(writer.is_in_grace(grace) && !writer.is_app());
            writer.connected();
            assert!(!writer.is_in_grace(grace));
            assert_eq!(writer.settled(server), follows);
        }
    }

    #[test]
    fn only_the_end_of_the_last_grace_counts() {
        let mut writer = Writer::default();
        assert_eq!(writer.lost(), None, "this app writes already");
        writer.connected();
        let first = writer.lost().unwrap();
        writer.connected();
        let last = writer.lost().unwrap();
        assert!(!writer.is_in_grace(first) && writer.is_in_grace(last));
        assert_eq!(writer.settled(false), Handover::Resumes, "no bridge ever wrote");
        assert!(!writer.is_in_grace(last));
    }
}
