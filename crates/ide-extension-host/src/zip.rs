//! Unpacking a zip archive into a new folder, with the same limits as tar archives have: nothing absolute, no `..`, no
//! link out of the folder, and a most of bytes and entries.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};

use flate2::Crc;
use flate2::read::DeflateDecoder;
use ide_core::Cancel;
use ide_net::unpack::Limits;

use crate::error::Reason;

const END: u32 = 0x0605_4b50;
const ENTRY: u32 = 0x0201_4b50;
const LOCAL: u32 = 0x0403_4b50;

/// The end record and the longest comment after it.
const TAIL: u64 = 22 + 65_535;

/// The largest list of entries that is read.
const DIRECTORY: u32 = 64 * 1024 * 1024;

/// The kinds of files among the bits of a mode.
const KIND: u32 = 0o170_000;
const LINK: u32 = 0o120_000;
const FOLDER: u32 = 0o040_000;

struct Entry {
    path: PathBuf,
    folder: bool,
    link: bool,
    executable: bool,
    deflated: bool,
    crc: u32,
    packed: u32,
    size: u32,
    at: u32,
}

/// Unpacks `archive` into the existing empty folder `into`.
pub(crate) fn unpack(archive: &Path, into: &Path, limits: Limits, cancel: &Cancel) -> Result<(), Reason> {
    let mut file = File::open(archive)?;
    let entries = entries(&mut file, limits)?;
    let mut links = Vec::new();
    for entry in &entries {
        if cancel.is_cancelled() {
            return Err("the extension was stopped".into());
        }
        let path = into.join(&entry.path);
        if entry.folder {
            fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut data = data(&mut file, entry)?;
        if entry.link {
            let mut target = Vec::new();
            copy(&mut data, &mut target, entry, cancel)?;
            links.push((path, target_of(&entry.path, target)?));
        } else {
            let mode = if entry.executable { 0o755 } else { 0o644 };
            let mut out = OpenOptions::new().write(true).create_new(true).mode(mode).open(&path)?;
            copy(&mut data, &mut out, entry, cancel)?;
        }
    }
    // Links come last, so that no file is written through one.
    for (path, target) in links {
        std::os::unix::fs::symlink(target, path)?;
    }
    Ok(())
}

/// The bytes of `entry`, unpacked.
fn data<'a>(file: &'a mut File, entry: &Entry) -> Result<Box<dyn Read + 'a>, Reason> {
    file.seek(SeekFrom::Start(entry.at.into()))?;
    let mut head = [0; 30];
    file.read_exact(&mut head)?;
    if long(&head, 0) != Some(LOCAL) {
        return Err(broken());
    }
    let skipped = i64::from(short(&head, 26).unwrap_or(0)) + i64::from(short(&head, 28).unwrap_or(0));
    file.seek(SeekFrom::Current(skipped))?;
    let packed = BufReader::new(file.take(entry.packed.into()));
    Ok(if entry.deflated {
        Box::new(DeflateDecoder::new(packed))
    } else {
        Box::new(packed)
    })
}

/// Copies what `entry` unpacks to, which has to be as long as it says and to match its checksum.
fn copy(from: &mut dyn Read, to: &mut dyn Write, entry: &Entry, cancel: &Cancel) -> Result<(), Reason> {
    let mut crc = Crc::new();
    let mut left = u64::from(entry.size);
    let mut buffer = vec![0; 64 * 1024];
    loop {
        if cancel.is_cancelled() {
            return Err("the extension was stopped".into());
        }
        let read = from.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        left = left.checked_sub(read as u64).ok_or_else(broken)?;
        crc.update(&buffer[..read]);
        to.write_all(&buffer[..read])?;
    }
    if left > 0 || crc.sum() != entry.crc {
        return Err(broken());
    }
    Ok(())
}

fn entries(file: &mut File, limits: Limits) -> Result<Vec<Entry>, Reason> {
    let length = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(length.saturating_sub(TAIL)))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    let end = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&at| long(&tail, at) == Some(END))
        .ok_or_else(broken)?;
    let count = short(&tail, end + 10).ok_or_else(broken)?;
    let size = long(&tail, end + 12).ok_or_else(broken)?;
    let start = long(&tail, end + 16).ok_or_else(broken)?;
    if count == u16::MAX || start == u32::MAX {
        return Err("the zip archive is larger than 4 GB, which is not supported".into());
    }
    if usize::from(count) > limits.entries || size > DIRECTORY {
        return Err(Reason(format!("the archive has more than {} entries", limits.entries)));
    }
    file.seek(SeekFrom::Start(start.into()))?;
    let mut list = Vec::new();
    file.take(size.into()).read_to_end(&mut list)?;
    let mut entries = Vec::new();
    let (mut at, mut bytes) = (0, 0u64);
    for _ in 0..count {
        let (entry, next) = entry(&list, at)?;
        at = next;
        bytes += entry.as_ref().map_or(0, |entry| entry.size.into());
        if bytes > limits.bytes {
            return Err(Reason(format!(
                "the archive unpacks to more than {} bytes",
                limits.bytes
            )));
        }
        entries.extend(entry);
    }
    Ok(entries)
}

/// The entry at `at` in the list and where the next one starts; none for the folder itself.
fn entry(list: &[u8], at: usize) -> Result<(Option<Entry>, usize), Reason> {
    let number = |offset| long(list, at + offset).ok_or_else(broken);
    let small = |offset| short(list, at + offset).ok_or_else(broken);
    if number(0)? != ENTRY {
        return Err(broken());
    }
    let (name, extra, comment) = (small(28)?, small(30)?, small(32)?);
    let name = list
        .get(at + 46..at + 46 + usize::from(name))
        .and_then(|name| std::str::from_utf8(name).ok())
        .ok_or_else(broken)?;
    let next = at + 46 + name.len() + usize::from(extra) + usize::from(comment);
    if small(8)? & 1 != 0 {
        return Err("the archive is encrypted".into());
    }
    let deflated = match small(10)? {
        0 => false,
        8 => true,
        other => {
            return Err(Reason(format!(
                "the archive is packed with method {other}, which is not supported"
            )));
        }
    };
    // Only an archive made on Unix has a mode.
    let mode = if small(4)? >> 8 == 3 { number(38)? >> 16 } else { 0 };
    let path = inside(name)?;
    if path.as_os_str().is_empty() {
        return Ok((None, next));
    }
    let entry = Entry {
        path,
        folder: name.ends_with('/') || mode & KIND == FOLDER,
        link: mode & KIND == LINK,
        executable: mode & 0o111 != 0,
        deflated,
        crc: number(16)?,
        packed: number(20)?,
        size: number(24)?,
        at: number(42)?,
    };
    Ok((Some(entry), next))
}

/// The path an entry's name stands for, which has to stay in the folder.
fn inside(name: &str) -> Result<PathBuf, Reason> {
    let mut path = PathBuf::new();
    for part in Path::new(name).components() {
        match part {
            Component::Normal(part) if !name.contains('\0') => path.push(part),
            Component::CurDir => {}
            _ => return Err(Reason(format!("{name:?} leaves the archive's folder"))),
        }
    }
    Ok(path)
}

/// Where the link at `path` leads: `..` only first and only up to the unpacked folder, then plain names.
fn target_of(path: &Path, target: Vec<u8>) -> Result<PathBuf, Reason> {
    let target = PathBuf::from(std::ffi::OsString::from_vec(target));
    let depth = path.components().count() - 1;
    let (mut up, mut down) = (0, false);
    for part in target.components() {
        match part {
            Component::ParentDir if !down => up += 1,
            Component::Normal(_) => down = true,
            Component::CurDir => {}
            _ => up = usize::MAX,
        }
        if up > depth {
            return Err(Reason(format!("{} points out of the archive's folder", path.display())));
        }
    }
    Ok(target)
}

fn short(bytes: &[u8], at: usize) -> Option<u16> {
    let bytes = bytes.get(at..at + 2)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn long(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn broken() -> Reason {
    Reason::of(io::Error::new(io::ErrorKind::InvalidData, "the zip archive is broken"))
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// A zip archive of files, each with its name, its Unix mode and its bytes, not compressed.
    pub(crate) fn zip(files: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for (name, mode, bytes) in files {
            let at = u32::try_from(out.len()).unwrap();
            let mut crc = Crc::new();
            crc.update(bytes);
            let size = u32::try_from(bytes.len()).unwrap().to_le_bytes();
            let length = u16::try_from(name.len()).unwrap().to_le_bytes();
            let mut common = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            common.extend(crc.sum().to_le_bytes());
            common.extend(size);
            common.extend(size);
            common.extend(length);
            common.extend([0, 0]);
            out.extend(LOCAL.to_le_bytes());
            out.extend(&common);
            out.extend(name.as_bytes());
            out.extend(*bytes);
            list.extend(ENTRY.to_le_bytes());
            list.extend([20, 3]);
            list.extend(&common);
            list.extend([0; 6]);
            list.extend((mode << 16).to_le_bytes());
            list.extend(at.to_le_bytes());
            list.extend(name.as_bytes());
        }
        let count = u16::try_from(files.len()).unwrap().to_le_bytes();
        let (start, size) = (u32::try_from(out.len()).unwrap(), u32::try_from(list.len()).unwrap());
        out.extend(&list);
        out.extend(END.to_le_bytes());
        out.extend([0; 4]);
        out.extend(count);
        out.extend(count);
        out.extend(size.to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0; 2]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::zip;
    use super::*;

    const LIMITS: Limits = Limits {
        bytes: 1000,
        entries: 10,
    };

    fn unpacked(name: &str, bytes: &[u8]) -> (ide_core::testing::Scratch, Result<(), Reason>) {
        let dir = ide_core::testing::scratch(name);
        fs::write(dir.join("a.zip"), bytes).unwrap();
        fs::create_dir(dir.join("out")).unwrap();
        let done = unpack(&dir.join("a.zip"), &dir.join("out"), LIMITS, &Cancel::new());
        (dir, done)
    }

    #[test]
    fn files_folders_and_links_are_unpacked() {
        let archive = zip(&[
            ("bin/", 0o040_755, b""),
            ("bin/tool", 0o100_755, b"run"),
            ("notes", 0o100_644, b"text"),
            ("link", 0o120_777, b"bin/tool"),
        ]);
        let (dir, done) = unpacked("zip", &archive);
        done.unwrap();
        assert_eq!(fs::read(dir.join("out/link")).unwrap(), b"run");
        assert!(ide_process::tool::is_executable(&dir.join("out/bin/tool")));
        assert!(!ide_process::tool::is_executable(&dir.join("out/notes")));
    }

    #[test]
    fn harmful_and_broken_archives_are_refused() {
        let big = vec![0; 1001];
        let mut wrong = zip(&[("a", 0o100_644, b"text")]);
        wrong[31] ^= 1;
        for (why, archive) in [
            ("up", zip(&[("../a", 0o100_644, b"x")])),
            ("absolute", zip(&[("/tmp/a", 0o100_644, b"x")])),
            ("link", zip(&[("a", 0o120_777, b"../b")])),
            ("late dots", zip(&[("a/b", 0o120_777, b"c/../../../d")])),
            ("absolute link", zip(&[("a", 0o120_777, b"/etc")])),
            (
                "through a link",
                zip(&[("a", 0o120_777, b"b"), ("a", 0o100_644, b"x"), ("a/c", 0o100_644, b"x")]),
            ),
            ("large", zip(&[("a", 0o100_644, &big)])),
            ("checksum", wrong),
            ("nothing", b"nothing".to_vec()),
            ("empty", Vec::new()),
        ] {
            let (dir, done) = unpacked("zip-bad", &archive);
            assert!(done.is_err(), "{why}");
            assert!(!dir.join("a").exists() && !dir.join("b").exists(), "{why}");
        }
    }
}
