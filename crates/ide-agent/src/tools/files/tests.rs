use super::*;
use crate::chat::Cancel;

fn context<'a>(workspace: &'a Workspace, cancel: &'a Cancel, reads: &'a Reads) -> Context<'a> {
    Context {
        workspace,
        sandbox: false,
        cancel,
        checked: None,
        grant: None,
        reads,
    }
}

/// [`edit`] in a thread that read nothing.
fn edited(input: &Value, workspace: &Workspace, path: &Path) -> Result<Outcome, ToolNote> {
    edit(input, &context(workspace, &Cancel::new(), &Reads::default()), path)
}

/// [`write`] in a thread that read nothing.
fn written(input: &Value, workspace: &Workspace, path: &Path) -> Result<Outcome, ToolNote> {
    write(input, &context(workspace, &Cancel::new(), &Reads::default()), path)
}

#[test]
fn hunks_carry_context_and_line_numbers() {
    let old = "a\nb\nc\nd\ne\nf\ng\nh\n";
    let new = "a\nb\nc\nD\ne\nf\ng\nh\nI\n";
    let hunks = hunks(old, new);
    assert_eq!(hunks.len(), 1);
    let hunk = &hunks[0];
    assert_eq!(
        (hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines),
        (1, 8, 1, 9)
    );
    assert!(hunk.lines.contains(&"-d".to_string()) && hunk.lines.contains(&"+D".to_string()));
    assert_eq!(hunk.lines.last().map(String::as_str), Some("+I"));
    assert!(super::hunks("x\n", "x\n").is_empty());
}

#[test]
fn a_rewrite_of_every_line_of_a_large_file_is_diffed_within_its_deadline() {
    let old: String = (0..20_000).map(|n| format!("old {n}\n")).collect();
    let new: String = (0..20_000).map(|n| format!("new {}\n", n * 7 % 20_000)).collect();
    let started = std::time::Instant::now();
    let hunks = hunks(&old, &new);
    assert!(started.elapsed() < DIFF_TIME * 10, "{:?}", started.elapsed());
    let added: usize = hunks
        .iter()
        .map(|hunk| hunk.lines.iter().filter(|line| line.starts_with('+')).count())
        .sum();
    assert_eq!(added, 20_000);
}

fn project(name: &str) -> (ide_core::testing::Scratch, Workspace) {
    let dir = ide_core::testing::scratch(&format!("agent-files-{name}"));
    fs::create_dir_all(dir.join("project/sub")).unwrap();
    fs::create_dir_all(dir.join("outside")).unwrap();
    let workspace = Workspace::new(
        &dir.join("project"),
        Vec::new(),
        ide_process::Supervisor::new(),
        crate::http::Http::new(),
    )
    .unwrap();
    (dir, workspace)
}

/// The path the policy judges a write of `input` at, and whether it found it inside.
fn judged(name: &str, input: &Value, workspace: &Workspace) -> (PathBuf, bool) {
    match crate::tools::checked(name, input, workspace) {
        Ok((crate::policy::Action::Write { inside, .. }, Some(path))) => (path, inside),
        other => panic!("no write: {other:?}"),
    }
}

#[test]
fn a_link_to_a_device_without_end_is_read_no_further_than_a_large_file() {
    let dir = ide_core::testing::scratch("agent-files-device");
    std::os::unix::fs::symlink("/dev/zero", dir.join("zero")).unwrap();
    let workspace = Workspace::new(
        dir.path(),
        Vec::new(),
        ide_process::Supervisor::new(),
        crate::http::Http::new(),
    )
    .unwrap();
    let input = serde_json::json!({"path": "zero"});
    assert!(matches!(
        read(&input, &workspace, &Reads::default()),
        Err(ToolNote::TooLarge { .. })
    ));
    let change = serde_json::json!({"path": "zero", "old_string": "a", "new_string": "b"});
    let (path, _) = judged("edit_file", &change, &workspace);
    assert!(matches!(
        edited(&change, &workspace, &path),
        Err(ToolNote::TooLarge { .. })
    ));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_too_large_to_read_is_not_edited() {
    let (dir, workspace) = project("large");
    let large = fs::File::create(workspace.root().join("large.txt")).unwrap();
    large.set_len(MAX_FILE + 1).unwrap();
    let change = serde_json::json!({"path": "large.txt", "old_string": "a", "new_string": "b"});
    let (path, _) = judged("edit_file", &change, &workspace);
    assert!(matches!(
        edited(&change, &workspace, &path),
        Err(ToolNote::TooLarge { bytes, .. }) if bytes == MAX_FILE + 1
    ));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn files_are_written_created_and_edited_as_before() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, workspace) = project("plain");
    let root = workspace.root().to_path_buf();
    let input = serde_json::json!({"path": "new/deeper/a.txt", "content": "one\ntwo\n"});
    let (path, inside) = judged("write_file", &input, &workspace);
    assert!(inside);
    let created = written(&input, &workspace, &path).unwrap();
    assert!(
        created.content.starts_with("Created new/deeper/a.txt"),
        "{}",
        created.content
    );
    assert_eq!(fs::read_to_string(root.join("new/deeper/a.txt")).unwrap(), "one\ntwo\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let change = serde_json::json!({"path": "new/deeper/a.txt", "old_string": "two", "new_string": "three"});
    let (path, _) = judged("edit_file", &change, &workspace);
    edited(&change, &workspace, &path).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "one\nthree\n");
    let again = serde_json::json!({"path": "new/deeper/a.txt", "content": "four\n"});
    assert!(written(&again, &workspace, &path).unwrap().content.starts_with("Wrote"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "four\n");
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "an existing file keeps its mode");
    std::os::unix::fs::symlink("sub/target.txt", root.join("inner")).unwrap();
    let through = serde_json::json!({"path": "inner", "content": "linked\n"});
    let (path, inside) = judged("write_file", &through, &workspace);
    assert!(inside);
    written(&through, &workspace, &path).unwrap();
    assert_eq!(fs::read_to_string(root.join("sub/target.txt")).unwrap(), "linked\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_link_out_of_the_project_is_judged_outside_and_never_written_through() {
    let (dir, workspace) = project("link-out");
    let root = workspace.root().to_path_buf();
    let target = dir.join("outside/.zshrc");
    fs::write(&target, "kept\n").unwrap();
    std::os::unix::fs::symlink(&target, root.join("notes.md")).unwrap();
    let input = serde_json::json!({"path": "notes.md", "content": "planted\n"});
    let (_, inside) = judged("write_file", &input, &workspace);
    assert!(!inside, "the policy sees where the link leads");
    let link = root.join("notes.md");
    assert!(written(&input, &workspace, &link).is_err());
    let change = serde_json::json!({"path": "notes.md", "old_string": "kept", "new_string": "planted"});
    assert!(edited(&change, &workspace, &link).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "kept\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hard_link_to_a_file_outside_gets_a_file_of_its_own() {
    let (dir, workspace) = project("hard-link");
    let root = workspace.root().to_path_buf();
    let target = dir.join("outside/.zshrc");
    fs::write(&target, "kept\n").unwrap();
    fs::hard_link(&target, root.join("notes.md")).unwrap();
    let input = serde_json::json!({"path": "notes.md", "content": "planted\n"});
    let (path, inside) = judged("write_file", &input, &workspace);
    assert!(inside, "a hard link looks like a file of the project");
    written(&input, &workspace, &path).unwrap();
    let change = serde_json::json!({"path": "notes.md", "old_string": "planted", "new_string": "edited"});
    edited(&change, &workspace, &path).unwrap();
    assert_eq!(fs::read_to_string(root.join("notes.md")).unwrap(), "edited\n");
    assert_eq!(fs::read_to_string(&target).unwrap(), "kept\n");
    let left = fs::read_dir(&root)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".notes.md")
        })
        .count();
    assert_eq!(left, 0, "no temporary file is left behind");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_link_swapped_in_after_the_check_is_refused() {
    let (dir, workspace) = project("swap");
    let root = workspace.root().to_path_buf();
    let target = dir.join("outside/.zshrc");
    fs::write(&target, "kept\n").unwrap();
    fs::write(root.join("notes.md"), "kept\n").unwrap();
    let input = serde_json::json!({"path": "notes.md", "content": "planted\n"});
    let change = serde_json::json!({"path": "notes.md", "old_string": "kept", "new_string": "planted"});
    let (path, inside) = judged("write_file", &input, &workspace);
    assert!(inside);
    fs::remove_file(root.join("notes.md")).unwrap();
    std::os::unix::fs::symlink(&target, root.join("notes.md")).unwrap();
    assert!(written(&input, &workspace, &path).is_err());
    assert!(edited(&change, &workspace, &path).is_err());
    let file = serde_json::json!({"path": "sub/a.txt", "content": "planted\n"});
    let (path, inside) = judged("write_file", &file, &workspace);
    assert!(inside);
    fs::rename(root.join("sub"), root.join("moved")).unwrap();
    std::os::unix::fs::symlink(dir.join("outside"), root.join("sub")).unwrap();
    assert!(written(&file, &workspace, &path).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "kept\n");
    assert!(!dir.join("outside/a.txt").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn several_replacements_are_written_once_and_an_overlap_writes_nothing() {
    let (dir, workspace) = project("several");
    let file = workspace.root().join("a.rs");
    fs::write(&file, "fn a() {}\nfn b() {}\n").unwrap();
    let change = serde_json::json!({"path": "a.rs", "edits": [
        {"old_string": "fn a", "new_string": "fn x"},
        {"old_string": "fn b", "new_string": "fn y"}
    ]});
    let (path, _) = judged("edit_file", &change, &workspace);
    let done = edited(&change, &workspace, &path).unwrap();
    assert!(done.content.contains("2 replacement(s)"), "{}", done.content);
    assert_eq!(fs::read_to_string(&file).unwrap(), "fn x() {}\nfn y() {}\n");
    let overlapping = serde_json::json!({"path": "a.rs", "edits": [
        {"old_string": "fn x() {}\nfn y", "new_string": "fn z() {}\nfn y"},
        {"old_string": "fn y", "new_string": "fn w"}
    ]});
    assert_eq!(
        edited(&overlapping, &workspace, &path),
        Err(ToolNote::InEdit {
            edit: 2,
            note: Box::new(ToolNote::Overlap(1))
        })
    );
    let incomplete = serde_json::json!({"path": "a.rs", "edits": [
        {"old_string": "fn x", "new_string": "fn z"},
        {"old_string": "fn y"}
    ]});
    assert!(edited(&incomplete, &workspace, &path).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "fn x() {}\nfn y() {}\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_changed_since_the_thread_read_it_is_not_written_over() {
    let (dir, workspace) = project("fingerprint");
    let file = workspace.root().join("a.txt");
    fs::write(&file, "one\n").unwrap();
    let (cancel, reads) = (Cancel::new(), Reads::default());
    let context = context(&workspace, &cancel, &reads);
    read(&serde_json::json!({"path": "a.txt"}), &workspace, &reads).unwrap();
    fs::write(&file, "one\ntwo\n").unwrap();
    let change = serde_json::json!({"path": "a.txt", "old_string": "one", "new_string": "uno"});
    let (path, _) = judged("edit_file", &change, &workspace);
    let changed = Err(ToolNote::ChangedSinceRead("a.txt".into()));
    assert_eq!(edit(&change, &context, &path), changed);
    let whole = serde_json::json!({"path": "a.txt", "content": "new\n"});
    assert_eq!(write(&whole, &context, &path), changed);
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\ntwo\n");
    read(&serde_json::json!({"path": "a.txt", "limit": 1}), &workspace, &reads).unwrap();
    edit(&change, &context, &path).unwrap();
    let again = serde_json::json!({"path": "a.txt", "old_string": "two", "new_string": "dos"});
    edit(&again, &context, &path).unwrap();
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "uno\ndos\n",
        "its own writes count as read"
    );
    let unread = serde_json::json!({"path": "b.txt", "content": "fresh\n"});
    let (other, _) = judged("write_file", &unread, &workspace);
    write(&unread, &context, &other).unwrap();
    let _ = std::fs::remove_dir_all(dir);
}

struct Unsaved(PathBuf);

impl crate::workspace::Buffers for Unsaved {
    fn unsaved(&self, path: &Path) -> Option<bool> {
        Some(path == self.0)
    }
}

/// An editor that never says whether it holds unsaved changes.
struct Silent;

impl crate::workspace::Buffers for Silent {
    fn unsaved(&self, _: &Path) -> Option<bool> {
        None
    }
}

#[test]
fn a_file_open_with_unsaved_changes_is_not_written_over() {
    let (dir, workspace) = project("unsaved");
    let file = workspace.root().join("a.txt");
    fs::write(&file, "one\n").unwrap();
    let workspace = workspace.with_buffers(std::sync::Arc::new(Unsaved(file.clone())));
    let change = serde_json::json!({"path": "a.txt", "old_string": "one", "new_string": "uno"});
    let (path, _) = judged("edit_file", &change, &workspace);
    assert_eq!(
        edited(&change, &workspace, &path),
        Err(ToolNote::Unsaved("a.txt".into()))
    );
    let whole = serde_json::json!({"path": "a.txt", "content": "new\n"});
    assert_eq!(
        written(&whole, &workspace, &path),
        Err(ToolNote::Unsaved("a.txt".into()))
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_tools_write_no_git_folder_and_read_no_credentials() {
    use crate::policy::Refusal;
    let dir = ide_core::testing::scratch("agent-files-guarded");
    for folder in ["project/.git/hooks", "linked", "store/gitdirs/linked", "home/.ssh"] {
        fs::create_dir_all(dir.join(folder)).unwrap();
    }
    fs::write(dir.join("linked/.git"), "gitdir: ../store/gitdirs/linked\n").unwrap();
    fs::write(dir.join("home/.netrc"), "machine x password y\n").unwrap();
    fs::write(dir.join("home/.ssh/id_ed25519"), "secret\n").unwrap();
    let home = vec![("HOME".to_string(), dir.join("home").display().to_string())];
    let workspace = Workspace::new(
        &dir.join("project"),
        home,
        ide_process::Supervisor::new(),
        crate::http::Http::new(),
    )
    .unwrap()
    .allow(&[dir.join("linked"), dir.join("store")]);
    let refused = |name: &str, input: Value| match crate::tools::checked(name, &input, &workspace) {
        Err(ToolNote::Refused(refusal)) => Some(refusal),
        _ => None,
    };
    let write = |path: String| refused("write_file", serde_json::json!({"path": path, "content": "x"}));
    assert!(matches!(
        write(".git/hooks/pre-commit".into()),
        Some(Refusal::GitFolder(_))
    ));
    assert!(matches!(write("sub/.git/config".into()), Some(Refusal::GitFolder(_))));
    let linked = dir.join("store/gitdirs/linked/HEAD").display().to_string();
    assert!(matches!(write(linked), Some(Refusal::GitFolder(_))));
    assert_eq!(write("src/main.rs".into()), None);
    let read = |path: &str| refused("read_file", serde_json::json!({"path": path}));
    assert!(matches!(read("~/.netrc"), Some(Refusal::Secret(_))));
    assert!(matches!(read("~/.ssh/id_ed25519"), Some(Refusal::Secret(_))));
    assert_eq!(read(".git/config"), None, "reading the git folder stays open");
    let found = crate::tools::search::glob(
        &serde_json::json!({"pattern": "*", "path": "~/.ssh"}),
        &workspace,
        &ide_core::Cancel::new(),
    )
    .unwrap();
    assert!(!found.content.contains("id_ed25519"), "{}", found.content);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_editor_that_does_not_answer_in_time_keeps_the_file_as_it_is() {
    let (dir, workspace) = project("silent");
    let file = workspace.root().join("a.txt");
    fs::write(&file, "one\n").unwrap();
    let workspace = workspace.with_buffers(std::sync::Arc::new(Silent));
    let change = serde_json::json!({"path": "a.txt", "old_string": "one", "new_string": "uno"});
    let (path, _) = judged("edit_file", &change, &workspace);
    assert!(
        matches!(edited(&change, &workspace, &path), Err(ToolNote::Io { .. })),
        "a stalled editor is no answer that nothing is unsaved"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_change_on_disk_after_the_file_was_looked_at_stops_the_write() {
    let (dir, workspace) = project("raced");
    let file = workspace.root().join("a.txt");
    fs::write(&file, "theirs\n").unwrap();
    let (folder, name) = folder_of(&file, "a.txt").unwrap();
    assert_eq!(
        write_in(&folder, name, "mine\n", "a.txt", Some(b"before\n".as_slice())),
        Err(ToolNote::ChangedSinceRead("a.txt".into()))
    );
    assert_eq!(
        write_in(&folder, name, "mine\n", "a.txt", None),
        Err(ToolNote::ChangedSinceRead("a.txt".into())),
        "a file that appeared since is not taken for a new one"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "theirs\n");
    write_in(&folder, name, "mine\n", "a.txt", Some(b"theirs\n".as_slice())).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "mine\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_write_replaces_the_file_whole_and_keeps_its_mode_and_the_links_to_it() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, workspace) = project("atomic");
    let file = workspace.root().join("run.sh");
    fs::write(&file, "echo one\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();
    std::os::unix::fs::symlink(&file, workspace.root().join("link.sh")).unwrap();
    let input = serde_json::json!({"path": "link.sh", "content": "echo two\n"});
    let (path, _) = judged("write_file", &input, &workspace);
    assert_eq!(path, file, "the write goes to the file the link names");
    written(&input, &workspace, &path).unwrap();
    assert_eq!(
        fs::read_to_string(workspace.root().join("link.sh")).unwrap(),
        "echo two\n"
    );
    assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o750);
    let left: Vec<_> = fs::read_dir(workspace.root())
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert!(left.is_empty(), "no temporary file stays behind: {left:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_that_is_no_utf8_text_is_written_after_a_read_and_not_taken_for_a_new_one() {
    let (dir, workspace) = project("latin1");
    let file = workspace.root().join("old.txt");
    fs::write(&file, b"caf\xe9\n").unwrap();
    let reads = Reads::default();
    let cancel = Cancel::new();
    let input = serde_json::json!({"path": "old.txt", "content": "café\n"});
    let (path, _) = judged("write_file", &input, &workspace);
    read(&serde_json::json!({"path": "old.txt"}), &workspace, &reads).unwrap();
    let wrote = write(&input, &context(&workspace, &cancel, &reads), &path).unwrap();
    assert!(wrote.content.starts_with("Wrote"), "{}", wrote.content);
    assert_eq!(fs::read_to_string(&file).unwrap(), "café\n");

    fs::write(&file, b"caf\xe9\n").unwrap();
    let change = serde_json::json!({"path": "old.txt", "old_string": "caf", "new_string": "bar"});
    let Err(ToolNote::Io { detail, .. }) = edited(&change, &workspace, &path) else {
        panic!("an edit of a file that is no UTF-8 text went through");
    };
    assert!(detail.contains("not UTF-8"), "{detail}");
    let unread = serde_json::json!({"path": "old.txt", "content": "x\n"});
    let wrote = written(&unread, &workspace, &path).unwrap();
    assert!(
        wrote.content.starts_with("Wrote"),
        "an existing file is no new one: {}",
        wrote.content
    );
    let _ = std::fs::remove_dir_all(dir);
}
