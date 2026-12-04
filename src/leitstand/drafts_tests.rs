use std::path::{Path, PathBuf};

use ide_factory::OrderId;
use ide_factory::options::OptionProblem;
use ide_ui_factory::KeptFile;
use ide_ui_factory::model::draft::{Draft, DraftFile};

use super::{freeze, keep, read, write};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("leitstand-drafts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("root/docs")).unwrap_or_default();
    std::fs::create_dir_all(dir.join("project")).unwrap_or_default();
    dir
}

fn never(_: &str) -> Option<bool> {
    Some(false)
}

#[test]
fn a_draft_comes_back_from_its_folder_with_its_copies() {
    let dir = scratch("back");
    let project = dir.join("project");
    let outside = dir.join("spec.pdf");
    std::fs::write(&outside, b"%PDF").unwrap_or_default();
    let copy = keep(&project, "d-1", &KeptFile::File(outside)).unwrap_or_default();
    let picture = keep(&project, "d-1", &KeptFile::Picture("pasted.png".into(), vec![1, 2])).unwrap_or_default();
    assert!(copy.starts_with(project.join("drafts/d-1")), "{}", copy.display());
    assert_ne!(copy, picture);
    let mut draft = Draft::new("d-1", 5);
    draft.set_texts("Export", "Export the table.");
    draft.set_files(vec![DraftFile::Copy { path: copy }, DraftFile::Copy { path: picture }]);
    write(&project, &draft).unwrap_or_default();
    assert_eq!(read(&project), vec![draft]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn starting_freezes_project_files_by_path_and_copies_outside_ones_for_the_agents() {
    let dir = scratch("freeze");
    let (root, project) = (dir.join("root"), dir.join("project"));
    std::fs::write(root.join("docs/spec.md"), "# Spec\n").unwrap_or_default();
    let outside = keep(&project, "d-2", &KeptFile::Picture("shot.png".into(), vec![0x89, 0x50])).unwrap_or_default();
    let mut draft = Draft::new("d-2", 1);
    draft.set_files(vec![
        DraftFile::Project {
            path: "docs/spec.md".into(),
        },
        DraftFile::Copy { path: outside },
    ]);
    let order = OrderId("o-9".into());
    let frozen = freeze(&root, &project, &order, &draft, &never).unwrap_or_default();
    assert_eq!(frozen.len(), 2);
    assert_eq!(frozen[0].path, "docs/spec.md");
    assert!(frozen[0].in_project);
    assert_eq!(frozen[0].sha256.len(), 64);
    let copied = Path::new(&frozen[1].path);
    assert!(!frozen[1].in_project);
    assert!(
        copied.starts_with(project.join("attachments/o-9")),
        "{}",
        copied.display()
    );
    assert_eq!(std::fs::read(copied).unwrap_or_default(), vec![0x89, 0x50]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_text_file_with_a_secret_or_left_unchecked_keeps_the_order_from_starting() {
    let dir = scratch("secret");
    let (root, project) = (dir.join("root"), dir.join("project"));
    std::fs::write(
        root.join("docs/notes.md"),
        "token = ghp_0123456789abcdefghijklmnopqrstuvwxyz\n",
    )
    .unwrap_or_default();
    let mut draft = Draft::new("d-3", 1);
    draft.set_files(vec![DraftFile::Project {
        path: "docs/notes.md".into(),
    }]);
    let order = OrderId("o-10".into());
    let leaks = |text: &str| Some(text.contains("ghp_"));
    let refused = freeze(&root, &project, &order, &draft, &leaks)
        .err()
        .unwrap_or_default();
    assert_eq!(
        refused,
        [OptionProblem::SecretInAttachment {
            path: "docs/notes.md".into()
        }]
    );
    assert!(!project.join("attachments/o-10").exists());
    let unchecked = freeze(&root, &project, &order, &draft, &|_: &str| None)
        .err()
        .unwrap_or_default();
    assert_eq!(
        unchecked,
        [OptionProblem::UncheckedAttachment {
            path: "docs/notes.md".into()
        }]
    );
    draft.set_files(vec![DraftFile::Project {
        path: "docs/gone.md".into(),
    }]);
    let missing = freeze(&root, &project, &order, &draft, &never)
        .err()
        .unwrap_or_default();
    assert!(matches!(missing.as_slice(), [OptionProblem::MissingAttachment { .. }]));
    let _ = std::fs::remove_dir_all(&dir);
}
