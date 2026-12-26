//! What the terminal command hands over as a file (E565): a folder for each call below one that only the user can write
//! into, with the request the app reads. Everything here waits for the disk.

use std::ffi::OsStr;
use std::fmt;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ide_core::lane::{DISK, InOrder};

use super::{ANSWER, Reply};

/// The name of a request in its call's folder.
const REQUEST: &str = "request";
/// The name of the folder the calls are in.
pub const FOLDER: &str = "commands";
/// The form of a request, its first field.
const FORM: &[u8] = b"1";
/// More than a command line holds.
const LONGEST: u64 = 4 << 20;
/// How long a call that was never cleared away stays.
const KEPT: Duration = Duration::from_hours(24);

/// What a call of the command asks for.
#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub reply: Reply,
    /// Whether the command waits until the tabs are closed.
    pub waits: bool,
    /// The folder the command was called in.
    pub from: PathBuf,
    pub wanted: Wanted,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Wanted {
    /// Files to open.
    Files(Vec<PathBuf>),
    /// Two files to compare, the old one first.
    Comparison([PathBuf; 2]),
}

/// Why a request says nothing the app can do.
#[derive(Debug)]
enum Unusable {
    Unread(io::Error),
    TooLong,
    OtherForm,
    Incomplete,
}

impl fmt::Display for Unusable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unusable::Unread(error) => write!(f, "the request cannot be read: {error}"),
            Unusable::TooLong => f.write_str("the request is too long"),
            Unusable::OtherForm => f.write_str("the command is of another version, call it again"),
            Unusable::Incomplete => f.write_str("the request is incomplete"),
        }
    }
}

impl std::error::Error for Unusable {}

/// The folder of the call whose request is `path`, judged by its names alone.
fn call_of(path: &Path) -> Option<&Path> {
    let call = path.parent().filter(|_| path.ends_with(REQUEST))?;
    call.parent()?.ends_with(FOLDER).then_some(call)
}

/// The folder of the call whose request is `path`, if it stands right below `folder` and no link leads elsewhere.
fn call_within(path: &Path, folder: &Path) -> Option<PathBuf> {
    let call = call_of(path)?.canonicalize().ok()?;
    (call.parent()? == folder.canonicalize().ok()?).then_some(call)
}

/// Reads the call `path` stands for and tells the command that the app took it: `None` when `path` is no request below
/// `folder`, `Some(None)` when it cannot be carried out, which the command heard.
pub fn read(path: &Path, folder: &Path) -> Option<Option<Request>> {
    let call = call_within(path, folder)?;
    let reply = Reply::to(&call);
    reply.take();
    match parsed(&call.join(REQUEST), &reply) {
        Ok(request) => Some(Some(request)),
        Err(why) => {
            reply.end(1, &why.to_string());
            Some(None)
        }
    }
}

fn parsed(path: &Path, reply: &Reply) -> Result<Request, Unusable> {
    let meta = std::fs::symlink_metadata(path).map_err(Unusable::Unread)?;
    if !meta.is_file() {
        return Err(Unusable::Unread(io::ErrorKind::Unsupported.into()));
    }
    if meta.len() > LONGEST {
        return Err(Unusable::TooLong);
    }
    let bytes = std::fs::read(path).map_err(Unusable::Unread)?;
    let mut fields = bytes
        .strip_suffix(b"\0")
        .ok_or(Unusable::Incomplete)?
        .split(|byte| *byte == 0);
    if fields.next() != Some(FORM) {
        return Err(Unusable::OtherForm);
    }
    let mut next = || fields.next().ok_or(Unusable::Incomplete);
    let (waits, compares, from) = (next()? == b"wait", next()? == b"diff", path_of(next()?));
    let files: Vec<PathBuf> = fields.map(path_of).collect();
    let wanted = if compares {
        Wanted::Comparison(files.try_into().map_err(|_| Unusable::Incomplete)?)
    } else if files.is_empty() {
        return Err(Unusable::Incomplete);
    } else {
        Wanted::Files(files)
    };
    Ok(Request {
        reply: reply.clone(),
        waits,
        from,
        wanted,
    })
}

fn path_of(bytes: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(bytes))
}

/// Tells the calls below `folder` among `paths` that the app is quitting and takes none.
pub fn refuse(mut paths: Vec<PathBuf>, folder: PathBuf) {
    paths.retain(|path| call_of(path).is_some());
    InOrder::new(&DISK).run(move || {
        for call in paths.iter().filter_map(|path| call_within(path, &folder)) {
            Reply::to(&call).write_end(1, "the app is quitting, call it again");
        }
    });
}

/// Removes from `folder` what calls left behind whose command was killed; an error where `folder` is a link, below
/// which lies what no call left.
pub fn clear_old(folder: &Path) -> io::Result<()> {
    let root = match std::fs::symlink_metadata(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        root => root?,
    };
    if !root.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let now = SystemTime::now();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        let age = now.duration_since(meta.modified()?).unwrap_or_default();
        if meta.is_dir() && age > KEPT {
            clear(&entry.path())?;
        }
    }
    Ok(())
}

/// Removes the folder `call`, unless it holds anything but the two files of a call.
fn clear(call: &Path) -> io::Result<()> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(call)? {
        let entry = entry?;
        let name = entry.file_name();
        if !entry.file_type()?.is_file() || (name != REQUEST && name != ANSWER) {
            return Ok(());
        }
        files.push(entry.path());
    }
    files.iter().try_for_each(std::fs::remove_file)?;
    std::fs::remove_dir(call)
}

#[cfg(test)]
mod tests {
    use ide_core::testing::scratch;

    use super::super::tests::answer;
    use super::*;

    fn call(folder: &Path, name: &str, fields: &[&str]) -> PathBuf {
        let call = folder.join(name);
        std::fs::create_dir_all(&call).unwrap();
        let request = call.join(REQUEST);
        let text: String = fields.iter().map(|field| format!("{field}\0")).collect();
        std::fs::write(&request, text).unwrap();
        request
    }

    #[test]
    fn a_request_names_its_files_the_folder_of_the_call_and_whether_it_waits() {
        let dir = scratch("request-read");
        let ours = dir.join(FOLDER);
        let path = call(&ours, "one", &["1", "wait", "", "/work dir", "/a\nb", "/c"]);
        let request = read(&path, &ours).unwrap().unwrap();
        assert_eq!((request.waits, request.from), (true, PathBuf::from("/work dir")));
        assert_eq!(request.wanted, Wanted::Files(vec!["/a\nb".into(), "/c".into()]));
        assert_eq!(answer(path.parent().unwrap()).as_deref(), Some(""));
        let path = call(&ours, "two", &["1", "", "diff", "/", "/a", "/b"]);
        let request = read(&path, &ours).unwrap().unwrap();
        assert!(!request.waits);
        assert_eq!(request.wanted, Wanted::Comparison(["/a".into(), "/b".into()]));
    }

    #[test]
    fn a_request_counts_only_in_the_app_s_own_folder() {
        let dir = scratch("request-place");
        let ours = dir.join("data").join(FOLDER);
        let elsewhere = dir.join("Downloads").join(FOLDER);
        let theirs = call(&elsewhere, "one", &["1", "wait", "", "/", "/etc/hosts"]);
        std::fs::create_dir_all(&ours).unwrap();
        assert_eq!(read(&theirs, &ours), None);
        assert_eq!(answer(theirs.parent().unwrap()), None);
        std::os::unix::fs::symlink(elsewhere.join("one"), ours.join("one")).unwrap();
        assert_eq!(read(&ours.join("one/request"), &ours), None);
        assert_eq!(read(&dir.join("notes.txt"), &ours), None);
    }

    #[test]
    fn a_request_nobody_understands_is_answered_as_failed() {
        let dir = scratch("request-form");
        let ours = dir.join(FOLDER);
        for fields in [
            &["2", "wait", "", "/", "/etc/hosts"][..],
            &["1", "wait"],
            &["1", "wait", "", "/"],
            &["1", "", "diff", "/", "/etc/hosts"],
            &[],
        ] {
            let request = call(&ours, "one", fields);
            assert_eq!(read(&request, &ours), Some(None), "{fields:?}");
            let answered = answer(request.parent().unwrap()).unwrap();
            assert!(answered.starts_with(" 1 the "), "{answered}");
        }
    }

    #[test]
    fn a_quitting_app_refuses_calls_and_nothing_else() {
        let dir = scratch("request-quit");
        let ours = dir.join("data").join(FOLDER);
        let request = call(&ours, "one", &["1"]);
        let theirs = call(&dir.join("Downloads").join(FOLDER), "one", &["1"]);
        refuse(vec![request.clone(), theirs.clone(), dir.join("notes.txt")], ours);
        assert!(answer(request.parent().unwrap()).unwrap().starts_with(" 1 "));
        assert_eq!(answer(theirs.parent().unwrap()), None);
    }

    /// Makes the folder of `request` one of the day before.
    fn age(request: &Path) {
        let yesterday = SystemTime::now() - Duration::from_hours(30);
        let folder = std::fs::File::open(request.parent().unwrap()).unwrap();
        folder.set_modified(yesterday).unwrap();
    }

    #[test]
    fn only_old_calls_are_cleared_away() {
        let dir = scratch("request-old");
        let (old, new) = (call(&dir, "old", &["1"]), call(&dir, "new", &["1"]));
        std::fs::write(old.with_file_name(ANSWER), "7\n").unwrap();
        age(&old);
        clear_old(&dir).unwrap();
        assert!(!old.parent().unwrap().exists() && new.exists());
        clear_old(&dir.join("none")).unwrap();
    }

    #[test]
    fn what_no_call_left_is_not_cleared_away() {
        let dir = scratch("request-foreign");
        let theirs = dir.join("theirs");
        let old = call(&theirs, "old", &["1"]);
        age(&old);
        let ours = dir.join(FOLDER);
        std::os::unix::fs::symlink(&theirs, &ours).unwrap();
        assert!(clear_old(&ours).is_err());
        assert!(old.exists(), "a link leads there");
        let (beside, below) = (call(&theirs, "beside", &["1"]), call(&theirs, "below", &["1"]));
        std::fs::write(beside.with_file_name("notes.txt"), "").unwrap();
        std::fs::create_dir(below.with_file_name(ANSWER)).unwrap();
        std::fs::write(theirs.join("loose.txt"), "").unwrap();
        for request in [&beside, &below] {
            age(request);
        }
        clear_old(&theirs).unwrap();
        assert!(!old.exists() && beside.exists() && below.exists());
        assert!(theirs.join("loose.txt").exists());
    }
}
