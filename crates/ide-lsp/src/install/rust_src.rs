//! Installing the standard library's source for the login shell's Rust release into the tools folder, which
//! rust-analyzer needs on a remote workspace's copy for type errors against `String` and unknown names (stage 0 in
//! docs/phase-16.md): the archive from static.rust-lang.org, checked against the digest published beside it, kept
//! outside the toolchain.

use std::fs;
use std::path::{Path, PathBuf};

use super::{Installer, Run};
use crate::rust_toolchain::{rust_src, toolchain};
use ide_net::Cancel;
use ide_net::install::{InstallError, Progress, Step};

/// Where static.rust-lang.org keeps the releases.
const DIST: &str = "https://static.rust-lang.org/dist";

/// The digest of `rust-src-<release>.tar.gz.sha256`: the first word, 64 hex digits.
fn published(text: &str) -> Option<String> {
    let word = text.split_whitespace().next()?;
    (word.len() == 64 && word.bytes().all(|b| b.is_ascii_hexdigit())).then(|| word.to_ascii_lowercase())
}

impl Installer {
    /// Downloads, checks and unpacks `rust-src` for the release the login shell's `rustc` names in the tools folder.
    pub(super) fn rust_src(
        &self,
        cancel: &Cancel,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<PathBuf, InstallError> {
        fs::create_dir_all(&self.tools)?;
        let found = toolchain(&self.supervisor, &self.env, &self.tools).ok_or(InstallError::Missing("rustc"))?;
        if !found.stable() {
            return Err(InstallError::Unusable(format!(
                "rust-src of {} comes with rustup component add rust-src",
                found.release
            )));
        }
        self.rust_src_of(&found.release, DIST, cancel, progress)
    }

    /// Installs `rust-src` of `release` from `dist`.
    fn rust_src_of(
        &self,
        release: &str,
        dist: &str,
        cancel: &Cancel,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<PathBuf, InstallError> {
        let folder = self.tools.join("rust-src");
        fs::create_dir_all(&folder)?;
        let id = std::process::id();
        let digest_file = Scratch(folder.join(format!(".rust-src-{id}.sha256")));
        let packed = Scratch(folder.join(format!(".rust-src-{id}.tar.gz")));
        let unpacking = Unpacking(folder.join(format!(".rust-src-{release}-{id}")));
        let url = format!("{dist}/rust-src-{release}.tar.gz");
        progress(Progress::Step(Step::Downloading));
        self.download(&format!("{url}.sha256"), &digest_file.0, cancel, &mut |_| {})?;
        let expected = fs::read_to_string(&digest_file.0)
            .ok()
            .and_then(|text| published(&text))
            .ok_or(InstallError::Unverifiable)?;
        let actual = self.download(&url, &packed.0, cancel, progress)?;
        progress(Progress::Step(Step::Verifying));
        if actual != expected {
            return Err(InstallError::Checksum { expected, actual });
        }
        progress(Progress::Step(Step::Unpacking));
        let _ = fs::remove_dir_all(&unpacking.0);
        fs::create_dir_all(&unpacking.0)?;
        let (archive, into) = (packed.0.display().to_string(), unpacking.0.display().to_string());
        let tar = Path::new("/usr/bin/tar");
        let args = ["-xzf", &archive, "-C", &into, "--strip-components", "1"];
        self.command(&self.env, tar, &args, &folder, &mut Run { cancel, progress })?;
        let kept = folder.join(release);
        let library = rust_src(&self.tools, release);
        let unpacked = unpacking.0.join(library.strip_prefix(&kept).unwrap_or(&library));
        if !unpacked.is_dir() {
            return Err(InstallError::Unusable(format!(
                "the archive of rust-src {release} holds no {}",
                unpacked.display()
            )));
        }
        let _ = fs::remove_dir_all(&kept);
        fs::rename(&unpacking.0, &kept)?;
        Ok(library)
    }
}

/// A file that exists only during an installation; removed when it ends, whichever way.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A folder that exists only while an archive is unpacked; removed when it ends, unless it was moved into place.
struct Unpacking(PathBuf);

impl Drop for Unpacking {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io;
    use std::sync::Arc;

    use ide_net::{Download, Net};
    use ide_process::Supervisor;
    use sha2::{Digest, Sha256};

    use super::*;

    struct Served(HashMap<String, Vec<u8>>);

    impl Net for Served {
        fn get(&self, url: &str, _: &str) -> io::Result<Download> {
            let bytes = self.0.get(url).cloned().ok_or_else(|| io::Error::other("404"))?;
            Ok(Download {
                length: Some(bytes.len() as u64),
                body: Box::new(io::Cursor::new(bytes)),
            })
        }
    }

    /// The archive of a release as static.rust-lang.org lays it out, with one file of the library.
    fn archive(dir: &Path) -> Vec<u8> {
        let library = dir.join("rust-src-1.0.0/rust-src/lib/rustlib/src/rust/library/core");
        fs::create_dir_all(&library).unwrap();
        fs::write(library.join("lib.rs"), "pub struct Core;\n").unwrap();
        let packed = dir.join("packed.tar.gz");
        let status = std::process::Command::new("/usr/bin/tar")
            .args(["-czf", &packed.display().to_string(), "-C", &dir.display().to_string()])
            .arg("rust-src-1.0.0")
            .status()
            .unwrap();
        assert!(status.success());
        fs::read(packed).unwrap()
    }

    fn installer(tools: &Path, files: HashMap<String, Vec<u8>>) -> Installer {
        let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
        Installer::new(&Supervisor::new(), env, tools.to_path_buf(), Arc::new(Served(files)))
    }

    #[test]
    fn rust_src_is_checked_against_the_published_digest_and_unpacked_beside_its_release() {
        let scratch = ide_core::testing::scratch("lsp-rust-src");
        let packed = archive(&scratch.join("source"));
        let digest: String = Sha256::digest(&packed).iter().map(|b| format!("{b:02x}")).collect();
        let tools = scratch.join("tools");
        let url = "https://dist.invalid/rust-src-1.0.0.tar.gz";
        let files = HashMap::from([
            (url.to_string(), packed.clone()),
            (
                format!("{url}.sha256"),
                format!("{digest}  rust-src-1.0.0.tar.gz\n").into_bytes(),
            ),
        ]);
        let library = installer(&tools, files)
            .rust_src_of("1.0.0", "https://dist.invalid", &Cancel::new(), &mut |_| {})
            .unwrap();
        assert_eq!(library, rust_src(&tools, "1.0.0"));
        assert!(library.join("core/lib.rs").is_file());
        let left: Vec<_> = fs::read_dir(tools.join("rust-src"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["1.0.0"], "no scratch files stay behind");

        let wrong = HashMap::from([
            (url.to_string(), packed),
            (format!("{url}.sha256"), format!("{}  x\n", "0".repeat(64)).into_bytes()),
        ]);
        let other = scratch.join("other");
        let refused =
            installer(&other, wrong).rust_src_of("1.0.0", "https://dist.invalid", &Cancel::new(), &mut |_| {});
        assert!(matches!(refused, Err(InstallError::Checksum { .. })), "{refused:?}");
        assert_eq!(fs::read_dir(other.join("rust-src")).unwrap().count(), 0);
    }

    #[test]
    fn a_digest_file_without_a_digest_leaves_the_download_unverifiable() {
        assert_eq!(
            published(&format!("{}  rust-src.tar.gz", "AB".repeat(32))),
            Some("ab".repeat(32))
        );
        assert_eq!(published("<html>not found</html>"), None);
        let scratch = ide_core::testing::scratch("lsp-rust-src-unverifiable");
        let url = "https://dist.invalid/rust-src-1.0.0.tar.gz";
        let files = HashMap::from([(format!("{url}.sha256"), b"Not Found".to_vec())]);
        let refused =
            installer(&scratch, files).rust_src_of("1.0.0", "https://dist.invalid", &Cancel::new(), &mut |_| {});
        assert!(matches!(refused, Err(InstallError::Unverifiable)), "{refused:?}");
    }
}
