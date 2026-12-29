//! The program launchd starts for the server's first question; see the library for what it is.

#[cfg(target_os = "macos")]
mod run;

fn main() {
    #[cfg(target_os = "macos")]
    if let Err(error) = run::run() {
        ide_core::diag::report("reading the Mac's sources", error);
        std::process::exit(1);
    }
}
