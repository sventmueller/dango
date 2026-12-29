//! What an iPhone's command is about.

use super::Action;

impl Action {
    /// The workspace or session the command is about, whose id starts with its Mac's prefix.
    pub fn target(&self) -> &str {
        match self {
            Action::Prompt { session, .. }
            | Action::Answer { session, .. }
            | Action::Stop { session }
            | Action::StopTask { session, .. }
            | Action::Configure { session, .. }
            | Action::SetMode { session, .. }
            | Action::Restore { session, .. }
            | Action::Interrupt { session }
            | Action::Close { session }
            | Action::TypeLine { session, .. }
            | Action::TypeKeys { session, .. }
            | Action::TypeText { session, .. }
            | Action::Order { session, .. } => session,
            Action::NewThread { workspace, .. }
            | Action::Commit { workspace, .. }
            | Action::Push { workspace, .. }
            | Action::RerunCi { workspace, .. }
            | Action::FixCi { workspace, .. }
            | Action::NewOrder { workspace, .. }
            | Action::CreateFile { workspace, .. }
            | Action::SaveFile { workspace, .. }
            | Action::NewTerminal { workspace, .. }
            | Action::RemoveWorkspace { workspace, .. }
            | Action::TrustWorkspace { workspace, .. } => workspace,
            Action::CreateWorkspace { server, .. } | Action::Say { server, .. } => server,
            Action::Fetch(want) => want.target(),
            Action::Watch { sessions } => sessions.first().map_or("", String::as_str),
            Action::UseAccount { target, .. } | Action::ReadUsage { target } | Action::Unknown { target } => target,
        }
    }

    /// The id [`Action::target`] reads, to readdress the command, as the server does for what a Mac client carries out;
    /// `None` for a `Watch`, which names many.
    pub fn target_mut(&mut self) -> Option<&mut String> {
        match self {
            Action::Prompt { session, .. }
            | Action::Answer { session, .. }
            | Action::Stop { session }
            | Action::StopTask { session, .. }
            | Action::Configure { session, .. }
            | Action::SetMode { session, .. }
            | Action::Restore { session, .. }
            | Action::Interrupt { session }
            | Action::Close { session }
            | Action::TypeLine { session, .. }
            | Action::TypeKeys { session, .. }
            | Action::TypeText { session, .. }
            | Action::Order { session, .. } => Some(session),
            Action::NewThread { workspace, .. }
            | Action::Commit { workspace, .. }
            | Action::Push { workspace, .. }
            | Action::RerunCi { workspace, .. }
            | Action::FixCi { workspace, .. }
            | Action::NewOrder { workspace, .. }
            | Action::CreateFile { workspace, .. }
            | Action::SaveFile { workspace, .. }
            | Action::NewTerminal { workspace, .. }
            | Action::RemoveWorkspace { workspace, .. }
            | Action::TrustWorkspace { workspace, .. } => Some(workspace),
            Action::CreateWorkspace { server, .. } | Action::Say { server, .. } => Some(server),
            Action::Fetch(want) => Some(want.target_mut()),
            Action::Watch { .. } => None,
            Action::UseAccount { target, .. } | Action::ReadUsage { target } | Action::Unknown { target } => {
                Some(target)
            }
        }
    }
}
