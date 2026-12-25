//! Installing a package (E534, E535): fetched and unpacked in a folder of its own, checked whole, and only then put into
//! the store. Whatever ends it before that, the version in use stays.

use std::fs::{self, File};
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};

use ide_core::small_file::{self, Links as FileLinks};
use ide_core::{Cancel, clock};
use ide_net::Net;
use ide_net::install::{Progress, Step};
use ide_net::unpack::{Links, unpack};
use ide_process::Supervisor;
use ide_process::private_dir::PrivateDir;

use crate::error::Error;
use crate::files::{self, Flush, LIMITS};
use crate::gallery::download_address;
use crate::git::{GitAddress, Runner};
use crate::id::{ExtensionId, Key, Version};
use crate::manifest::Manifest;
use crate::package::Package;
use crate::store::{Origin, Record, Store};

/// The largest archive that is downloaded.
const LARGEST_DOWNLOAD: u64 = 128 * 1024 * 1024;

/// The first bytes of a gzip file.
const GZIP: [u8; 2] = [0x1f, 0x8b];

/// Where a package is taken from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The gallery's package `id` in `version`.
    Gallery { id: ExtensionId, version: Version },
    /// The package's own folder on this Mac.
    Folder(PathBuf),
    /// A tar archive, maybe compressed with gzip, of the package's folder or its content.
    Archive(PathBuf),
    /// A git repository, at a branch, tag or commit, else at its main branch.
    Git {
        address: GitAddress,
        revision: Option<String>,
    },
}

/// What installing needs: the store, the network, and for git the supervisor and the login shell's environment.
pub struct Installer<'a> {
    pub store: &'a Store,
    pub net: &'a dyn Net,
    pub supervisor: &'a Supervisor,
    pub env: &'a [(String, String)],
}

/// What was fetched into the staging folder.
struct Fetched {
    origin: Origin,
    archive_sha256: Option<String>,
}

impl Installer<'_> {
    /// Installs the package from `source` and makes it this app's version of the extension, in place of an earlier one;
    /// what was switched off stays off. It takes as long as the download, so it belongs on a worker thread.
    pub fn install(&self, source: &Source, cancel: &Cancel, progress: &mut dyn FnMut(Progress)) -> Result<Key, Error> {
        let staged = self.store.staging()?;
        let new = staged.path().join("new");
        let content = new.join("package");
        fs::create_dir_all(&content)?;
        let fetched = self.fetch(source, &staged, &content, cancel, progress)?;
        progress(Progress::Step(Step::Verifying));
        let asked = match source {
            Source::Gallery { id, version } => Some((id, version)),
            Source::Folder(_) | Source::Archive(_) | Source::Git { .. } => None,
        };
        let package = Package::read(&content, asked.map(|(id, _)| id))?;
        let manifest = package.manifest();
        if let Some((id, version)) = asked
            && (manifest.id != *id || manifest.version != *version)
        {
            return Err(Error::Mismatch {
                expected: format!("{id} {version}"),
                found: format!("{} {}", manifest.id, manifest.version),
            });
        }
        package.check()?;
        let key = Key {
            id: manifest.id.clone(),
            version: manifest.version.clone(),
            sha256: files::digest(&content, Flush::Yes, cancel)?,
        };
        let record = Record {
            key: key.clone(),
            name: manifest.name.clone(),
            origin: fetched.origin,
            installed_at: clock::now_ms(),
            archive_sha256: fetched.archive_sha256,
        };
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        self.store.commit(&staged, &record)?;
        progress(Progress::Step(Step::Done));
        Ok(key)
    }

    /// Puts the files of `source` into the empty folder `content`.
    fn fetch(
        &self,
        source: &Source,
        staged: &PrivateDir,
        content: &Path,
        cancel: &Cancel,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Fetched, Error> {
        let archive = staged.path().join("archive");
        let mut archive_sha256 = None;
        let origin = match source {
            Source::Gallery { id, version } => {
                progress(Progress::Step(Step::Downloading));
                let address = download_address(id, version);
                let mut told = |done, total| progress(Progress::Bytes { done, total });
                let digest =
                    ide_net::download(self.net, &address, &archive, cancel, Some(LARGEST_DOWNLOAD), &mut told)?;
                archive_sha256 = Some(digest);
                progress(Progress::Step(Step::Unpacking));
                extract(&archive, content, Links::Refuse, cancel)?;
                Origin::Gallery
            }
            Source::Folder(path) => {
                if !Manifest::is_in(path) {
                    return Err(Error::NotAPackage);
                }
                progress(Progress::Step(Step::Unpacking));
                files::copy(path, content, LIMITS, cancel)?;
                Origin::Folder { path: path.clone() }
            }
            Source::Archive(path) => {
                progress(Progress::Step(Step::Unpacking));
                extract(path, content, Links::Refuse, cancel)?;
                lift(content, staged)?;
                Origin::Archive { path: path.clone() }
            }
            Source::Git { address, revision } => {
                progress(Progress::Step(Step::Downloading));
                let runner = Runner {
                    supervisor: self.supervisor,
                    env: self.env,
                    cancel,
                };
                let repository = staged.path().join("repository");
                let revision = runner.fetch(address, revision.as_deref(), &repository, &archive)?;
                progress(Progress::Step(Step::Unpacking));
                extract(&archive, content, Links::LeaveOut, cancel)?;
                Origin::Git {
                    address: address.as_str().to_string(),
                    revision,
                }
            }
        };
        Ok(Fetched { origin, archive_sha256 })
    }
}

/// Unpacks the tar archive `from`, compressed or not, into the empty folder `into`.
fn extract(from: &Path, into: &Path, links: Links, cancel: &Cancel) -> Result<(), Error> {
    let (file, _) = small_file::open(from, FileLinks::Follow)?;
    let mut tar: Box<dyn Read> = if is_gzip(&file)? {
        Box::new(flate2::read::GzDecoder::new(BufReader::new(file)))
    } else {
        Box::new(BufReader::new(file))
    };
    unpack(&mut tar, into, None, links, LIMITS, cancel).map_err(|error| match Error::from(error) {
        // flate2 tells of damaged data by these kinds, which no disk gives.
        Error::Io(error) if matches!(error.kind(), io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData) => {
            Error::Refused(error.to_string())
        }
        Error::Io(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
            Error::Refused("the archive ends early".into())
        }
        // Two entries of one name, or of names that differ only in case.
        Error::Io(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Error::Refused("the archive has two files of one name".into())
        }
        other => other,
    })
}

fn is_gzip(file: &File) -> io::Result<bool> {
    let mut start = [0u8; 2];
    let read = std::os::unix::fs::FileExt::read_at(file, &mut start, 0)?;
    Ok(read == 2 && start == GZIP)
}

/// Moves the package up where the archive holds its folder rather than its content, as those of a release do.
fn lift(content: &Path, staged: &PrivateDir) -> Result<(), Error> {
    if Manifest::is_in(content) {
        return Ok(());
    }
    let folders = files::listed(content, "", |path| content.join(path).is_dir())?;
    if let [only] = &folders[..]
        && Manifest::is_in(&content.join(only))
    {
        let aside = staged.path().join("lifted");
        fs::rename(content.join(only), &aside)?;
        fs::remove_dir_all(content)?;
        fs::rename(&aside, content)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
