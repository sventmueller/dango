//! Where the app keeps its data on this Mac.

use std::path::PathBuf;
use std::sync::OnceLock;

use crate::identity::identity;

static HOME: OnceLock<PathBuf> = OnceLock::new();

/// Puts the data folders under `home` instead of the user's home folder, for self-tests; only the first call counts.
pub fn set_home(home: PathBuf) {
    let _ = HOME.set(home);
}

/// The user's home folder, or the one `set_home` chose.
pub fn home() -> PathBuf {
    if let Some(home) = HOME.get() {
        return home.clone();
    }
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// Settings, sessions and anything else that must survive: `~/Library/Application Support/<bundle id>`.
pub fn data_dir() -> PathBuf {
    identity().data_dir(&home())
}

/// Where the app installs language servers and debug adapters: `tools` in the data folder.
pub fn tools_dir() -> PathBuf {
    data_dir().join("tools")
}

/// Where the server's agents keep the subscriptions the user signed them in to; there once the first one is.
pub fn sign_ins_dir() -> PathBuf {
    data_dir().join(SIGN_INS)
}

/// The name of [`sign_ins_dir`] in the data folder.
pub const SIGN_INS: &str = "limited-logins";

/// What can be rebuilt, such as pasted images and downloaded tools' archives: `~/Library/Caches/<bundle id>`.
pub fn cache_dir() -> PathBuf {
    identity().cache_dir(&home())
}

/// Logs that stay on this Mac: `~/Library/Logs/<bundle id>`.
pub fn logs_dir() -> PathBuf {
    identity().logs_dir(&home())
}

/// The folder of a project's own settings, at its current name or, if only that exists, an earlier one.
pub(crate) fn project_dir(root: &std::path::Path) -> PathBuf {
    identity().project_dir(root)
}

/// A name for the project at `root` in the app's folders: its folder's name, for a person looking, and a hash of the
/// whole path, which keeps two folders of the same name apart.
pub fn project_key(root: &std::path::Path) -> String {
    let name: String = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    format!("{name}-{:016x}", fnv1a(root.as_os_str().as_encoded_bytes()))
}

/// FNV-1a, whose value stays the same across Rust versions, unlike the standard library's hasher.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_projects_key_names_its_folder_and_keeps_same_named_ones_apart() {
        let key = project_key(std::path::Path::new("/work/my shop"));
        assert!(key.starts_with("my_shop-"), "{key}");
        assert_ne!(key, project_key(std::path::Path::new("/other/my shop")));
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn data_lives_under_the_identity_in_the_systems_folder_for_it() {
        let dir = data_dir();
        assert!(dir.ends_with(&identity().bundle_id));
        let of_the_system = if cfg!(target_vendor = "apple") {
            "Library/Application Support"
        } else {
            ".local/share"
        };
        assert!(dir.parent().unwrap().ends_with(of_the_system), "{}", dir.display());
        assert_ne!(data_dir(), cache_dir());
    }

    #[test]
    fn a_project_without_its_folder_gets_the_current_name() {
        let root = std::env::temp_dir().join("ide-core-no-project-folder");
        assert_eq!(project_dir(&root), root.join(&identity().project_dir));
    }
}
