//! The user's changes on the page, one after the other: the server takes a choice only whole, so each is worked out from
//! what it answered to the one before.

use std::collections::VecDeque;
use std::path::PathBuf;

use ide_central::wire::{Call, CentralSettings, CentralSources, QuietHours};

use ide_central::model::settings::{Reach, service_switched, services_turned, switched};

/// What the user changed.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Edit {
    Reach(Reach),
    Project {
        workspace: String,
        on: bool,
    },
    Services(Reach),
    Service {
        connection: String,
        on: bool,
    },
    AddFolders(Vec<PathBuf>),
    DropFolder(PathBuf),
    /// Whether there is a central workspace at all.
    Switch(bool),
    Quiet(Option<QuietHours>),
    /// For how many days the conversation is kept.
    Keep(u32),
}

impl Edit {
    /// What it asks of a server that has `settings` and `sources`; none while that is not known.
    fn call(self, settings: Option<&CentralSettings>, sources: Option<&CentralSources>) -> Option<Call> {
        let folders = || sources.map(|sources| sources.folders.iter().map(|one| one.folder.clone()));
        Some(match self {
            Edit::Reach(reach) => Call::ChooseProjects {
                projects: reach.turned(settings?),
            },
            Edit::Project { workspace, on } => Call::ChooseProjects {
                projects: switched(settings?, &workspace, on),
            },
            Edit::Services(reach) => Call::ChooseConnections {
                connections: services_turned(reach, sources?),
            },
            Edit::Service { connection, on } => Call::ChooseConnections {
                connections: service_switched(sources?, &connection, on),
            },
            Edit::AddFolders(picked) => {
                let mut folders: Vec<PathBuf> = folders()?.collect();
                for folder in picked {
                    if !folders.contains(&folder) {
                        folders.push(folder);
                    }
                }
                Call::ChooseFolders { folders }
            }
            Edit::DropFolder(folder) => Call::ChooseFolders {
                folders: folders()?.filter(|one| *one != folder).collect(),
            },
            Edit::Switch(on) => Call::SwitchCentral { on },
            Edit::Quiet(hours) => Call::KeepQuiet { hours },
            Edit::Keep(days) => Call::KeepTalk { days },
        })
    }
}

#[derive(Debug, Default)]
pub(super) struct Turns {
    waiting: VecDeque<Edit>,
    under_way: bool,
    /// Changes whenever an answer asked for before may no longer be what the server has.
    turn: u64,
    /// An answer was passed over, which may have said something new.
    missed: bool,
}

impl Turns {
    pub(super) fn add(&mut self, edit: Edit) {
        self.waiting.push_back(edit);
    }

    /// The next change to ask for, with its turn; none while one is under way or none waits.
    pub(super) fn next(
        &mut self,
        settings: Option<&CentralSettings>,
        sources: Option<&CentralSources>,
    ) -> Option<(u64, Call)> {
        while !self.under_way {
            if let Some(call) = self.waiting.pop_front()?.call(settings, sources) {
                self.under_way = true;
                self.turn += 1;
                return Some((self.turn, call));
            }
        }
        None
    }

    /// The change of `turn` was answered; whether that still counts.
    pub(super) fn answered(&mut self, turn: u64) -> bool {
        let counts = self.under_way && self.turn == turn;
        if counts {
            self.under_way = false;
            self.turn += 1;
        }
        counts
    }

    /// The change of `turn` failed, so those that wait are forgotten and the user looks at what the server has first;
    /// whether that still counts.
    pub(super) fn failed(&mut self, turn: u64) -> bool {
        let counts = self.under_way && self.turn == turn;
        if counts {
            self.waiting.clear();
        }
        counts
    }

    /// Forgets all, as another server is asked from now on.
    pub(super) fn begin_anew(&mut self) {
        *self = Turns {
            turn: self.turn + 1,
            ..Turns::default()
        };
    }

    /// The turn in which something is read.
    pub(super) fn turn(&self) -> u64 {
        self.turn
    }

    /// Whether what was read in `turn` is still what the server has.
    pub(super) fn holds(&mut self, turn: u64) -> bool {
        let holds = self.turn == turn && !self.under_way;
        self.missed |= !holds;
        holds
    }

    /// Whether the user's changes are through.
    pub(super) fn is_settled(&self) -> bool {
        !self.under_way && self.waiting.is_empty()
    }

    /// Whether something is to be read again now that the changes are through.
    pub(super) fn reads_again(&mut self) -> bool {
        self.is_settled() && std::mem::take(&mut self.missed)
    }
}

#[cfg(test)]
mod tests {
    use ide_central::wire::{ConnectionChoice, FolderChoice, VisibleConnections};

    use super::*;

    fn sources(allowed: &[&str], folders: &[&str]) -> CentralSources {
        let ids = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect::<Vec<_>>();
        CentralSources {
            connections: VisibleConnections::Only {
                connections: ids(allowed),
            },
            choices: (["a", "b"].iter())
                .map(|id| ConnectionChoice {
                    connection: (*id).to_owned(),
                    name: (*id).to_owned(),
                    visible: allowed.contains(id),
                })
                .collect(),
            folders: (folders.iter())
                .map(|folder| FolderChoice {
                    folder: PathBuf::from(folder),
                    refused: None,
                })
                .collect(),
            ..CentralSources::default()
        }
    }

    fn off(connection: &str) -> Edit {
        Edit::Service {
            connection: connection.into(),
            on: false,
        }
    }

    fn only(connections: &[&str]) -> Call {
        Call::ChooseConnections {
            connections: VisibleConnections::Only {
                connections: connections.iter().map(|id| (*id).to_owned()).collect(),
            },
        }
    }

    #[test]
    fn of_two_services_switched_off_at_once_neither_comes_back() {
        let mut turns = Turns::default();
        let before = sources(&["a", "b"], &[]);
        turns.add(off("a"));
        let (first, call) = turns.next(None, Some(&before)).expect("the first");
        assert_eq!(call, only(&["b"]));
        turns.add(off("b"));
        assert_eq!(turns.next(None, Some(&before)), None, "it waits for the answer");
        assert!(turns.answered(first) && !turns.is_settled());
        let (second, call) = turns.next(None, Some(&sources(&["b"], &[]))).expect("the second");
        assert_eq!(call, only(&[]));
        assert!(turns.answered(second) && turns.is_settled());
    }

    #[test]
    fn folders_are_added_to_and_taken_from_what_the_server_has_then() {
        let call = |edit: Edit, has: &[&str]| edit.call(None, Some(&sources(&[], has)));
        let folders = |folders: &[&str]| {
            Some(Call::ChooseFolders {
                folders: folders.iter().map(PathBuf::from).collect(),
            })
        };
        assert_eq!(call(Edit::DropFolder("/a".into()), &["/a", "/b"]), folders(&["/b"]));
        let add = Edit::AddFolders(vec!["/b".into(), "/c".into()]);
        assert_eq!(call(add.clone(), &["/b"]), folders(&["/b", "/c"]));
        assert_eq!(add.call(None, None), None, "nothing is written over what is not known");
    }

    #[test]
    fn what_was_read_before_a_change_does_not_count_after_it() {
        let mut turns = Turns::default();
        let read = turns.turn();
        assert!(turns.holds(read) && !turns.reads_again());
        turns.add(Edit::Switch(true));
        let (turn, _) = turns.next(None, None).expect("a change");
        let meanwhile = turns.turn();
        assert!(!turns.holds(read) && !turns.holds(meanwhile), "the change is under way");
        assert!(!turns.reads_again());
        assert!(turns.answered(turn));
        assert!(turns.reads_again() && !turns.reads_again());
        assert!(
            !turns.holds(meanwhile),
            "the server may have answered it before the change"
        );
        assert!(turns.reads_again());
    }

    #[test]
    fn after_a_failure_nothing_goes_before_the_server_was_read_again() {
        let mut turns = Turns::default();
        let has = sources(&["a", "b"], &[]);
        turns.add(off("a"));
        turns.add(off("b"));
        let (turn, _) = turns.next(None, Some(&has)).expect("a change");
        assert!(turns.failed(turn));
        turns.add(off("b"));
        assert_eq!(
            turns.next(None, Some(&has)),
            None,
            "the first may have arrived all the same"
        );
        assert!(turns.answered(turn));
        let next = turns.next(None, Some(&sources(&["b"], &[])));
        assert_eq!(next.map(|(_, call)| call), Some(only(&[])));
    }

    #[test]
    fn a_change_for_one_server_never_reaches_another() {
        let mut turns = Turns::default();
        let has = sources(&["a", "b"], &[]);
        turns.add(off("a"));
        turns.add(off("b"));
        let (turn, _) = turns.next(None, Some(&has)).expect("a change");
        turns.begin_anew();
        assert!(!turns.failed(turn) && !turns.answered(turn) && turns.is_settled());
        assert_eq!(turns.next(None, Some(&has)), None);
    }
}
