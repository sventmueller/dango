//! Which way what is for a server takes: directly while it answers, over iCloud where a Mac reads it there, and only
//! directly to a Linux server, which has no iCloud (E304). [`Route`] owns that decision, what follows when the direct
//! way fails, and the state both rest on.

use std::io;
use std::sync::{Mutex, MutexGuard};

use super::fit::{self, LISTED};
use super::rounds::{self, Routes};
use super::{Server, known_ids, refused_for_good, too_old, without_icloud};

/// The paired servers as the direct reads found them.
static ROUTES: Mutex<Routes> = Mutex::new(Routes::new());

pub(super) fn routes() -> MutexGuard<'static, Routes> {
    rounds::lock(&ROUTES)
}

/// The state itself, for the reads that take and leave it by turns.
pub(super) fn shared() -> &'static Mutex<Routes> {
    &ROUTES
}

/// The way to the server of one target. It is asked anew at every step, as a server may stop answering in between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Route {
    /// The prefix of the server's ids.
    prefix: String,
    /// The server only lists the target and takes nothing for it.
    listed: bool,
}

/// Where a request goes now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Way {
    /// Nowhere, for this reason: its server lacks the add-on for the iPhone.
    Listed(&'static str),
    /// Over the network to this server, which answered last or is one iCloud does not lead to.
    Direct(Box<Server>),
    ICloud,
}

/// What follows when the server did not carry out a command that went directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failed {
    /// The server does not know the command.
    TooOld,
    /// It refused in these words, which no other way changes.
    Refused(String),
    /// It did not answer, and iCloud does not lead to it; why, in the user's words.
    Silent(&'static str),
    /// iCloud takes over.
    ICloud,
}

/// What follows when the server did not hand over a thread that was asked for directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unread {
    /// It has none, as only it could know.
    Missing,
    /// It did not answer, and iCloud does not lead to it; why, in the user's words.
    Silent(&'static str),
    /// iCloud takes over.
    ICloud,
}

impl Route {
    /// The way to `target`, a session, a workspace or a tab.
    pub(crate) fn to(target: &str) -> Route {
        Route {
            prefix: ide_companion::mac_prefix(target).to_owned(),
            listed: target.starts_with(LISTED),
        }
    }

    /// The way to the server whose ids start with `prefix`.
    pub(crate) fn of_prefix(prefix: &str) -> Route {
        Route {
            prefix: prefix.to_owned(),
            listed: false,
        }
    }

    pub(crate) fn prefix(&self) -> &str {
        &self.prefix
    }

    pub(crate) fn way(&self) -> Way {
        self.way_in(&routes())
    }

    fn way_in(&self, routes: &Routes) -> Way {
        if let Some(why) = self.only_listed() {
            return Way::Listed(why);
        }
        (routes.route(&self.prefix).or_else(|| routes.direct_only(&self.prefix)))
            .map_or(Way::ICloud, |server| Way::Direct(Box::new(server.clone())))
    }

    /// Why nothing for the target is taken, where its server only lists it.
    pub(crate) fn only_listed(&self) -> Option<&'static str> {
        self.listed.then(fit::no_phone)
    }

    /// What follows on the failure `why` of a command that went directly.
    pub(crate) fn failed(&self, why: &io::Error) -> Failed {
        self.failed_in(&routes(), why)
    }

    fn failed_in(&self, routes: &Routes, why: &io::Error) -> Failed {
        if too_old(why) {
            return Failed::TooOld;
        }
        match refused_for_good(why) {
            Some(words) => Failed::Refused(words.to_owned()),
            None => self.unanswered_in(routes),
        }
    }

    /// What follows when the direct way led to nothing.
    pub(crate) fn unanswered(&self) -> Failed {
        self.unanswered_in(&routes())
    }

    fn unanswered_in(&self, routes: &Routes) -> Failed {
        if routes.direct_only(&self.prefix).is_some() {
            Failed::Silent(fit::why_silent(routes, &self.prefix))
        } else {
            Failed::ICloud
        }
    }

    /// What follows on the failure `why` of a thread's read that went directly.
    pub(crate) fn unread(&self, why: &io::Error) -> Unread {
        self.unread_in(&routes(), why)
    }

    fn unread_in(&self, routes: &Routes, why: &io::Error) -> Unread {
        match self.unanswered_in(routes) {
            Failed::Silent(_) if without_icloud::is_refusal(why) => Unread::Missing,
            Failed::Silent(words) => Unread::Silent(words),
            _ => Unread::ICloud,
        }
    }

    /// Whether the server answered when it was last tried.
    pub(crate) fn answers(&self) -> bool {
        routes().route(&self.prefix).is_some()
    }

    /// Whether only the direct way leads to the server, whether it answers or not.
    pub(crate) fn is_direct_only(&self) -> bool {
        routes().direct_only(&self.prefix).is_some()
    }

    /// Whether no paired server answers there, rather than that it was not tried yet.
    pub(crate) fn silent(&self) -> bool {
        routes().silent(&self.prefix)
    }

    /// Whether a paired server may still turn out to answer there, as not all were tried since launch.
    pub(crate) fn undecided(&self) -> bool {
        routes().undecided(&self.prefix)
    }

    /// Why the server does not answer, as far as the app knows.
    pub(crate) fn why_silent(&self) -> &'static str {
        fit::why_silent(&routes(), &self.prefix)
    }

    /// Whether a Mac is known to read there what iCloud holds. No Linux server ever is, also one this app has not told
    /// apart yet, as where it ended before it noted which servers are.
    pub(crate) fn icloud_leads_there(&self) -> bool {
        known_ids()
            .inspect_err(|why| eprintln!("companion: which servers are Macs cannot be read: {why}"))
            .is_ok_and(|ids| ids.has_mac(&self.prefix))
    }

    /// Whether what waited may go now: directly, to its refusal, or over iCloud where `account`, the one it was written
    /// for, is the current one.
    pub(crate) fn is_open(&self, account: bool) -> bool {
        !matches!(self.way(), Way::ICloud) || (account && self.icloud_leads_there())
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::wire::UNKNOWN_COMMAND;
    use ide_companion::{Device, Snapshot};
    use ide_wire_types::Refusal;
    use ide_wire_types::refusal::{FAILED, NO_COMMON_PROTOCOL};

    use super::super::tests::server;
    use super::*;

    fn linux(routes: &mut Routes, prefix: &str, server: &Server) {
        routes.was_direct_only(prefix, server.fingerprint());
        routes.answered(prefix.to_owned(), server);
    }

    /// `routes` after a read that `server` did not answer.
    fn stopped(routes: Routes, server: &Server) -> Routes {
        let routes = Mutex::new(routes);
        rounds::read(&routes, std::slice::from_ref(server), &|_| None, &|_| {});
        routes.into_inner().unwrap()
    }

    fn hung_up() -> io::Error {
        io::ErrorKind::TimedOut.into()
    }

    #[test]
    fn a_server_that_answers_is_asked_directly_and_a_mac_that_does_not_over_icloud() {
        let (mut routes, mac) = (Routes::new(), server("mac", 1));
        let route = Route::to("mac.1-a3");
        assert_eq!(route.way_in(&routes), Way::ICloud, "nobody answered yet");
        routes.answered("mac.1".to_owned(), &mac);
        assert_eq!(route.way_in(&routes), Way::Direct(Box::new(mac.clone())));
        let routes = stopped(routes, &mac);
        assert_eq!(route.way_in(&routes), Way::ICloud);
        assert_eq!(route.failed_in(&routes, &hung_up()), Failed::ICloud);
        assert_eq!(route.unread_in(&routes, &hung_up()), Unread::ICloud);
    }

    #[test]
    fn a_linux_server_is_asked_directly_also_while_it_is_silent() {
        let (mut routes, box_) = (Routes::new(), server("box", 1));
        linux(&mut routes, "srv.1", &box_);
        let routes = stopped(routes, &box_);
        let route = Route::to("srv.1-a3");
        assert_eq!(route.way_in(&routes), Way::Direct(Box::new(box_)));
        assert!(matches!(route.failed_in(&routes, &hung_up()), Failed::Silent(words) if !words.is_empty()));
        assert!(matches!(route.unread_in(&routes, &hung_up()), Unread::Silent(_)));
    }

    #[test]
    fn a_silent_server_that_turned_the_app_away_says_why() {
        let (mut routes, box_) = (Routes::new(), server("box", 1));
        linux(&mut routes, "srv.1", &box_);
        routes.refused(&box_);
        let route = Route::to("srv.1-a3");
        assert_eq!(route.unanswered_in(&routes), Failed::Silent(fit::unpaired()));
    }

    #[test]
    fn a_refusal_stays_one_and_a_passing_one_takes_the_other_way() {
        let (mut routes, mac) = (Routes::new(), server("mac", 1));
        routes.answered("mac.1".to_owned(), &mac);
        let route = Route::to("mac.1-a3");
        let failed = |code: &str| route.failed_in(&routes, &Refusal::coded(code, "Nein.").into());
        assert_eq!(failed(UNKNOWN_COMMAND), Failed::TooOld);
        assert_eq!(failed("forbidden"), Failed::Refused("Nein.".to_owned()));
        assert_eq!(failed(FAILED), Failed::ICloud, "the server itself stumbled");
    }

    #[test]
    fn only_a_linux_servers_refusal_means_there_is_no_thread() {
        let (mut routes, mac, box_) = (Routes::new(), server("mac", 1), server("box", 2));
        routes.answered("mac.1".to_owned(), &mac);
        linux(&mut routes, "srv.1", &box_);
        let refused = |code: &str| io::Error::from(Refusal::coded(code, "Nein."));
        let linux = Route::to("srv.1-a3");
        assert_eq!(linux.unread_in(&routes, &refused("unknown_session")), Unread::Missing);
        assert!(
            matches!(
                linux.unread_in(&routes, &refused(NO_COMMON_PROTOCOL)),
                Unread::Silent(_)
            ),
            "it says nothing about the thread"
        );
        let mac = Route::to("mac.1-a3");
        assert_eq!(mac.unread_in(&routes, &refused("unknown_session")), Unread::ICloud);
    }

    #[test]
    fn what_a_server_only_lists_goes_nowhere_whoever_answers() {
        let (mut routes, box_) = (Routes::new(), server("box", 1));
        let route = Route::to("direct:5f1c:t3");
        routes.answered(route.prefix().to_owned(), &box_);
        assert_eq!(route.way_in(&routes), Way::Listed(fit::no_phone()));
        assert!(route.is_open(false), "its refusal is told at once");
        assert_eq!(Route::to("srv.1-a3").only_listed(), None);
    }

    #[test]
    fn a_snapshot_of_a_linux_server_binds_its_route_to_the_direct_way() {
        let (mut routes, box_) = (Routes::new(), server("box", 1));
        let snapshot = Snapshot {
            device: Device::Linux,
            prefix: "srv.7".to_owned(),
            ..Snapshot::default()
        };
        routes.answered("srv.7".to_owned(), &box_);
        let route = Route::to("srv.7-a1");
        assert_eq!(route.unanswered_in(&routes), Failed::ICloud);
        routes.note_kind(&snapshot, box_.fingerprint());
        assert!(matches!(route.unanswered_in(&routes), Failed::Silent(_)));
    }

    #[test]
    fn nothing_waits_for_icloud_where_no_mac_is_known_to_read_it() {
        assert!(!Route::to("nobody.1-a3").is_open(true));
    }
}
