//! Unpacking a tar archive into a new folder with limits on its size, its number of entries and where its entries may
//! point: nothing absolute, no `..` leaving the folder, no hard links, no symbolic link out of the folder, or none at
//! all.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

use ide_base::tar::{BLOCK, Damage, Header, Names};

use crate::Cancel;
use crate::install::InstallError;

/// The most an archive may unpack to.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Bytes of all files together.
    pub bytes: u64,
    pub entries: usize,
}

/// What becomes of the symbolic links of an archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Links {
    /// They are made, as long as they stay in the folder.
    Make,
    /// An archive with one is refused.
    Refuse,
    /// They are left out.
    LeaveOut,
}

/// The longest path or link target an entry may have.
const LONGEST_NAME: usize = 4096;

/// The largest extended header (pax or GNU long name) that is read.
const LONGEST_HEADER: u64 = 64 * 1024;

/// Unpacks the tar stream `archive` into the existing empty folder `into`. Where a folder `top` is given, everything has
/// to lie in it and its name is stripped.
pub fn unpack(
    archive: &mut dyn Read,
    into: &Path,
    top: Option<&str>,
    links: Links,
    limits: Limits,
    cancel: &Cancel,
) -> Result<(), InstallError> {
    let mut state = State {
        into,
        top,
        policy: links,
        limits,
        written: 0,
        headers: 0,
        entries: 0,
        links: Vec::new(),
        names: Names::default(),
    };
    let mut header = [0u8; BLOCK];
    loop {
        if cancel.is_cancelled() {
            return Err(InstallError::Cancelled);
        }
        if !read_block(archive, &mut header)? || header.iter().all(|&b| b == 0) {
            break;
        }
        state.entry(archive, &header)?;
    }
    state.make_links()
}

struct State<'a> {
    into: &'a Path,
    top: Option<&'a str>,
    policy: Links,
    limits: Limits,
    written: u64,
    /// All headers, the extended ones too, so that an endless row of those is no way past the limit on entries.
    headers: usize,
    entries: usize,
    /// Symbolic links, made last so that no file is written through one.
    links: Vec<(PathBuf, PathBuf)>,
    names: Names,
}

impl State<'_> {
    fn entry(&mut self, archive: &mut dyn Read, block: &[u8; BLOCK]) -> Result<(), InstallError> {
        let header = Header::read(block).map_err(|damage| {
            refused(match damage {
                Damage::Checksum => "a header is damaged".into(),
                Damage::Number => "a header holds something else than a number".into(),
            })
        })?;
        self.headers += 1;
        if self.headers > self.limits.entries.saturating_mul(4) {
            return Err(refused(format!("it has more than {} entries", self.limits.entries)));
        }
        if header.is_extension() {
            let data = read_small(archive, header.size)?;
            self.names.extend(&header, &data);
            return Ok(());
        }
        self.entries += 1;
        if self.entries > self.limits.entries {
            return Err(refused(format!("it has more than {} entries", self.limits.entries)));
        }
        let Header {
            name,
            link,
            kind,
            mode,
            size,
        } = self.names.apply(header);
        let Some(relative) = inside(&name, self.top)? else {
            return self.pass_over(archive, size);
        };
        let path = self.into.join(&relative);
        match kind {
            b'0' | 0 | b'7' => self.file(archive, &path, size, mode),
            b'5' => {
                fs::create_dir_all(&path)?;
                self.pass_over(archive, size)
            }
            b'2' => {
                match self.policy {
                    Links::Make => {
                        let target = link_target(&relative, &link)?;
                        self.links.push((relative, target));
                    }
                    Links::Refuse => return Err(refused(format!("{name} is a symbolic link"))),
                    Links::LeaveOut => {}
                }
                self.pass_over(archive, size)
            }
            other => Err(refused(format!("{name} is an entry of kind {}", other as char))),
        }
    }

    /// Counts `size` bytes the archive holds against the limit.
    fn count(&mut self, size: u64) -> Result<(), InstallError> {
        self.written = self.written.saturating_add(size);
        if self.written > self.limits.bytes {
            return Err(refused(format!("it unpacks to more than {} bytes", self.limits.bytes)));
        }
        Ok(())
    }

    /// Passes over the data of an entry that is no file.
    fn pass_over(&mut self, archive: &mut dyn Read, size: u64) -> Result<(), InstallError> {
        self.count(size)?;
        skip(archive, size)
    }

    fn file(&mut self, archive: &mut dyn Read, path: &Path, size: u64, mode: u64) -> Result<(), InstallError> {
        self.count(size)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mode = u32::try_from(mode & 0o755).unwrap_or(0o644);
        let mut file = OpenOptions::new().write(true).create_new(true).mode(mode).open(path)?;
        let mut left = size;
        let mut buffer = vec![0u8; 64 * 1024];
        while left > 0 {
            let want = usize::try_from(left.min(buffer.len() as u64)).unwrap_or(buffer.len());
            archive.read_exact(&mut buffer[..want]).map_err(truncated)?;
            file.write_all(&buffer[..want])?;
            left -= want as u64;
        }
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
        skip_padding(archive, size)
    }

    fn make_links(&self) -> Result<(), InstallError> {
        for (relative, target) in &self.links {
            let mut walked = self.into.to_path_buf();
            for part in relative.parent().into_iter().flat_map(Path::components) {
                walked.push(part);
                if fs::symlink_metadata(&walked).is_ok_and(|m| m.file_type().is_symlink()) {
                    return Err(refused(format!("{} lies behind a link", relative.display())));
                }
            }
            let path = self.into.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            std::os::unix::fs::symlink(target, &path)?;
        }
        Ok(())
    }
}

fn refused(why: String) -> InstallError {
    InstallError::Unusable(format!("the archive is refused: {why}"))
}

fn truncated(error: io::Error) -> InstallError {
    if error.kind() == io::ErrorKind::UnexpectedEof {
        refused("it ends early".into())
    } else {
        InstallError::Io(error)
    }
}

/// Reads one block; `false` at the end of the stream.
fn read_block(archive: &mut dyn Read, block: &mut [u8; BLOCK]) -> Result<bool, InstallError> {
    let mut filled = 0;
    while filled < BLOCK {
        match archive.read(&mut block[filled..]) {
            Ok(0) if filled == 0 => return Ok(false),
            Ok(0) => return Err(refused("it ends inside a header".into())),
            Ok(n) => filled += n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(InstallError::Io(error)),
        }
    }
    Ok(true)
}

fn read_small(archive: &mut dyn Read, size: u64) -> Result<Vec<u8>, InstallError> {
    if size > LONGEST_HEADER {
        return Err(refused(format!("an extended header has {size} bytes")));
    }
    let mut data = vec![0u8; usize::try_from(size).unwrap_or(0)];
    archive.read_exact(&mut data).map_err(truncated)?;
    skip_padding(archive, size)?;
    Ok(data)
}

fn skip(archive: &mut dyn Read, size: u64) -> Result<(), InstallError> {
    let padded = size.div_ceil(BLOCK as u64) * BLOCK as u64;
    let skipped = io::copy(&mut archive.take(padded), &mut io::sink())?;
    if skipped == padded {
        Ok(())
    } else {
        Err(refused("it ends early".into()))
    }
}

fn skip_padding(archive: &mut dyn Read, size: u64) -> Result<(), InstallError> {
    let rest = (BLOCK as u64 - size % BLOCK as u64) % BLOCK as u64;
    let skipped = io::copy(&mut archive.take(rest), &mut io::sink())?;
    if skipped == rest {
        Ok(())
    } else {
        Err(refused("it ends early".into()))
    }
}

/// Where the entry `name` goes below the unpacked folder, without its top folder `top` where there is one; `None` for
/// the top folder itself.
fn inside(name: &str, top: Option<&str>) -> Result<Option<PathBuf>, InstallError> {
    let leaves = || refused(format!("{name} leaves its folder"));
    if name.len() > LONGEST_NAME || name.starts_with('/') {
        return Err(leaves());
    }
    let mut parts = Vec::new();
    for part in Path::new(name).components() {
        match part {
            Component::Normal(part) => parts.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return Err(leaves()),
        }
    }
    let Some(top) = top else {
        return Ok((!parts.is_empty()).then(|| parts.iter().collect()));
    };
    let Some((first, rest)) = parts.split_first() else {
        return Err(leaves());
    };
    if *first != top {
        return Err(refused(format!("{name} lies outside {top}")));
    }
    Ok((!rest.is_empty()).then(|| rest.iter().collect()))
}

/// The target of the link at `relative`: leading `..` only as far up as the unpacked folder, then plain names.
fn link_target(relative: &Path, target: &str) -> Result<PathBuf, InstallError> {
    let escapes = || refused(format!("{} points out of its folder", relative.display()));
    if target.is_empty() || target.len() > LONGEST_NAME || target.starts_with('/') {
        return Err(escapes());
    }
    let depth = relative.components().count() - 1;
    let mut up = 0;
    let mut down = false;
    for part in Path::new(target).components() {
        match part {
            Component::ParentDir if !down => up += 1,
            Component::Normal(_) => down = true,
            Component::CurDir => {}
            _ => return Err(escapes()),
        }
    }
    if up > depth {
        return Err(escapes());
    }
    Ok(PathBuf::from(target))
}

/// Archives for tests, the harmful ones too, which the system's tar refuses to make.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use ide_base::tar::testing;

    pub enum Entry<'a> {
        File(&'a str, &'a [u8], u32),
        Dir(&'a str),
        Link(&'a str, &'a str),
        Hard(&'a str, &'a str),
    }

    /// A tar archive of `entries`, written here since the system's tar refuses to make the harmful ones.
    pub fn tar(entries: &[Entry]) -> Vec<u8> {
        let mut out = Vec::new();
        for entry in entries {
            let (name, data, kind, link, mode) = match entry {
                Entry::File(name, data, mode) => (*name, *data, b'0', "", *mode),
                Entry::Dir(name) => (*name, &[][..], b'5', "", 0o755),
                Entry::Link(name, target) => (*name, &[][..], b'2', *target, 0o777),
                Entry::Hard(name, target) => (*name, &[][..], b'1', *target, 0o644),
            };
            out.extend(testing::entry(name, kind, data, link, mode));
        }
        out.extend(testing::end());
        out
    }
}

#[cfg(test)]
mod tests {
    use ide_base::tar::testing::{entry, header};

    use super::testing::{Entry, tar};
    use super::*;

    const LIMITS: Limits = Limits {
        bytes: 1024,
        entries: 10,
    };

    fn unpacked(entries: &[Entry], limits: Limits) -> (ide_core::testing::Scratch, Result<(), InstallError>) {
        let dir = ide_core::testing::scratch("net-unpack");
        let bytes = tar(entries);
        let result = unpack(
            &mut bytes.as_slice(),
            &dir,
            Some("top"),
            Links::Make,
            limits,
            &Cancel::new(),
        );
        (dir, result)
    }

    fn refused_because(result: Result<(), InstallError>, part: &str) {
        match result {
            Err(InstallError::Unusable(why)) => assert!(why.contains(part), "{why}"),
            other => panic!("expected a refusal for {part}, got {other:?}"),
        }
    }

    #[test]
    fn files_folders_and_links_inside_unpack_without_the_top_folder() {
        let (dir, result) = unpacked(
            &[
                Entry::Dir("top/"),
                Entry::File("top/bin/tool", b"#!/bin/sh\n", 0o755),
                Entry::File("top/lib/main.js", b"//", 0o644),
                Entry::Link("top/bin/main", "../lib/main.js"),
            ],
            LIMITS,
        );
        result.unwrap();
        assert_eq!(fs::read(dir.join("bin/tool")).unwrap(), b"#!/bin/sh\n");
        let mode = fs::metadata(dir.join("bin/tool")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert_eq!(
            fs::read_link(dir.join("bin/main")).unwrap(),
            Path::new("../lib/main.js")
        );
        assert_eq!(fs::read(dir.join("bin/main")).unwrap(), b"//");
    }

    #[test]
    fn an_entry_that_leaves_the_folder_is_refused() {
        for name in ["/etc/passwd", "top/../../evil", "../top/evil", "top/a/../../x"] {
            let (dir, result) = unpacked(&[Entry::File(name, b"x", 0o644)], LIMITS);
            refused_because(result, "leaves its folder");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "{name}");
        }
        let (_, result) = unpacked(&[Entry::File("other/file", b"x", 0o644)], LIMITS);
        refused_because(result, "outside top");
    }

    #[test]
    fn a_link_out_of_the_folder_or_a_hard_link_is_refused() {
        for target in ["/etc/passwd", "../../outside", "../x/../../y", "a/../../.."] {
            let (_, result) = unpacked(&[Entry::Link("top/bin/evil", target)], LIMITS);
            refused_because(result, "points out of its folder");
        }
        let (_, result) = unpacked(&[Entry::Hard("top/bin/evil", "top/bin/other")], LIMITS);
        refused_because(result, "entry of kind 1");
    }

    #[test]
    fn nothing_is_written_through_a_link_of_the_archive() {
        let (dir, result) = unpacked(
            &[
                Entry::Dir("top/real"),
                Entry::Link("top/door", "real"),
                Entry::Link("top/door/inner", "x"),
            ],
            LIMITS,
        );
        refused_because(result, "lies behind a link");
        assert!(!dir.join("real/inner").exists());
    }

    #[test]
    fn an_archive_past_its_limits_is_refused() {
        let big = vec![0u8; 600];
        let (_, result) = unpacked(
            &[Entry::File("top/a", &big, 0o644), Entry::File("top/b", &big, 0o644)],
            LIMITS,
        );
        refused_because(result, "more than 1024 bytes");
        let many: Vec<String> = (0..11).map(|i| format!("top/f{i}")).collect();
        let entries: Vec<Entry> = many.iter().map(|n| Entry::File(n, b"", 0o644)).collect();
        let (_, result) = unpacked(&entries, LIMITS);
        refused_because(result, "more than 10 entries");
    }

    #[test]
    fn a_damaged_or_cut_archive_is_refused() {
        let mut bytes = tar(&[Entry::File("top/a", b"hello", 0o644)]);
        bytes[0] = b'X';
        let dir = ide_core::testing::scratch("net-unpack-damaged");
        let result = unpack(
            &mut bytes.as_slice(),
            &dir,
            Some("top"),
            Links::Make,
            LIMITS,
            &Cancel::new(),
        );
        refused_because(result, "damaged");
        let bytes = tar(&[Entry::File("top/a", &[1; 700], 0o644)]);
        let result = unpack(
            &mut &bytes[..900],
            &dir,
            Some("top"),
            Links::Make,
            LIMITS,
            &Cancel::new(),
        );
        refused_because(result, "ends early");
    }

    #[test]
    fn a_pax_path_names_the_next_entry() {
        let long = format!("top/{}/file", "d".repeat(150));
        let record = format!("path={long}\n");
        let length = record.len() + 4;
        let pax = format!("{length} {record}");
        assert_eq!(pax.len(), length);
        let mut bytes = entry("PaxHeader", b'x', pax.as_bytes(), "", 0o644);
        bytes.extend(tar(&[Entry::File("short", b"long", 0o644)]));
        let dir = ide_core::testing::scratch("net-unpack-pax");
        unpack(
            &mut bytes.as_slice(),
            &dir,
            Some("top"),
            Links::Make,
            LIMITS,
            &Cancel::new(),
        )
        .unwrap();
        assert_eq!(fs::read(dir.join(&long[4..])).unwrap(), b"long");
    }

    #[test]
    fn without_a_top_folder_everything_is_kept_where_it_lies() {
        let dir = ide_core::testing::scratch("net-unpack-no-top");
        let bytes = tar(&[
            Entry::Dir("./"),
            Entry::File("./a.toml", b"a", 0o644),
            Entry::File("b/c.json", b"c", 0o644),
        ]);
        unpack(&mut bytes.as_slice(), &dir, None, Links::Refuse, LIMITS, &Cancel::new()).unwrap();
        assert_eq!(fs::read(dir.join("a.toml")).unwrap(), b"a");
        assert_eq!(fs::read(dir.join("b/c.json")).unwrap(), b"c");
        for name in ["../x", "/x", "b/../../x"] {
            let bytes = tar(&[Entry::File(name, b"x", 0o644)]);
            let result = unpack(&mut bytes.as_slice(), &dir, None, Links::Refuse, LIMITS, &Cancel::new());
            refused_because(result, "leaves its folder");
        }
    }

    #[test]
    fn links_are_refused_or_left_out_as_asked() {
        let bytes = tar(&[Entry::Link("door", "real"), Entry::File("real", b"x", 0o644)]);
        let dir = ide_core::testing::scratch("net-unpack-links");
        let run = |links| unpack(&mut bytes.as_slice(), &dir, None, links, LIMITS, &Cancel::new());
        refused_because(run(Links::Refuse), "symbolic link");
        run(Links::LeaveOut).unwrap();
        assert!(dir.join("real").is_file());
        assert!(fs::symlink_metadata(dir.join("door")).is_err());
    }

    #[test]
    fn an_endless_row_of_extended_headers_is_refused() {
        let mut bytes = Vec::new();
        for _ in 0..100 {
            bytes.extend_from_slice(&header("PaxHeader", 0, b'x', "", 0o644));
        }
        let dir = ide_core::testing::scratch("net-unpack-headers");
        let result = unpack(&mut bytes.as_slice(), &dir, None, Links::Refuse, LIMITS, &Cancel::new());
        refused_because(result, "more than 10 entries");
    }
}
