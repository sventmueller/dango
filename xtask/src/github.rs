//! The repository on GitHub and the program that talks to it.

use std::process::Command;

use crate::root;

pub(crate) const REPOSITORY: &str = "sventmueller/dango";

pub(crate) fn gh(args: &[&str]) -> Command {
    let mut command = Command::new("gh");
    command.args(args).current_dir(root());
    command
}
