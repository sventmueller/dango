//! ssh's questions while a connection opens (E25): passwords, an unknown host key, one-time codes. ssh starts the
//! program `SSH_ASKPASS` names with the question as its argument and reads the answer from its output. The app names
//! itself; started that way it asks the running app over a socket the app listens on, and the app answers from the
//! keychain or a sheet at the workspace's window. The transport is shared with git's questions (E362).

pub use ide_core::askpass::{
    Kind, Listener, Question, Reply, Request, SOCKET_VAR, TOKEN_VAR, environment, helper, kind, remove_stale,
    socket_path, token,
};
