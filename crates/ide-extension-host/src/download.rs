//! Files an extension downloads into its work folder: they arrive in a folder of the app's own and are moved into
//! place once they are whole.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

use flate2::read::MultiGzDecoder;
use ide_core::Cancel;
use ide_extension_wire::Archive;
use ide_net::unpack::{self, Limits, Links};
use ide_process::private_dir::PrivateDir;

use crate::error::Reason;
use crate::fetch::Fetch;
use crate::folder::{Folder, words};
use crate::zip;

/// The largest file that is downloaded.
const DOWNLOAD: u64 = 1024 * 1024 * 1024;

/// The most a download unpacks to.
const LIMITS: Limits = Limits {
    bytes: 3 * 1024 * 1024 * 1024,
    entries: 100_000,
};

/// Downloads `url` to `path` in `folder`: a file, or for an archive the folder it is unpacked into beside what is
/// there. `staging` is a folder of the app's own on the same volume.
pub(crate) fn download(
    fetch: &Fetch,
    staging: &Path,
    folder: &Folder,
    url: &str,
    path: &str,
    archive: Archive,
) -> Result<(), Reason> {
    let target = folder
        .resolve_making(path)
        .map_err(|error| Reason::from(words(error)))?;
    fs::create_dir_all(staging)?;
    let staging = PrivateDir::new_in(staging, "download")?;
    let loaded = staging.path().join("loaded");
    ide_net::download(fetch, url, &loaded, fetch.cancel, Some(DOWNLOAD), &mut |_, _| {}).map_err(Reason::of)?;
    let unpacked = staging.path().join("unpacked");
    match archive {
        Archive::Plain => return place(&loaded, &target),
        Archive::Gzip => {
            gunzip(&loaded, &unpacked, fetch.cancel)?;
            return place(&unpacked, &target);
        }
        Archive::TarGzip => {
            fs::create_dir(&unpacked)?;
            let mut packed = MultiGzDecoder::new(File::open(&loaded)?);
            unpack::unpack(&mut packed, &unpacked, None, Links::Make, LIMITS, fetch.cancel).map_err(Reason::of)?;
        }
        Archive::Zip => {
            fs::create_dir(&unpacked)?;
            zip::unpack(&loaded, &unpacked, LIMITS, fetch.cancel)?;
        }
    }
    merge(&unpacked, &target)?;
    Ok(())
}

fn gunzip(from: &Path, to: &Path, cancel: &Cancel) -> Result<(), Reason> {
    let mut packed = MultiGzDecoder::new(File::open(from)?).take(LIMITS.bytes + 1);
    let mut out = File::create_new(to)?;
    let mut buffer = vec![0; 64 * 1024];
    let mut written = 0;
    loop {
        if cancel.is_cancelled() {
            return Err("the extension was stopped".into());
        }
        let read = packed.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        written += read as u64;
        if written > LIMITS.bytes {
            return Err(Reason(format!("it unpacks to more than {} bytes", LIMITS.bytes)));
        }
        out.write_all(&buffer[..read])?;
    }
}

/// Puts the file `from` where `to` is, unless that is a folder.
fn place(from: &Path, to: &Path) -> Result<(), Reason> {
    if to.is_dir() {
        return Err("there is a folder at the path to download to".into());
    }
    Ok(fs::rename(from, to)?)
}

/// Moves `from` to `to`; folders on both sides become one, and anything else gives way to what is new.
pub(crate) fn merge(from: &Path, to: &Path) -> io::Result<()> {
    let is_folder = |path: &Path| fs::symlink_metadata(path).is_ok_and(|found| found.is_dir());
    if is_folder(from) && is_folder(to) {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            merge(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if is_folder(to) {
        fs::remove_dir_all(to)?;
    } else if fs::symlink_metadata(to).is_ok() {
        fs::remove_file(to)?;
    }
    fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_become_one_and_files_give_way() {
        let dir = ide_core::testing::scratch("merge");
        let write = |path: &str, text: &str| {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write("old/a/kept", "1");
        write("old/a/changed", "1");
        write("old/file", "1");
        write("new/a/changed", "2");
        write("new/file/inside", "2");
        merge(&dir.join("new"), &dir.join("old")).unwrap();
        let read = |path: &str| fs::read_to_string(dir.join("old").join(path)).unwrap();
        assert_eq!(
            (read("a/kept"), read("a/changed"), read("file/inside")),
            ("1".into(), "2".into(), "2".into())
        );
    }
}
