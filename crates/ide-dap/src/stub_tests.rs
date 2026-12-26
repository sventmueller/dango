//! Stand-ins for the programs the crate runs, such as `cargo`, `go` or `python3`: shell scripts in a folder of
//! their own that print what a test wants and log how they were called.

use std::path::Path;

pub(crate) use ide_core::testing::scratch as folder;

/// Writes `body` as the executable shell script `path`.
pub(crate) fn script(path: &Path, body: &str) {
    ide_core::testing::executable(path, format!("#!/bin/sh\n{body}"));
}

/// The text `text` prints when a script runs it, without the shell reading anything in it.
pub(crate) fn printed(text: &str) -> String {
    format!("cat <<'STUB_END'\n{text}\nSTUB_END\n")
}

/// The login shell's environment the tests give: the stubs in `bin` first, then `/bin` for `cat` and `sleep`.
pub(crate) fn env(bin: &Path, more: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut env = vec![("PATH".to_string(), format!("{}:/bin", bin.display()))];
    env.extend(more.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())));
    env
}
