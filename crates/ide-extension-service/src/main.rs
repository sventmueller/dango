//! The extension service in the app bundle, which macOS starts when the app first needs it. With `--stdin` it serves
//! the socket at its standard input, for tests and for a build without a bundle.

use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::ExitCode;

/// Serves the app until it hangs up, and whether that went well; what did not goes to the standard error.
fn serve(stream: OwnedFd) -> bool {
    let cache = ide_extension_service::cache_folder()
        .inspect_err(|error| eprintln!("compiled code is not kept: {error}"))
        .ok();
    match ide_extension_service::serve(UnixStream::from(stream), cache.as_deref()) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("the connection to the app failed: {error}");
            false
        }
    }
}

fn main() -> ExitCode {
    if std::env::args().any(|arg| arg == "--stdin") {
        return match std::io::stdin().as_fd().try_clone_to_owned() {
            Ok(stream) => {
                if serve(stream) {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                }
            }
            Err(error) => {
                eprintln!("no socket at the standard input: {error}");
                ExitCode::FAILURE
            }
        };
    }
    #[cfg(target_os = "macos")]
    ide_extension_wire::xpc::serve(|stream| {
        if !serve(stream) {
            std::process::exit(1);
        }
    });
    #[cfg(not(target_os = "macos"))]
    ExitCode::FAILURE
}
