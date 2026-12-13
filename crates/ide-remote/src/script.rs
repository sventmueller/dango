//! What runs on the other machine. ssh hands its command to the user's login shell there, which may be sh, bash, zsh,
//! fish or csh, each quoting differently; so the real script travels in base64 and runs in `/bin/sh`, as the shell
//! integration over SSH (F89) does.

use base64::Engine as _;

/// `text` in single quotes for `/bin/sh`.
pub(crate) fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Shell code that sets `$_ide_server` to the Dango server's program there, empty where the host has none: from the
/// `PATH`, else where the app installs it (E119), since a command over ssh gets no login files to extend the `PATH`.
pub const FIND_SERVER: &str = r#"_ide_server=$(command -v ide-server 2>/dev/null)||{ _ide_server="$HOME/.local/bin/ide-server";[ -x "$_ide_server" ]||_ide_server=;};"#;

/// `then` where the host has a Dango server, which it calls as `"$_ide_server"`; else the script ends with 127.
pub fn with_server(then: &str) -> String {
    format!(r#"{FIND_SERVER}[ -n "$_ide_server" ]||exit 127;{then}"#)
}

/// The shell command `command` for a terminal on the host in `folder`, run in the terminal named `name` of the Dango
/// server there when the host has one, so the shell outlives the connection and the next one joins it (E296); else as
/// it is. The server files the terminal under the folder it starts in, so it starts in `folder`.
pub fn through_server(command: &str, name: &str, folder: &str) -> String {
    let into = there(folder).map_or_else(String::new, |folder| format!("cd {folder} 2>/dev/null;"));
    format!(
        r#"{FIND_SERVER}{into}if [ -n "$_ide_server" ]; then exec "$_ide_server" run --name {} -- /bin/sh -c {}; else {command}; fi"#,
        quote(name),
        quote(command),
    )
}

/// `folder` for `/bin/sh` on the host, with `~` as the home folder there; `None` for the home folder itself.
fn there(folder: &str) -> Option<String> {
    match folder.strip_prefix("~/") {
        _ if folder.is_empty() => None,
        Some(rest) => Some(format!("\"$HOME\"/{}", quote(rest))),
        None if folder == "~" => Some("\"$HOME\"".to_string()),
        None => Some(quote(folder)),
    }
}

/// A command for ssh that runs `script` in `/bin/sh` on the other machine, whatever the user's login shell there is:
/// on the way it holds only base64 and characters every shell takes literally inside single quotes.
pub fn through_any_shell(script: &str) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(script.as_bytes());
    // macOS's base64 decodes with -D, older ones only with it; GNU and BusyBox with -d.
    format!("exec /bin/sh -c 'eval \"$(printf %s {encoded}|base64 -d 2>/dev/null||printf %s {encoded}|base64 -D)\"'")
}

/// The script that starts `program` with `args` and the variables `env` in `folder` (the home folder when empty):
/// with the `PATH` the user's login shell sets, since a command over ssh gets none of the login files, and the usual
/// folders of user-installed programs after it.
pub fn agent_script(folder: &str, program: &str, args: &[String], env: &[(String, String)]) -> String {
    let mut script = String::from(concat!(
        r#"p=$("${SHELL:-/bin/sh}" -lc 'printf %s "$PATH"' </dev/null 2>/dev/null);"#,
        r#"[ -n "$p" ]&&PATH=$p;PATH="$PATH:$HOME/.local/bin:$HOME/.npm-global/bin:/opt/homebrew/bin:/usr/local/bin";"#,
        "export PATH;",
    ));
    if let Some(folder) = there(folder) {
        script.push_str(&format!("cd {folder}||exit 1;"));
    }
    script.push_str("exec env");
    for (name, value) in env {
        script.push(' ');
        script.push_str(&quote(&format!("{name}={value}")));
    }
    script.push(' ');
    script.push_str(&quote(program));
    for arg in args {
        script.push(' ');
        script.push_str(&quote(arg));
    }
    script
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_goes_through_the_server_only_where_the_host_has_one() {
        let script = through_server("cd '/w' && exec zsh -l", "t'1", "/w");
        assert!(script.starts_with(&format!("{FIND_SERVER}cd '/w' 2>/dev/null;")));
        assert!(
            !through_server("exec zsh -l", "t", "").contains("cd "),
            "the home folder is where ssh starts"
        );
        assert!(script.ends_with(
            "then exec \"$_ide_server\" run --name 't'\\''1' -- /bin/sh -c 'cd '\\''/w'\\'' && exec zsh -l'; else cd '/w' \
             && exec zsh -l; fi"
        ));
    }

    #[test]
    fn the_server_is_found_in_the_path_or_where_the_app_installs_it() {
        let dir = ide_core::testing::scratch("remote-find-server");
        let home = dir.join("home");
        let path = dir.join("path");
        std::fs::create_dir_all(home.join(".local/bin")).unwrap();
        std::fs::create_dir_all(&path).unwrap();
        let find = |home: &std::path::Path| {
            let output = std::process::Command::new("/bin/sh")
                .args(["-c", &with_server(r#"printf %s "$_ide_server""#)])
                .env("HOME", home)
                .env("PATH", format!("{}:/usr/bin:/bin", path.display()))
                .output()
                .unwrap();
            (
                output.status.code(),
                String::from_utf8_lossy(&output.stdout).into_owned(),
            )
        };
        assert_eq!(find(&home), (Some(127), String::new()), "none there");
        let installed = home.join(".local/bin/ide-server");
        std::fs::write(&installed, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&installed, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert_eq!(find(&home), (Some(0), installed.to_string_lossy().into_owned()));
        let in_path = path.join("ide-server");
        std::fs::copy(&installed, &in_path).unwrap();
        assert_eq!(
            find(&home),
            (Some(0), in_path.to_string_lossy().into_owned()),
            "the PATH first"
        );
    }

    #[test]
    fn quoting_keeps_every_character_as_it_is() {
        let tricky = r#"it's "$HOME" `x` \n !"#;
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &format!("printf %s {}", quote(tricky))])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), tricky);
    }

    #[test]
    fn the_command_holds_nothing_a_shell_would_read_and_runs_the_script() {
        let script = r#"printf '%s|' "it's" "$((1+1))""#;
        let command = through_any_shell(script);
        let inner = command
            .strip_prefix("exec /bin/sh -c '")
            .and_then(|rest| rest.strip_suffix('\''))
            .unwrap();
        assert!(!inner.contains(['\'', '\\', '!', '\n']), "{inner}");
        for shell in ["/bin/sh", "/bin/zsh", "/bin/bash"] {
            let output = std::process::Command::new(shell)
                .args(["-c", &command])
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&output.stdout), "it's|2|", "{shell}");
        }
    }

    #[test]
    fn the_agent_starts_in_its_folder_with_its_arguments_and_variables() {
        let dir = ide_core::testing::scratch("remote-agent-script");
        let folder = dir.join("my project");
        std::fs::create_dir_all(&folder).unwrap();
        let script = agent_script(
            &folder.to_string_lossy(),
            "/bin/sh",
            &[
                "-c".into(),
                r#"printf '%s|' "$PWD" "$ENTRY" "$1""#.into(),
                "x".into(),
                "a b'c".into(),
            ],
            &[("ENTRY".into(), "tapa's".into())],
        );
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &through_any_shell(&script)])
            .env("SHELL", "/bin/sh")
            .output()
            .unwrap();
        let shown = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(shown.ends_with("my project|tapa's|a b'c|"), "{shown}");
        let missing = agent_script("/no/such/folder", "/bin/echo", &[], &[]);
        let status = std::process::Command::new("/bin/sh")
            .args(["-c", &missing])
            .status()
            .unwrap();
        assert!(!status.success(), "a missing folder ends the start");
    }
}
