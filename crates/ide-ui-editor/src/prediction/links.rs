//! Which files may go to a model by where they really lie: a link leads as far as the file it stands for.

use std::path::Path;

use ide_core::explain::Explained;

use super::model::excluded;

/// Why the text of a file stays on the Mac.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Barred {
    /// Links lead it out of the project.
    Outside,
    /// The exclusion list names it or the file it stands for.
    Excluded,
    /// Where it lies cannot be told.
    Unknown(Explained),
}

/// Whether the text of the file at `path` may go out as one of the project at `root`, which keeps to itself what
/// `exclude` names. Blocks.
pub(crate) fn may_go(path: &Path, root: &Path, exclude: &[String]) -> Result<(), Barred> {
    ide_core::main_guard::blocking("the real path of a file for a model");
    let real = |path: &Path| {
        path.canonicalize()
            .map_err(|error| Barred::Unknown(Explained::of(&error)))
    };
    let file = real(path)?;
    if !file.starts_with(real(root)?) {
        return Err(Barred::Outside);
    }
    if excluded(path, exclude) || excluded(&file, exclude) {
        return Err(Barred::Excluded);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_link_out_of_the_project_or_to_an_excluded_file_is_refused() {
        let dir = ide_core::testing::scratch("model-links");
        let (root, outside) = (dir.join("project"), dir.join("outside"));
        for folder in [&root, &outside] {
            std::fs::create_dir(folder).unwrap();
        }
        for file in [outside.join("a.txt"), root.join("plain.txt"), root.join(".env")] {
            std::fs::write(file, "text").unwrap();
        }
        symlink(outside.join("a.txt"), root.join("away.txt")).unwrap();
        symlink("plain.txt", root.join("same.txt")).unwrap();
        symlink(".env", root.join("public.txt")).unwrap();
        symlink("plain.txt", root.join(".env.link")).unwrap();
        symlink(&root, dir.join("linked")).unwrap();
        let exclude = [".env*".to_string()];
        let may = |path: &str| may_go(&root.join(path), &root, &exclude);
        assert_eq!(may("plain.txt"), Ok(()));
        assert_eq!(may("same.txt"), Ok(()));
        assert_eq!(may("away.txt"), Err(Barred::Outside));
        assert_eq!(may("public.txt"), Err(Barred::Excluded));
        assert_eq!(may(".env.link"), Err(Barred::Excluded));
        assert!(
            matches!(may("gone.txt"), Err(Barred::Unknown(_))),
            "a file whose place is unknown stays here"
        );
        let linked = dir.join("linked");
        assert_eq!(may_go(&linked.join("plain.txt"), &linked, &exclude), Ok(()));
    }
}
