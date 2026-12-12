use super::*;

#[test]
fn a_file_is_text_without_nul_bytes_in_utf8() {
    assert_eq!(text_of(b"fn main() {}\n"), Some("fn main() {}\n"));
    assert_eq!(text_of(b"a\0b"), None);
    assert_eq!(text_of(&[0xff, 0xfe]), None);
}

#[test]
fn paths_and_links_stay_inside_the_project() {
    let scratch = std::env::temp_dir().join(format!("companion-files-{}", std::process::id()));
    let root = scratch.join("project");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(scratch.join("secret.txt"), "outside").unwrap();
    std::os::unix::fs::symlink(scratch.join("secret.txt"), root.join("link.txt")).unwrap();
    assert!(inside(&root, "src/main.rs").is_some());
    assert!(inside(&root, "").is_some());
    assert!(inside(&root, "link.txt").is_none());
    assert!(inside(&root, "missing.rs").is_none());
    let text = read(&root, "src/main.rs", Here::Mac).unwrap();
    assert_eq!(text.text, "fn main() {}\n");
    assert!(read(&root, "link.txt", Here::Mac).is_err());
    std::fs::write(root.join(".env"), "KEY=1").unwrap();
    assert!(read(&root, ".env", Here::Mac).unwrap().reason.is_some());
    let entries = entries_of(&listed(&root.canonicalize().unwrap(), &root.canonicalize().unwrap()).unwrap());
    assert_eq!(entries[0].name, "src");
    assert!(entries[0].folder);
    write_new(&root, "src/new.md", b"# New\n", Here::Mac).unwrap();
    assert_eq!(std::fs::read(root.join("src/new.md")).unwrap(), b"# New\n");
    assert!(write_new(&root, "src/new.md", b"again", Here::Mac).is_err());
    assert!(write_new(&root, "missing/new.md", b"x", Here::Mac).is_err());
    assert!(write_new(&root, ".env.local", b"KEY=1", Here::Mac).is_err());
    let revision = read(&root, "src/new.md", Here::Mac).unwrap().revision.unwrap();
    assert!(write_over(&root, "src/new.md", b"# Changed\n", "0-0", Here::Mac).is_err());
    write_over(&root, "src/new.md", b"# Changed\n", &revision, Here::Mac).unwrap();
    assert_eq!(std::fs::read(root.join("src/new.md")).unwrap(), b"# Changed\n");
    assert!(
        write_over(&root, "src/new.md", b"# Again\n", &revision, Here::Mac).is_err(),
        "the file changed since"
    );
    std::fs::write(
        root.join("keys.txt"),
        "token = ghp_abcdefghijklmnopqrstuvwxyz0123456789\n",
    )
    .unwrap();
    assert_eq!(
        read(&root, "keys.txt", Here::Mac).unwrap().revision,
        None,
        "masked text is never written back"
    );
    std::fs::create_dir_all(scratch.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(scratch.join("elsewhere"), root.join("out")).unwrap();
    assert!(write_new(&root, "out/escape.md", b"x", Here::Mac).is_err());
    assert!(!scratch.join("elsewhere/escape.md").exists());
    std::fs::write(root.join("shot.png"), [0x89, b'P', b'N', b'G', 0]).unwrap();
    let (preview, file) = prepared(&root, "shot.png", Here::Mac).unwrap();
    assert_eq!((preview.size, preview.reason), (5, None));
    assert_eq!(file, Some(root.canonicalize().unwrap().join("shot.png")));
    let (secret, file) = prepared(&root, ".env", Here::Mac).unwrap();
    assert!(secret.reason.is_some() && file.is_none());
    assert!(prepared(&root, "link.txt", Here::Mac).is_err());
    std::fs::remove_dir_all(scratch).unwrap();
}

#[test]
fn the_git_folder_links_to_keys_and_unlisted_folders_stay_closed() {
    let scratch = std::env::temp_dir().join(format!("companion-git-{}", std::process::id()));
    let root = scratch.join("project");
    std::fs::create_dir_all(root.join(".git/hooks")).unwrap();
    std::fs::create_dir_all(root.join("target/debug")).unwrap();
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
    std::fs::write(root.join(".git/config"), "[core]\n").unwrap();
    std::fs::write(root.join(".env"), "KEY=1").unwrap();
    std::os::unix::fs::symlink(root.join(".env"), root.join("notes.txt")).unwrap();
    std::os::unix::fs::symlink(root.join(".git/config"), root.join("config.txt")).unwrap();
    assert!(in_git(Path::new(".git/hooks/pre-commit")) && in_git(Path::new("sub/.GIT/config")));
    assert!(!in_git(Path::new(".github/workflows/ci.yml")) && !in_git(Path::new(".gitignore")));
    assert!(inside(&root, ".git/config").is_none());
    assert!(inside(&root, ".git").is_none());
    assert!(read(&root, "config.txt", Here::Mac).is_err());
    assert!(write_new(&root, ".git/hooks/pre-commit", b"#!/bin/sh\n", Here::Mac).is_err());
    assert!(!root.join(".git/hooks/pre-commit").exists());
    assert!(write_new(&root, "target/debug/x.md", b"x", Here::Mac).is_err());
    write_new(&root, "docs/x.md", b"x", Here::Mac).unwrap();
    assert!(read(&root, "notes.txt", Here::Mac).unwrap().reason.is_some());
    let (preview, file) = prepared(&root, "notes.txt", Here::Mac).unwrap();
    assert!(preview.reason.is_some() && file.is_none());
    std::fs::remove_dir_all(scratch).unwrap();
}

#[test]
fn a_folder_lists_its_entries_folders_first_and_says_when_it_is_empty() {
    let scratch = ide_core::testing::Scratch::new("files-listing");
    let root = scratch.path().to_path_buf();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("empty")).unwrap();
    std::fs::write(root.join("B.md"), "b").unwrap();
    std::fs::write(root.join("a.txt"), "aa").unwrap();
    let Detail::Folder(top) = listing(&root, String::new()).unwrap() else {
        panic!("a listing")
    };
    let names: Vec<(&str, bool, Option<u64>)> = (top.entries.iter())
        .map(|e| (e.name.as_str(), e.folder, e.size))
        .collect();
    assert_eq!(
        names,
        [
            ("empty", true, None),
            ("src", true, None),
            ("a.txt", false, Some(2)),
            ("B.md", false, Some(1))
        ]
    );
    assert_eq!((top.path.as_str(), top.reason), ("", None));
    let Detail::Folder(empty) = listing(&root, "empty".into()).unwrap() else {
        panic!("a listing")
    };
    assert!(empty.entries.is_empty() && empty.reason.is_some());
    assert_eq!(listing(&root, "missing".into()), Err(Explained(outside())));
}

#[test]
fn a_file_names_its_revision_only_where_the_iphone_may_save_it() {
    let scratch = ide_core::testing::Scratch::new("files-text");
    let root = scratch.path().to_path_buf();
    std::fs::write(root.join("a.txt"), "text\n").unwrap();
    let Detail::File(writable) = file_text(&root, "a.txt", true, Here::Mac).unwrap() else {
        panic!("a file")
    };
    assert_eq!(writable.text, "text\n");
    assert_eq!(writable.revision, Some(revision_of(b"text\n")));
    let Detail::File(read_only) = file_text(&root, "a.txt", false, Here::Mac).unwrap() else {
        panic!("a file")
    };
    assert_eq!((read_only.text, read_only.revision), ("text\n".to_owned(), None));
    assert!(file_text(&root, "", true, Here::Mac).is_err());
    std::fs::write(root.join("blob.bin"), [1, 0, 2]).unwrap();
    let Detail::File(binary) = file_text(&root, "blob.bin", true, Here::Mac).unwrap() else {
        panic!("a file")
    };
    assert!(binary.text.is_empty() && binary.reason.is_some());
}

#[test]
fn a_revision_changes_with_the_content_and_its_length() {
    assert_eq!(revision_of(b""), "0-cbf29ce484222325");
    assert_ne!(revision_of(b"a"), revision_of(b"b"));
    assert!(revision_of(b"abc").starts_with("3-"));
}
