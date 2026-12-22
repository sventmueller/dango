//! What the server keeps of its agent sessions' calls across a restart (docs/phase-30.md): the prompts it answers for
//! until their agent took them ([`kept_prompts`]) and the calls a Mac client sent under an id of their own, each run
//! once ([`run_once`]).

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

pub mod kept_prompts;
pub mod run_once;
