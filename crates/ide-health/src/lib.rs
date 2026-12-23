//! How a run of the app fares, kept on this Mac (E355): how long its start took to get where ([`startup`]), a main
//! thread that hangs, with the callback it is in and its frames ([`liveness`], [`main_stack`]), an earlier run that
//! ended without quitting and what it left about why ([`unclean_exit`]), and the app's own logs that hold it all
//! ([`app_log`], [`log_file`]).

#![deny(unsafe_code)]

pub mod app_log;
pub mod liveness;
pub mod log_file;
#[expect(
    unsafe_code,
    reason = "suspends the main thread to read its frames, and names them through dladdr"
)]
pub mod main_stack;
pub mod startup;
pub mod unclean_exit;
