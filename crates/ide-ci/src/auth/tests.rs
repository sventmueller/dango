use super::*;
use std::collections::HashMap;
use std::sync::Mutex;

use crate::forge::candidates;
use crate::http::Recorded;

/// Answers each program with what it printed, and keeps what ran.
#[derive(Default)]
struct Tools {
    answers: HashMap<&'static str, Printed>,
    ran: Mutex<Vec<String>>,
}

impl Commands for Tools {
    fn run(&self, program: &str, args: &[&str]) -> Option<Printed> {
        self.ran.lock().unwrap().push(format!("{program} {}", args.join(" ")));
        self.answers.get(program).cloned()
    }
}

fn forge(url: &str) -> Forge {
    candidates(url, &[]).remove(0)
}

fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect()
}

#[test]
fn the_apps_own_token_comes_first_then_the_tool_then_the_environment() {
    let store = Arc::new(Memory::default());
    let tools = Arc::new(Tools {
        answers: HashMap::from([(
            "gh",
            Printed {
                stdout: "gho_tool\n".into(),
                stderr: String::new(),
            },
        )]),
        ..Tools::default()
    });
    let auth = Auth::new(store.clone(), tools.clone(), env(&[("GH_TOKEN", "from_env")]));
    let github = forge("git@github.com:acme/widget.git");
    let found = auth.find(&github).unwrap();
    assert_eq!((found.token.as_str(), &found.source), ("gho_tool", &Source::Gh));
    assert_eq!(
        tools.ran.lock().unwrap().as_slice(),
        ["gh auth token --hostname github.com"]
    );
    auth.save(&github, "octo", " own ").unwrap();
    assert_eq!(auth.find(&github).unwrap().source, Source::Keychain);
    assert_eq!(auth.find(&github).unwrap().token, "own");
    assert_eq!(auth.find(&github).unwrap().account.as_deref(), Some("octo"));
    auth.forget(&github).unwrap();
    store.set("ci:github:github.com", "plain").unwrap();
    let earlier = auth.find(&github).unwrap();
    assert_eq!(
        (earlier.token.as_str(), earlier.account, earlier.source),
        ("plain", None, Source::Keychain),
        "a token kept before accounts still counts"
    );
    auth.forget(&github).unwrap();
    let quiet = Auth::new(store, Arc::new(Tools::default()), env(&[("GH_TOKEN", "from_env")]));
    assert_eq!(quiet.find(&github).unwrap().source, Source::Environment("GH_TOKEN"));
    assert!(format!("{:?}", quiet.find(&github).unwrap()).find("from_env").is_none());
}

#[test]
fn a_store_that_refuses_every_call_falls_through_to_the_tool_and_the_environment() {
    let github = forge("git@github.com:acme/widget.git");
    let tools = Arc::new(Tools {
        answers: HashMap::from([(
            "gh",
            Printed {
                stdout: "gho_tool\n".into(),
                stderr: String::new(),
            },
        )]),
        ..Tools::default()
    });
    let auth = Auth::new(Arc::new(ide_secrets::NotReady), tools, Vec::new());
    assert_eq!(auth.find(&github).unwrap().source, Source::Gh);
    let quiet = Auth::new(
        Arc::new(ide_secrets::NotReady),
        Arc::new(Tools::default()),
        env(&[("GITHUB_TOKEN", "from_env")]),
    );
    let found = quiet.fresh(&github, &Recorded::default()).unwrap();
    assert_eq!(found.source, Source::Environment("GITHUB_TOKEN"));
    let none = Auth::new(Arc::new(ide_secrets::NotReady), Arc::new(Tools::default()), Vec::new());
    assert_eq!(none.find(&github), None);
}

#[test]
fn signing_in_without_a_keychain_names_the_tool_and_the_variables_of_the_host() {
    let said = |url: &str| SignIn::of(&forge(url)).to_string();
    assert_eq!(
        said("git@github.com:a/b.git"),
        "no token for github.com: run `gh auth login --hostname github.com` on this host, or set GH_TOKEN or \
         GITHUB_TOKEN in its login shell"
    );
    assert!(said("https://gitlab.com/a/b.git").contains("`glab auth login --hostname gitlab.com`"));
    assert!(said("https://gitlab.com/a/b.git").ends_with("set GITLAB_TOKEN in its login shell"));
    assert!(said("git@gitlab.example.com:g/p.git").contains("GITLAB_HOST=gitlab.example.com with GITLAB_TOKEN"));
    assert!(said("https://github.corp.example/a/b.git").contains("GH_HOST=github.corp.example"));
    assert_eq!(
        said("https://codeberg.org/a/b.git"),
        "no token for codeberg.org: set FORGEJO_HOST=codeberg.org with FORGEJO_TOKEN in this host's login shell"
    );
}

#[test]
fn environment_tokens_go_only_to_the_host_they_are_meant_for() {
    let auth = Auth::new(
        Arc::new(Memory::default()),
        Arc::new(Tools::default()),
        env(&[
            ("GH_TOKEN", "public"),
            ("GITLAB_TOKEN", "lab"),
            ("GITLAB_HOST", "https://gitlab.example.com/"),
        ]),
    );
    assert_eq!(auth.find(&forge("https://github.corp.example/a/b.git")), None);
    assert_eq!(auth.find(&forge("https://gitlab.com/a/b.git")), None);
    let own = auth.find(&forge("git@gitlab.example.com:group/app.git")).unwrap();
    assert_eq!((own.token.as_str(), own.host.as_str()), ("lab", "gitlab.example.com"));
    let other = Auth::new(
        Arc::new(Memory::default()),
        Arc::new(Tools::default()),
        env(&[("GITLAB_TOKEN", "lab")]),
    );
    assert_eq!(other.find(&forge("https://gitlab.com/a/b.git")).unwrap().token, "lab");
    let tools = Arc::new(Tools::default());
    let own = Auth::new(
        Arc::new(Memory::default()),
        tools.clone(),
        env(&[
            ("FORGEJO_TOKEN", "jo"),
            ("GITEA_SERVER_URL", "https://gitea.example.com/git/"),
            ("GITEA_SERVER_TOKEN", "tea"),
        ]),
    );
    assert_eq!(
        own.find(&forge("https://codeberg.org/a/b.git")),
        None,
        "no host is named"
    );
    assert_eq!(own.find(&forge("https://gitea.com/a/b.git")), None);
    let tea = own.find(&forge("https://gitea.example.com/git/a/b.git")).unwrap();
    assert_eq!(tea.token, "tea");
    assert!(tools.ran.lock().unwrap().is_empty());
}

#[test]
fn glab_tokens_are_read_from_json_or_text_and_masks_are_no_tokens() {
    let json = Printed {
        stdout: r#"{"hosts":[{"host":"gitlab.com","token":"glpat-abc"}]}"#.into(),
        stderr: String::new(),
    };
    assert_eq!(glab_token(&json).as_deref(), Some("glpat-abc"));
    let text = Printed {
        stdout: String::new(),
        stderr: "gitlab.com\n  ✓ Logged in to gitlab.com as someone\n  ✓ Token: glpat-xyz\n".into(),
    };
    assert_eq!(glab_token(&text).as_deref(), Some("glpat-xyz"));
    let masked = Printed {
        stdout: String::new(),
        stderr: "  ✓ Token: **************************\n".into(),
    };
    assert_eq!(glab_token(&masked), None);
    assert_eq!(gh_token(&Printed::default()), None);
    let github = candidates("git@github.com:a/b.git", &[]).remove(0);
    assert_eq!(product_client(&github), None, "empty until the app is registered");
    assert!(is_public_host(&github));
}

/// A folder with the program `fake-tool`, whose shell `body` runs, and a home folder.
fn tool_folder(name: &str, body: &str) -> (ide_core::testing::Scratch, Vec<(String, String)>) {
    use std::os::unix::fs::PermissionsExt;
    let dir = ide_core::testing::scratch(&format!("ci-tool-{name}"));
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let program = dir.join("fake-tool");
    std::fs::write(&program, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("/nonexistent:{}:/usr/bin:/bin", dir.display());
    let home = dir.join("home").to_string_lossy().into_owned();
    (dir, env(&[("PATH", &path), ("HOME", &home)]))
}

#[test]
fn a_tool_on_the_path_runs_in_the_home_folder_and_one_that_is_not_there_gives_nothing() {
    let (dir, environment) = tool_folder("prints", "pwd; echo \"$1\"; echo warned >&2");
    let tools = Supervised::new(&Supervisor::new(), environment, Duration::from_secs(20));
    let printed = tools.run("fake-tool", &["auth"]).unwrap();
    assert_eq!(printed.stdout, format!("{}\nauth\n", dir.join("home").display()));
    assert_eq!(printed.stderr, "warned\n");
    assert_eq!(tools.run("not-installed-anywhere", &[]), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_tool_that_does_not_end_in_time_is_stopped_and_gives_nothing() {
    let (dir, environment) = tool_folder("hangs", "exec sleep 30");
    let tools = Supervised::new(&Supervisor::new(), environment, Duration::from_millis(300));
    let started = Instant::now();
    assert_eq!(tools.run("fake-tool", &[]), None);
    assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn signing_out_forgets_the_apps_token_and_an_old_token_without_account_still_counts() {
    let store = Arc::new(Memory::default());
    let auth = Auth::new(store.clone(), Arc::new(Tools::default()), Vec::new());
    let lab = forge("https://gitlab.com/a/b.git");
    auth.save(&lab, "someone", " glpat-typed \n").unwrap();
    let found = auth.find(&lab).unwrap();
    assert_eq!(
        (found.token.as_str(), found.account.as_deref()),
        ("glpat-typed", Some("someone"))
    );
    auth.forget(&lab).unwrap();
    assert_eq!(auth.find(&lab), None);
    store.set(&host_account(&lab), "glpat-from-before").unwrap();
    let old = auth.find(&lab).unwrap();
    assert_eq!(
        (old.token.as_str(), old.account.as_deref()),
        ("glpat-from-before", None)
    );
    auth.forget(&lab).unwrap();
    assert_eq!(store.get(&host_account(&lab)), Ok(None));
}
