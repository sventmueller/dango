//! Codex through its own app-server protocol ("SDK first, ACP as fallback"): `ide_session::prepare` starts
//! `codex app-server` when the installed Codex is a release this build speaks, and the `codex-acp` adapter on the
//! PATH otherwise. The session fills the same thread model, and its settings show in the composer as an ACP agent's
//! do, under the names Codex gives them.

pub(super) mod remote;
