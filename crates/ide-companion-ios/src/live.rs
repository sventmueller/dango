//! The live terminal (docs/phase-33.md): a terminal's own screen on the iPhone, fed by the server's framed stream while
//! the direct way leads there and by its last lines over iCloud otherwise, with a bar of the keys its program needs.

#[cfg(target_os = "ios")]
mod bar;
#[cfg(target_os = "ios")]
mod canvas;
mod chips;
#[cfg(target_os = "ios")]
mod controller;
mod fold;
mod frames;
mod keys;
mod screen;
mod stream;
#[cfg(target_os = "ios")]
mod switcher;

#[cfg(target_os = "ios")]
pub(crate) use controller::{LiveController, Place};

#[cfg(test)]
mod tests;
