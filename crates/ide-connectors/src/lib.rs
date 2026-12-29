//! Connectors (docs/phase-42.md): the services a user connects once for all agents of a server. [`mcp`] speaks with a
//! service, [`signin`] signs in there, [`recipe`] says what each action does, [`rights`] when the user is asked, and
//! [`schema`] checks what an agent wants to send, and [`blocks`] switches off what turned out bad. Mailboxes, feeds, web services and databases
//! are the crate's own part. A [`desk::Desk`] keeps the connections of a server and uses them; asking the user is the
//! server's part.

#![forbid(unsafe_code)]

pub mod address;
pub mod blocks;
mod book;
pub mod desk;
mod feed;
pub mod mail;
pub mod marks;
pub mod mcp;
pub mod news;
pub mod own;
pub mod recipe;
pub mod rights;
pub mod schema;
pub mod signin;
mod sql;
pub mod vault;
mod web;
pub mod wire;
