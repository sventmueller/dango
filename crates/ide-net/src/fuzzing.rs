//! Entry points for the fuzz targets in `fuzz/`.
#![expect(clippy::expect_used, reason = "fuzz harness: a failure is the finding")]

use std::fs;
use std::path::Path;

use crate::Cancel;
use crate::unpack::{Limits, Links, unpack as unpacked};

/// Unpacks `bytes` as a tar stream into a folder of the process; no link in it may lead out of it.
pub fn unpack(bytes: &[u8]) {
    let limits = Limits {
        bytes: 64 * 1024,
        entries: 32,
    };
    let dir = std::env::temp_dir().join(format!("fuzz-unpack-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("the temporary folder takes a folder");
    let dir = dir.canonicalize().expect("the folder is there");
    let _ = unpacked(&mut &*bytes, &dir, None, Links::Make, limits, &Cancel::new());
    stays_inside(&dir, &dir);
}

fn stays_inside(folder: &Path, root: &Path) {
    for entry in fs::read_dir(folder).expect("the folder is read").flatten() {
        let (path, kind) = (entry.path(), entry.file_type().expect("the entry is there"));
        if kind.is_symlink() {
            if let Ok(target) = path.canonicalize() {
                assert!(target.starts_with(root), "{} -> {}", path.display(), target.display());
            }
        } else if kind.is_dir() {
            stays_inside(&path, root);
        }
    }
}
