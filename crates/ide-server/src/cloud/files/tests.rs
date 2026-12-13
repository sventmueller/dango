use std::path::Path;

use ide_companion::Device;
use ide_wire::HeldWorkspace;

use super::*;
use crate::cloud::snapshot::tests::identity;

fn held(folder: &Path, trusted: bool) -> std::sync::Arc<Hub> {
    let hub = Hub::new("9.9.9", |_| {});
    let workspace = HeldWorkspace {
        folder: folder.to_path_buf(),
        name: "work".into(),
        trusted,
    };
    hub.tabs().hold("Mac", vec![workspace], Path::new("/"), false);
    hub
}

fn ask(hub: &Hub, action: &Action) -> Handled {
    carry_out(hub, &identity(Device::Linux), &[], action).expect("a files action")
}

#[test]
fn the_server_lists_reads_and_previews_a_held_workspaces_files() {
    let scratch = ide_core::testing::Scratch::new("server-files-read");
    let root = scratch.path().join("work");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(root.join("shot.png"), [0x89, b'P', b'N', b'G']).unwrap();
    let hub = held(&root, false);
    let workspace = identity(Device::Linux).ids().workspace(&root);
    let want = |want: fn(String, String) -> Want, path: &str| Action::Fetch(want(workspace.clone(), path.into()));
    let Handled::Detail(Detail::Folder(top)) = ask(&hub, &want(|workspace, path| Want::Folder { workspace, path }, ""))
    else {
        panic!("a listing")
    };
    let names: Vec<&str> = top.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["src", "shot.png"]);
    let Handled::Detail(Detail::File(text)) = ask(
        &hub,
        &want(|workspace, path| Want::File { workspace, path }, "src/main.rs"),
    ) else {
        panic!("a file")
    };
    assert_eq!(text.text, "fn main() {}\n");
    assert_eq!(text.revision, None, "an untrusted folder is not written");
    let preview = ask(
        &hub,
        &want(|workspace, path| Want::Preview { workspace, path }, "shot.png"),
    );
    assert!(
        matches!(preview, Handled::DetailAsset(Detail::Preview(_), _)),
        "{preview:?}"
    );
    let outside = ask(
        &hub,
        &want(|workspace, path| Want::File { workspace, path }, ".git/config"),
    );
    assert_eq!(outside, Handled::Refused(files::outside()));
}

#[test]
fn the_server_writes_files_only_in_a_trusted_folder() {
    let scratch = ide_core::testing::Scratch::new("server-files-write");
    let root = scratch.path().join("work");
    std::fs::create_dir_all(&root).unwrap();
    let workspace = identity(Device::Linux).ids().workspace(&root);
    let create = Action::CreateFile {
        workspace: workspace.clone(),
        path: "notes.md".into(),
        text: "# Notes\n".into(),
    };
    assert_eq!(ask(&held(&root, false), &create), refused(not_trusted()));
    assert!(!root.join("notes.md").exists());
    let hub = held(&root, true);
    assert_eq!(ask(&hub, &create), Handled::Done);
    assert_eq!(std::fs::read_to_string(root.join("notes.md")).unwrap(), "# Notes\n");
    let Handled::Detail(Detail::File(text)) = ask(
        &hub,
        &Action::Fetch(Want::File {
            workspace: workspace.clone(),
            path: "notes.md".into(),
        }),
    ) else {
        panic!("a file")
    };
    let save = |revision: &str| Action::SaveFile {
        workspace: workspace.clone(),
        path: "notes.md".into(),
        text: "# Changed\n".into(),
        revision: revision.to_owned(),
    };
    assert_eq!(ask(&hub, &save("0-0")), refused(Here::Server.file_changed()));
    assert_eq!(ask(&hub, &save(&text.revision.unwrap())), Handled::Done);
    assert_eq!(std::fs::read_to_string(root.join("notes.md")).unwrap(), "# Changed\n");
}
