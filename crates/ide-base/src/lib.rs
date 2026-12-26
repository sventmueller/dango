//! What messages and kept files are made of without an operating system behind them: the JSON forms other versions
//! and programs read ([`json`], [`image_text`]), values a newer version added ([`unknown`]), the `Content-Length`
//! [`framing`] of streams, the headers of a [`tar`] stream, the [`actor`] behind a change, which [`addresses`] are private, and
//! the [`reading`] of a source one read at a time. It needs
//! serde and the standard library alone, so every program of the project builds it, the one on the iPhone too;
//! `ide-core`, `ide-process` and `ide-thread` hand most of it on under their own names.

#![deny(clippy::indexing_slicing)]

pub mod actor;
pub mod addresses;
pub mod framing;
pub mod image_text;
pub mod json;
pub mod reading;
pub mod tar;
pub mod unknown;
