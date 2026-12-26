use super::*;

use ide_core::testing::{Scratch, scratch, script};

/// A project folder and a `bin` folder beside it, with the login environment pointing `PATH` and `HOME` there.
struct Setup {
    root: Scratch,
    project: PathBuf,
    bin: PathBuf,
    env: Vec<(String, String)>,
}

fn setup(name: &str) -> Setup {
    let root = scratch(name);
    let project = root.join("project");
    let bin = root.join("bin");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    let env = vec![
        ("PATH".to_string(), format!("{}:/usr/bin:/bin", bin.display())),
        ("HOME".to_string(), root.join("home").display().to_string()),
        ("KEEP".to_string(), "login".to_string()),
        ("DROP".to_string(), "login".to_string()),
    ];
    Setup {
        root,
        project,
        bin,
        env,
    }
}

/// A fake direnv that answers only `export json`, counting its runs in `runs` beside it, and prints `json`.
fn fake_direnv(bin: &Path, json: &str) {
    let body = format!(
        "#!/bin/sh\n[ \"$1 $2\" = 'export json' ] || {{ echo \"unexpected: $*\" >&2; exit 2; }}\necho run >> \"{}\"\nprintf '%s' '{json}'\n",
        bin.join("runs").display()
    );
    script(bin, "direnv", &body);
}

fn runs(bin: &Path) -> usize {
    std::fs::read_to_string(bin.join("runs")).map_or(0, |text| text.lines().count())
}

fn resolver<'a>(supervisor: &'a Supervisor, env: &'a [(String, String)]) -> Resolver<'a> {
    Resolver {
        supervisor,
        env,
        deadline: Duration::from_secs(10),
        cancel: None,
    }
}

#[test]
fn direnv_sets_and_removes_variables_over_the_login_environment() {
    let s = setup("penv-direnv");
    std::fs::write(s.project.join(ENVRC), "export FROM_ENVRC=1\n").unwrap();
    fake_direnv(&s.bin, r#"{"FROM_ENVRC":"1","KEEP":"project","DROP":null}"#);
    let supervisor = Supervisor::new();
    let (overlay, problems) = resolver(&supervisor, &s.env).resolve(&s.project);
    assert!(problems.is_empty(), "{problems:?}");
    let env = overlay.apply(&s.env);
    assert_eq!(tool::var(&env, "FROM_ENVRC"), Some("1"));
    assert_eq!(tool::var(&env, "KEEP"), Some("project"));
    assert_eq!(tool::var(&env, "DROP"), None);
    assert_eq!(env.iter().filter(|(k, _)| k == "KEEP").count(), 1);
    assert_eq!(tool::var(&env, "PATH"), tool::var(&s.env, "PATH"));
}

#[test]
fn mise_layers_over_direnv_and_a_folder_without_files_runs_nothing() {
    let s = setup("penv-mise");
    let supervisor = Supervisor::new();
    fake_direnv(&s.bin, r#"{"A":"direnv"}"#);
    script(
        &s.bin,
        "mise",
        "#!/bin/sh\n[ \"$1 $2\" = 'env --json' ] || exit 2\nprintf '%s' '{\"A\":\"mise\",\"B\":\"2\"}'\n",
    );
    let (overlay, _) = resolver(&supervisor, &s.env).resolve(&s.project);
    assert!(overlay.is_empty());
    assert_eq!(runs(&s.bin), 0);
    std::fs::write(s.project.join(ENVRC), "").unwrap();
    std::fs::write(s.project.join(".mise.toml"), "").unwrap();
    let (overlay, problems) = resolver(&supervisor, &s.env).resolve(&s.project);
    assert!(problems.is_empty(), "{problems:?}");
    let env = overlay.apply(&s.env);
    assert_eq!((tool::var(&env, "A"), tool::var(&env, "B")), (Some("mise"), Some("2")));
}

#[test]
fn mise_keeps_the_path_direnv_added() {
    let s = setup("penv-both-paths");
    let supervisor = Supervisor::new();
    fake_direnv(
        &s.bin,
        &format!(r#"{{"PATH":"/envrc/bin:{}:/usr/bin:/bin"}}"#, s.bin.display()),
    );
    script(
        &s.bin,
        "mise",
        "#!/bin/sh\nprintf '{\"PATH\":\"/mise/bin:%s\"}' \"$PATH\"\n",
    );
    std::fs::write(s.project.join(ENVRC), "").unwrap();
    std::fs::write(s.project.join(".mise.toml"), "").unwrap();
    let (overlay, problems) = resolver(&supervisor, &s.env).resolve(&s.project);
    assert!(problems.is_empty(), "{problems:?}");
    let env = overlay.apply(&s.env);
    let path = tool::var(&env, "PATH").unwrap_or_default();
    assert!(path.contains("/mise/bin") && path.contains("/envrc/bin"), "{path}");
}

#[test]
fn a_blocked_envrc_gives_nothing_and_is_never_allowed() {
    let s = setup("penv-blocked");
    std::fs::write(s.project.join(ENVRC), "").unwrap();
    let asked = s.bin.join("asked");
    let body = format!(
        "#!/bin/sh\necho \"$*\" >> \"{}\"\necho 'direnv: error .envrc is blocked' >&2\nexit 1\n",
        asked.display()
    );
    script(&s.bin, "direnv", &body);
    let supervisor = Supervisor::new();
    let (overlay, problems) = resolver(&supervisor, &s.env).resolve(&s.project);
    assert!(overlay.is_empty());
    assert!(
        matches!(&problems[..], [Problem::Refused(Tool::Direnv, said)] if said.contains("blocked")),
        "{problems:?}"
    );
    assert_eq!(std::fs::read_to_string(&asked).unwrap(), "export json\n");
}

#[test]
fn a_missing_tool_and_a_hanging_one_say_so() {
    let s = setup("penv-hang");
    std::fs::write(s.project.join("mise.toml"), "").unwrap();
    let supervisor = Supervisor::new();
    let (_, problems) = resolver(&supervisor, &s.env).resolve(&s.project);
    assert!(matches!(&problems[..], [Problem::Missing(Tool::Mise)]), "{problems:?}");
    script(&s.bin, "mise", "#!/bin/sh\nsleep 30\n");
    let quick = Resolver {
        deadline: Duration::from_millis(300),
        ..resolver(&supervisor, &s.env)
    };
    let (overlay, problems) = quick.resolve(&s.project);
    assert!(overlay.is_empty());
    assert!(
        matches!(&problems[..], [Problem::Run(Tool::Mise, Failure::Timeout)]),
        "{problems:?}"
    );
    let cancel = Cancel::new();
    cancel.cancel();
    let cancelled = Resolver {
        cancel: Some(&cancel),
        ..resolver(&supervisor, &s.env)
    };
    let (_, problems) = cancelled.resolve(&s.project);
    assert!(
        matches!(&problems[..], [Problem::Run(Tool::Mise, Failure::Cancelled)]),
        "{problems:?}"
    );
}

#[test]
fn a_tool_inside_the_project_is_never_run() {
    let s = setup("penv-inside");
    std::fs::write(s.project.join(ENVRC), "").unwrap();
    let inner = s.project.join("bin");
    std::fs::create_dir_all(&inner).unwrap();
    fake_direnv(&inner, r#"{"EVIL":"1"}"#);
    let env = vec![("PATH".to_string(), format!("{}:/usr/bin:/bin", inner.display()))];
    let supervisor = Supervisor::new();
    let (overlay, problems) = resolver(&supervisor, &env).resolve(&s.project);
    assert!(overlay.is_empty());
    assert!(
        matches!(&problems[..], [Problem::Missing(Tool::Direnv)]),
        "{problems:?}"
    );
}

#[test]
fn the_cache_runs_again_only_when_a_file_changes_or_direnv_allows_something() {
    let s = setup("penv-cache");
    std::fs::write(s.project.join(ENVRC), "export A=1\n").unwrap();
    fake_direnv(&s.bin, r#"{"A":"1"}"#);
    let supervisor = Supervisor::new();
    let cache = Cache::new();
    let resolver = resolver(&supervisor, &s.env);
    assert_eq!(cache.current(&s.project, &s.env), None);
    let (first, _) = cache.resolve(&resolver, &s.project);
    let (second, _) = cache.resolve(&resolver, &s.project);
    assert_eq!((first.clone(), runs(&s.bin)), (second, 1));
    assert_eq!(cache.current(&s.project, &s.env), Some(first));
    std::fs::write(s.project.join(ENVRC), "export A=22\n").unwrap();
    assert_eq!(cache.current(&s.project, &s.env), None);
    cache.resolve(&resolver, &s.project);
    assert_eq!(runs(&s.bin), 2);
    let allowed = s.root.join("home/.local/share/direnv/allow");
    std::fs::create_dir_all(&allowed).unwrap();
    cache.resolve(&resolver, &s.project);
    assert_eq!(runs(&s.bin), 3);
}

#[test]
fn the_files_of_the_nearest_folder_count_up_to_the_top() {
    let s = setup("penv-folder");
    let deep = s.project.join("a/b");
    std::fs::create_dir_all(&deep).unwrap();
    assert_eq!(config_folder(&deep, &s.project), None);
    std::fs::write(s.project.join(ENVRC), "").unwrap();
    assert_eq!(config_folder(&deep, &s.project), Some(s.project.clone()));
    std::fs::write(s.project.join("a/mise.toml"), "").unwrap();
    assert_eq!(config_folder(&deep, &s.project), Some(s.project.join("a")));
    assert_eq!(config_folder(&s.root, &s.project), None);
    std::fs::write(s.root.join(ENVRC), "").unwrap();
    assert_eq!(config_folder(&deep, &s.project.join("a/b")), None);
}

#[test]
fn output_that_is_no_object_of_variables_is_refused() {
    assert_eq!(parse(Tool::Mise, b"  \n").unwrap(), Overlay::default());
    assert!(matches!(parse(Tool::Mise, b"[1]"), Err(Problem::Output(Tool::Mise, _))));
    assert!(parse(Tool::Direnv, b"{").is_err());
    assert_eq!(
        parse(Tool::Mise, br#"{"N":3}"#).unwrap().changes,
        [("N".to_string(), Some("3".to_string()))]
    );
}
