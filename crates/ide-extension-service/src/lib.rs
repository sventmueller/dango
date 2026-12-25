//! The service that runs extensions (E548): their WebAssembly components and grammars, in a process of its own that may
//! reach neither network nor files.

#![deny(unsafe_code)]

mod bindings;
mod colours;
mod contain;
mod embeds;
mod engine;
mod extension;
mod files;
mod grammar;
mod guest;
mod host;
mod line;
mod resources;
mod serve;
mod version;

pub use engine::cache_folder;
pub use serve::serve;
