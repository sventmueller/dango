use std::os::unix::net::UnixListener;
use std::process::Stdio;

use super::*;

/// A hull with everything beside it that it has to keep out.
struct Scene {
    scratch: ide_core::testing::Scratch,
    hull: Hull,
}

fn scene(name: &str) -> Scene {
    let scratch = ide_core::testing::scratch(name);
    for folder in ["home", "temp", "project/.git", "worktree/.git", "secret"] {
        std::fs::create_dir_all(scratch.join(folder)).unwrap();
    }
    std::fs::write(scratch.join("project/readme"), "hello").unwrap();
    std::fs::write(scratch.join("secret/key"), "hush").unwrap();
    std::fs::write(scratch.join("home/config"), "kept").unwrap();
    std::os::unix::fs::symlink(scratch.join("secret/key"), scratch.join("project/link")).unwrap();
    let hull = Hull::new(&[], &scratch.join("home"), &scratch.join("temp"))
        .reads(&[scratch.join("project")])
        .writes(&[scratch.join("worktree")])
        .fixed(&[scratch.join("home/config")]);
    Scene { scratch, hull }
}

impl Scene {
    /// Whether `script` succeeds in the hull.
    fn runs(&self, script: &str) -> bool {
        let mut command = (self.hull)
            .command(Path::new("/bin/sh"), &self.scratch.join("project"))
            .unwrap();
        command.args(["-c", script]).env("AT", self.scratch.path());
        let status = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        status.unwrap().success()
    }
}

/// Whether this system can start a hull at all, which a container without namespaces cannot.
fn starts(scene: &Scene) -> bool {
    cfg!(target_os = "macos") || scene.runs("exit 0")
}

#[test]
fn an_agent_reads_and_writes_only_what_its_hull_names() {
    let scene = scene("hull-files");
    if !starts(&scene) {
        return;
    }
    for open in [
        "cat readme",
        "echo x > \"$HOME/new\"",
        "echo x > \"$TMPDIR/new\"",
        "echo x > \"$AT/worktree/new\"",
        "cat \"$HOME/config\"",
    ] {
        assert!(scene.runs(open), "{open}");
    }
    for shut in [
        "cat \"$AT/secret/key\"",
        "cat link",
        "ls \"$AT/secret\"",
        "ls \"$AT\" | grep secret",
        "ls -d /Users/*/Library || ls -d /home/*/.local",
        "ls /opt/*",
        "echo x > readme",
        "echo x > \"$AT/worktree/.git/config\"",
        "echo x > \"$HOME/config\"",
        "mv \"$HOME/config\" \"$HOME/other\"",
    ] {
        assert!(!scene.runs(shut), "{shut}");
    }
    // Under Linux it may land in a `/tmp` of the hull's own.
    scene.runs("echo x > \"$AT/new\"");
    assert!(!scene.scratch.join("new").exists());
}

#[test]
fn an_agent_gets_no_variable_of_the_server() {
    let scene = scene("hull-variables");
    if !starts(&scene) {
        return;
    }
    // Cargo sets this one for every test.
    assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
    assert!(scene.runs("test -z \"$CARGO_MANIFEST_DIR\""));
    assert!(scene.runs("test \"$HOME\" = \"$(cd \"$AT/home\" && pwd -P)\""));
}

#[test]
fn an_agent_reaches_only_the_sockets_its_hull_names() {
    let mut scene = scene("hull-sockets");
    if !starts(&scene) {
        return;
    }
    let (named, other) = (scene.scratch.join("a.sock"), scene.scratch.join("b.sock"));
    let _listening = [UnixListener::bind(&named).unwrap(), UnixListener::bind(&other).unwrap()];
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let number = port.local_addr().unwrap().port();
    scene.hull = scene.hull.clone().sockets(&[named]);
    // Ubuntu's AppArmor keeps its `nc` from sockets, wherever it runs.
    let (program, reach): (_, fn(&str) -> String) = if cfg!(target_os = "macos") {
        ("/usr/bin/nc", |socket| {
            format!("/usr/bin/nc -w 1 -U \"$AT/{socket}\" </dev/null")
        })
    } else {
        ("/usr/bin/python3", |socket| {
            let connect = "import os, socket; socket.socket(socket.AF_UNIX).connect";
            format!("/usr/bin/python3 -I -c '{connect}(os.environ[\"AT\"] + \"/{socket}\")'")
        })
    };
    if !Path::new(program).exists() {
        return;
    }
    assert!(scene.runs(&reach("a.sock")));
    assert!(!scene.runs(&reach("b.sock")));
    let connect = format!("/usr/bin/nc -z -w 1 127.0.0.1 {number}");
    assert!(!scene.runs(&connect));
    if cfg!(target_os = "macos") {
        scene.hull = scene.hull.clone().ports(&[number]);
        assert!(scene.runs(&connect));
    }
}

#[test]
#[cfg(target_os = "macos")]
fn an_agent_hands_no_work_to_a_process_outside() {
    let scene = scene("hull-outside");
    for shut in [
        "/usr/bin/security list-keychains | grep keychain",
        "/usr/bin/security dump-keychain | grep keychain:",
        "/usr/bin/open -g readme",
        "/usr/bin/osascript -e 'tell application \"Finder\" to get name of startup disk'",
        "/usr/bin/defaults read com.apple.finder",
        "/usr/bin/pbpaste | grep .",
    ] {
        assert!(!scene.runs(shut), "{shut}");
    }
}

#[test]
fn the_file_system_under_linux_holds_only_what_is_bound() {
    let scene = scene("hull-bwrap");
    let args = scene.hull.bwrap_args().unwrap();
    let words: Vec<String> = args.iter().map(|word| word.to_string_lossy().into_owned()).collect();
    assert_eq!(words[..3], ["--unshare-all", "--die-with-parent", "--new-session"]);
    let bound = |option: &str, path: &Path| {
        let path = resolved(path).display().to_string();
        words
            .windows(3)
            .position(|run| run == [option, path.as_str(), path.as_str()])
    };
    assert!(
        bound("--ro-bind", &scene.scratch.join("project")).is_some(),
        "{words:?}"
    );
    let home = bound("--bind", &scene.scratch.join("home")).expect("the session's own");
    let config = bound("--ro-bind-try", &scene.scratch.join("home/config")).expect("fixed");
    assert!(home < config, "the later bind counts");
    assert!(!words.windows(2).any(|run| run == ["--ro-bind", "/"]), "{words:?}");
}

#[test]
fn of_a_folder_of_the_users_only_the_named_entries_are_open() {
    let mut scene = scene("hull-part");
    if !starts(&scene) {
        return;
    }
    let folder = scene.scratch.join("agent");
    std::fs::create_dir_all(folder.join("talks")).unwrap();
    for (file, words) in [("auth.json", "a sign-in"), ("history", "hush"), ("talks/one", "hush")] {
        std::fs::write(folder.join(file), words).unwrap();
    }
    scene.hull = scene.hull.clone().part(&folder, &["auth."]);
    for open in [
        "cat \"$AT/agent/auth.json\" | grep sign-in",
        "echo renewed > \"$AT/agent/auth.new\" && mv \"$AT/agent/auth.new\" \"$AT/agent/auth.json\"",
    ] {
        assert!(scene.runs(open), "{open}");
    }
    assert_eq!(std::fs::read_to_string(folder.join("auth.json")).unwrap(), "renewed\n");
    for shut in [
        "cat \"$AT/agent/history\" | grep hush",
        "cat \"$AT/agent/talks/one\"",
        "echo x > \"$AT/agent/talks/two\"",
    ] {
        assert!(!scene.runs(shut), "{shut}");
    }
}

#[test]
#[cfg(target_os = "macos")]
fn only_a_hull_that_opens_the_keychain_reaches_it() {
    let list = "/usr/bin/security show-keychain-info /Library/Keychains/System.keychain";
    let mut scene = scene("hull-keychain");
    assert!(!scene.runs(list));
    scene.hull = scene.hull.clone().keychain();
    assert!(scene.runs(list));
    assert!(!scene.runs("cat \"$AT/secret/key\""));
}
