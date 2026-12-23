//! What the self-test reads of remote workspaces and answers their sheets with.

use super::{Remote, Remotes};
use crate::{ask, sheet};

impl Remotes {
    /// Answers the question of ssh a sheet asks now with `text`, as typing it and the first button would, or cancels
    /// with `None`; its heading, if one asked.
    pub(crate) fn answer_shown(&self, text: Option<&str>) -> Option<String> {
        ask::answer_shown(&self.shared, text)
    }

    /// Fills the sheet that asks for a machine with `values` for host, port, user, password and folder and presses its
    /// first button, or with `None` its second; whether one asked.
    pub(crate) fn fill_shown(&self, values: Option<&[&str]>) -> bool {
        sheet::fill_shown(&self.shared, values)
    }
}

impl Remote {
    /// The programs it stands in for there, sorted, for the self-test.
    pub(crate) fn stand_ins(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.bin)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|name| !name.starts_with('.'))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

/// What the self-test makes the last look at the host have found, and what it then does about the server there.
pub enum ServerStep {
    /// The host is a Linux machine of `arch` with the server `server` (version, installed by the app) or none.
    Found {
        arch: Option<&'static str>,
        server: Option<(&'static str, bool)>,
    },
    /// The sheet that offers to install a server, for a program that does not exist.
    Offer,
    /// An upload that ended `ending` ("linger", "noexec", "failed"), as when the user asked or, with `asked` false,
    /// as an update.
    Installed { ending: &'static str, asked: bool },
    /// An update of a program that does not exist, in the background.
    Update,
    /// Removing the server through the connection there.
    Remove,
    /// Forgets that the user declined a server on the host.
    Undecline,
}

impl Remote {
    /// Runs `step` of the server on the host.
    pub(crate) fn server_step(self: &std::rc::Rc<Self>, step: ServerStep) {
        let missing = std::path::PathBuf::from("/nonexistent/ide-server");
        match step {
            ServerStep::Found { arch, server } => {
                self.found_server(ide_remote::server::Found {
                    arch,
                    server: server.map(|(version, ours)| ide_remote::server::Server {
                        version: version.to_string(),
                        ours,
                    }),
                });
            }
            ServerStep::Offer => self.offer(missing),
            ServerStep::Installed { ending, asked } => {
                let result = match ending {
                    "linger" => Ok(ide_remote::server::Setup {
                        systemd: true,
                        linger: Some(false),
                    }),
                    "noexec" => Err(ide_remote::server::Failed::CannotRun),
                    other => Err(ide_remote::server::Failed::Other(other.to_string())),
                };
                self.installed(result, "0.0.0", asked);
            }
            ServerStep::Update => self.install(missing, false),
            ServerStep::Remove => self.remove_server(),
            ServerStep::Undecline => super::server::set_declined(&self.target().account(), false),
        }
    }

    /// Whether the user declined a server on the host.
    pub(crate) fn server_declined(&self) -> bool {
        super::server::declined(&self.target().account())
    }
}
