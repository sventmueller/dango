//! The folders a client picks a workspace from.

use std::path::{Path, PathBuf};

use ide_wire::{FolderList, Reply, refusal};
use splat_i18n::t;

use crate::Tabs;
use crate::workspace_list::shown;

/// The folders inside `folder`, the home folder when `None`; never outside `home`, so a paired device sees no more of
/// the machine than its user's own folders. The folder `tabs` set apart is not among them.
pub fn browse(tabs: &Tabs, home: &Path, folder: Option<&Path>) -> Reply {
    let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let asked = folder.map_or_else(
        || home.clone(),
        |folder| {
            if folder.is_absolute() {
                folder.to_path_buf()
            } else {
                home.join(folder)
            }
        },
    );
    let Ok(folder) = std::fs::canonicalize(&asked) else {
        return Reply::refused_as(refusal::NO_FOLDER, t("Den Ordner gibt es nicht."));
    };
    if !folder.starts_with(&home) {
        return Reply::refused_as(refusal::NO_FOLDER, t("Wählbar sind nur Ordner im Home-Ordner."));
    }
    if tabs.is_apart(&folder) {
        return Reply::refused_as(refusal::NO_FOLDER, crate::set_apart());
    }
    let folders = match inside(tabs, &folder) {
        Ok(folders) => folders,
        Err(error) => return Reply::refused(error.to_string()),
    };
    let parent = (folder != home)
        .then(|| folder.parent().map(Path::to_path_buf))
        .flatten()
        .filter(|parent| parent.starts_with(&home));
    Reply::Folders(FolderList {
        shown: shown(&folder),
        folder,
        parent,
        folders,
    })
}

/// The names of the folders in `folder` that are neither hidden nor set apart, sorted as Finder sorts them.
fn inside(tabs: &Tabs, folder: &Path) -> std::io::Result<Vec<String>> {
    let mut folders: Vec<String> = (std::fs::read_dir(folder)?.flatten())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let path: PathBuf = entry.path();
            (!name.starts_with('.') && path.is_dir() && !tabs.is_apart(&path)).then_some(name)
        })
        .collect();
    folders.sort_by_key(|name| name.to_lowercase());
    Ok(folders)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsing_lists_the_visible_folders_and_stays_in_home() {
        let scratch = ide_core::testing::Scratch::new("server-browse");
        let home = scratch.path().join("home");
        for folder in ["code/app", "code/Lib", "code/.hidden", "Documents"] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        std::fs::write(home.join("code/file.txt"), "x").unwrap();
        std::fs::create_dir_all(scratch.path().join("outside")).unwrap();

        let tabs = Tabs::default();
        let Reply::Folders(top) = browse(&tabs, &home, None) else {
            panic!("no folders");
        };
        assert_eq!(top.folders, ["code", "Documents"]);
        assert_eq!(top.parent, None, "nothing above home");

        let Reply::Folders(code) = browse(&tabs, &home, Some(Path::new("code"))) else {
            panic!("no folders");
        };
        assert_eq!(code.folders, ["app", "Lib"], "hidden folders and files left out");
        assert_eq!(code.parent, Some(std::fs::canonicalize(&home).unwrap()));

        for outside in [scratch.path().join("outside"), home.join("code/../..")] {
            assert!(
                matches!(browse(&tabs, &home, Some(&outside)), Reply::Refused(_)),
                "{}",
                outside.display()
            );
        }
        assert!(matches!(
            browse(&tabs, &home, Some(Path::new("missing"))),
            Reply::Refused(_)
        ));
    }
}
