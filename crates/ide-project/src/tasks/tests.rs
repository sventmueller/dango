use std::path::PathBuf;

use super::*;
use crate::testing::{scratch, write};
use crate::variables::Variables;

fn variables(root: &Path) -> Variables {
    Variables {
        workspace_folder: root.to_path_buf(),
        worktree_root: None,
        file: Some(root.join("src/a b.rs")),
        line: Some(7),
        column: Some(3),
        selected_text: Some("x'; touch pwned; echo \"$(id)\" \\ `id`".into()),
        symbol: Some("main".into()),
        git_sha: Some("0123456789abcdef0123456789abcdef01234567".into()),
        git_branch: Some("feature/$(id)".into()),
        env: vec![("HOME".into(), "/Users/me".into())],
    }
}

fn shell(command: &str, args: &[&str]) -> Task {
    Task {
        label: "t".into(),
        kind: Kind::Shell,
        command: command.into(),
        args: args.iter().map(|a| (*a).to_string()).collect(),
        cwd: None,
        env: Vec::new(),
        sets_up_worktrees: false,
        origin: Origin::Project,
    }
}

/// What `line` prints when a shell runs it in `root`.
fn run(root: &Path, line: &str) -> String {
    let out = std::process::Command::new("/bin/sh")
        .args(["-c", line])
        .current_dir(root)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()
        .unwrap();
    assert!(out.status.success(), "{line}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn the_apps_file_is_read_with_comments_and_defaults_to_shell() {
    let tasks = parse(
        r#"{
            // mine
            "tasks": [
                {"label": "build", "command": "cargo build", "options": {"cwd": "sub", "env": {"A": "1"}}},
                {"label": "run", "type": "process", "command": "cargo", "args": ["run", {"value": "--x", "quoting": "strong"}, 3]},
                {"label": "odd", "type": "npm", "command": "x"},
                {"label": "", "command": "x"},
                {"label": "no command"},
            ],
        }"#,
        Origin::Project,
    )
    .unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(
        (tasks[0].kind, tasks[0].cwd.as_deref(), &tasks[0].env[..]),
        (Kind::Shell, Some("sub"), &[("A".to_string(), "1".to_string())][..])
    );
    assert_eq!(
        (tasks[1].kind, &tasks[1].args[..]),
        (Kind::Process, &["run".to_string(), "--x".into(), "3".into()][..])
    );
    assert!(parse("{", Origin::Global).is_err());
    assert!(parse(r#"{"tasks": 1}"#, Origin::Global).is_err());
    assert_eq!(
        parse(r#"[{"label": "a", "command": "b"}]"#, Origin::Global)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_vscode_file_gives_its_shell_and_process_tasks_with_the_mac_settings() {
    let tasks = vscode::parse(
        r#"{"version": "2.0.0", "tasks": [
            {"label": "build", "type": "shell", "command": "make", "osx": {"command": "gmake", "options": {"env": {"M": "1"}}},
             "options": {"cwd": "${workspaceFolder}/x", "env": {"C": "1"}}, "linux": {"command": "nope"}},
            {"taskName": "old", "type": "process", "command": "ls"},
            {"label": "lint", "type": "npm", "script": "lint"},
            {"label": "all", "dependsOn": ["build", "lint"]},
            {"label": "untyped", "command": "echo"}
        ]}"#,
        Origin::Imported,
    )
    .unwrap();
    let labels: Vec<&str> = tasks.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["build", "old"]);
    assert_eq!(tasks[0].command, "gmake");
    assert_eq!(tasks[0].cwd.as_deref(), Some("${workspaceFolder}/x"));
    assert_eq!(
        tasks[0].env,
        [("C".to_string(), "1".to_string()), ("M".to_string(), "1".to_string())]
    );
    assert_eq!((tasks[1].kind, tasks[1].origin), (Kind::Process, Origin::Imported));
}

#[test]
fn a_projects_tasks_replace_the_users_of_the_same_label_and_need_trust() {
    let root = scratch("tasks-load");
    let project = root.join("p");
    let settings = project.join(".app");
    let data = root.join("data");
    write(
        &settings,
        FILE,
        r#"{"tasks": [{"label": "build", "command": "project build"}]}"#,
    );
    write(
        &project,
        ".vscode/tasks.json",
        r#"{"tasks": [{"label": "build", "type": "shell", "command": "vscode build"},
                     {"label": "test", "type": "shell", "command": "vscode test"}]}"#,
    );
    write(
        &data,
        FILE,
        r#"{"tasks": [{"label": "build", "command": "global build"}, {"label": "test", "command": "global test"},
                     {"label": "mine", "command": "global mine"}]}"#,
    );
    let (tasks, problems) = load(&project, &settings, &data, true);
    assert!(problems.is_empty(), "{problems:?}");
    let seen: Vec<(&str, &str, Origin)> = tasks
        .iter()
        .map(|t| (t.label.as_str(), t.command.as_str(), t.origin))
        .collect();
    assert_eq!(
        seen,
        [
            ("build", "project build", Origin::Project),
            ("test", "vscode test", Origin::Imported),
            ("mine", "global mine", Origin::Global),
        ]
    );
    let (untrusted, _) = load(&project, &settings, &data, false);
    assert!(untrusted.iter().all(|t| t.origin == Origin::Global));
    assert_eq!(untrusted.len(), 3);
    write(&settings, FILE, "{ nope");
    let (_, problems) = load(&project, &settings, &data, true);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].file, settings.join(FILE));
}

#[test]
fn a_shell_task_gets_its_variables_only_from_the_environment() {
    let root = scratch("tasks-shell");
    let vars = variables(&root);
    let task = shell(
        "printf '%s|%s|%s|' \"${selectedText}\" \"${relativeFile}\" \"${gitBranch}\"",
        &["${lineNumber}:${columnNumber}", "${symbol}$HOME"],
    );
    let line = command_line(&task, &vars).unwrap();
    let script = line.split("/bin/sh -c ").nth(1).unwrap();
    assert!(!script.contains("pwned") && !script.contains("feature/"), "{script}");
    assert!(line.starts_with("env 'TASK_SELECTED_TEXT="), "{line}");
    let printed = run(&root, &line);
    assert_eq!(
        printed,
        format!(
            "{}|src/a b.rs|feature/$(id)|7:3|main$HOME||",
            vars.selected_text.as_deref().unwrap()
        )
    );
    assert!(!root.join("pwned").exists());
}

#[test]
fn a_process_task_gets_each_argument_as_one_word() {
    let root = scratch("tasks-process");
    let vars = variables(&root);
    let task = Task {
        kind: Kind::Process,
        command: "printf".into(),
        args: vec!["[%s]".into(), "${selectedText}".into(), "${file}".into(), "it's".into()],
        env: vec![("WHERE".into(), "${workspaceFolderBasename}".into())],
        ..shell("", &[])
    };
    let line = command_line(&task, &vars).unwrap();
    let printed = run(&root, &line);
    assert_eq!(
        printed,
        format!(
            "[{}][{}][it's]",
            vars.selected_text.as_deref().unwrap(),
            root.join("src/a b.rs").display()
        )
    );
    assert!(!root.join("pwned").exists());
    assert!(line.starts_with("env 'WHERE="), "{line}");
}

#[test]
fn a_task_runs_in_its_folder_and_says_which_variable_it_lacks() {
    let root = scratch("tasks-cwd");
    std::fs::create_dir_all(root.join("sub dir")).unwrap();
    let task = Task {
        cwd: Some("sub dir".into()),
        ..shell("pwd", &[])
    };
    let printed = run(&root, &command_line(&task, &variables(&root)).unwrap());
    assert_eq!(PathBuf::from(printed.trim()), root.join("sub dir"));
    let without = Variables {
        file: None,
        ..variables(&root)
    };
    assert_eq!(
        command_line(&shell("cat ${file}", &[]), &without),
        Err(LineError::Variable(crate::variables::VariableError::NeedsFile(
            "file".into()
        )))
    );
    assert_eq!(command_line(&shell("make", &[]), &without).unwrap(), "/bin/sh -c make");
}

#[test]
fn a_task_that_sets_up_worktrees_runs_in_the_new_one_and_knows_both_folders() {
    let root = scratch("tasks-worktree");
    let tree = root.join("new tree");
    std::fs::create_dir_all(&tree).unwrap();
    let text = r#"{"tasks": [
        {"label": "a", "command": "printf '%s|%s' ${workspaceFolder} \"${worktreeRoot}\"; pwd > here",
         "runOptions": {"runOn": "worktreeCreate"}},
        {"label": "b", "command": "false", "cwd": "${workspaceFolder}"},
        {"label": "c", "command": "true", "runOptions": {"runOn": "folderOpen"}}]}"#;
    let tasks = parse(text, Origin::Project).unwrap();
    let sets_up: Vec<bool> = tasks.iter().map(|task| task.sets_up_worktrees).collect();
    assert_eq!(sets_up, [true, false, false]);
    let vars = Variables {
        worktree_root: Some(tree.clone()),
        ..variables(&root)
    };
    let printed = run(&tree, &command_line(&tasks[0], &vars).unwrap());
    assert_eq!(printed, format!("{}|{}", root.display(), tree.display()));
    let here = std::fs::read_to_string(tree.join("here")).unwrap();
    assert_eq!(PathBuf::from(here.trim()), tree);
    assert_eq!(
        crate::variables::expand("${worktreeRoot}", &variables(&root)).unwrap(),
        root.display().to_string()
    );
}

#[test]
fn lines_run_in_turn_each_from_the_same_folder_until_one_fails() {
    let root = scratch("tasks-turn");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    assert_eq!(in_turn(&[]), None);
    assert_eq!(in_turn(&["make 'a b'".into()]).unwrap(), "make 'a b'");
    let lines = [
        "cd sub && printf 'it'\\''s '",
        "test -d sub && printf ok",
        "false",
        "printf late",
    ];
    let line = in_turn(&lines.map(String::from)).unwrap();
    let out = std::process::Command::new("/bin/sh")
        .args(["-c", &line])
        .current_dir(root.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "it's ok");
    assert!(!out.status.success());
}

#[test]
fn quoting_holds_for_every_character() {
    assert_eq!(quote("cargo"), "cargo");
    assert_eq!(quote("a b"), "'a b'");
    assert_eq!(quote(""), "''");
    assert_eq!(quote("=x"), "'=x'");
    let nasty = "it's \\ \"$HOME\" `id` $(id) ~ * \n end";
    let root = scratch("tasks-quote");
    assert_eq!(run(&root, &format!("printf '%s' {}", quote(nasty))), nasty);
}

#[test]
fn the_head_is_read_from_the_repositorys_files() {
    let root = scratch("tasks-git");
    let sha = "0123456789abcdef0123456789abcdef01234567";
    write(&root, ".git/HEAD", "ref: refs/heads/main\n");
    write(&root, ".git/refs/heads/main", &format!("{sha}\n"));
    std::fs::create_dir_all(root.join("src")).unwrap();
    assert_eq!(git_head(&root.join("src")), (Some(sha.into()), Some("main".into())));
    std::fs::remove_file(root.join(".git/refs/heads/main")).unwrap();
    write(
        &root,
        ".git/packed-refs",
        &format!("# pack-refs\n{sha} refs/heads/main\n"),
    );
    assert_eq!(git_head(&root), (Some(sha.into()), Some("main".into())));
    write(&root, ".git/HEAD", &format!("{sha}\n"));
    assert_eq!(git_head(&root), (Some(sha.into()), None));
    write(&root, ".git/HEAD", "ref: refs/../../x\n");
    assert_eq!(git_head(&root).0, None);
    assert_eq!(git_head(&scratch("tasks-nogit")), (None, None));
}

#[test]
fn a_value_with_a_control_character_is_never_typed() {
    let root = scratch("tasks-control");
    for selection in ["a\u{3}\nrm -rf ~", "tab\there", "del\u{7f}"] {
        let vars = Variables {
            selected_text: Some(selection.into()),
            ..variables(&root)
        };
        let task = shell("echo \"${selectedText}\"", &[]);
        assert_eq!(command_line(&task, &vars), Err(LineError::Control));
        let process = Task {
            kind: Kind::Process,
            command: "echo".into(),
            args: vec!["${selectedText}".into()],
            ..shell("", &[])
        };
        assert_eq!(command_line(&process, &vars), Err(LineError::Control));
    }
    let own_tab = Task {
        kind: Kind::Process,
        command: "printf".into(),
        args: vec!["a\tb".into(), "${lineNumber}".into()],
        ..shell("", &[])
    };
    assert!(command_line(&own_tab, &variables(&root)).is_ok());
}
