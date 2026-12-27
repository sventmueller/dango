//! The program an agent starts as its tool server: `ide-mcp [--thread <id> | --client <agent>]`. It lies in the folder
//! the server listens in.

#![forbid(unsafe_code)]

use std::io;
use std::path::Path;
use std::process::ExitCode;

fn serve() -> io::Result<()> {
    let program = std::env::current_exe()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    ide_mcp::program::serve(&args, program.parent().unwrap_or(Path::new("/")))
}

fn main() -> ExitCode {
    match serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}: {error}", ide_mcp::PROGRAM);
            ExitCode::FAILURE
        }
    }
}
