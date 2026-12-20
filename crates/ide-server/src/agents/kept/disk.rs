//! The files of the kept prompts: one per prompt, named by its order and place, with its images beside it. What a
//! damaged one held is told as unclear where its name says it belongs, as the server answered for it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_session::Prompt;
use ide_thread::Attachment;

use super::{Head, Waiting, weight};

/// What separates the parts of a file's name; none of the ids has it.
const BETWEEN: char = '~';

/// Writes `waiting` as it stands into `dir`; whether the disk holds it so now.
pub(super) fn store(dir: Option<&Path>, waiting: &mut Waiting) -> bool {
    let Some(dir) = dir else {
        waiting.written = true;
        return true;
    };
    match write(dir, waiting) {
        Ok(()) => {
            waiting.written = true;
            waiting.stale = false;
            true
        }
        Err(error) => {
            waiting.stale = true;
            ide_core::diag::report("server", format!("a prompt was not kept: {error}"));
            if !waiting.written {
                let _ = Left::of(waiting).remove(dir);
            }
            false
        }
    }
}

/// [`store`] for `waiting`, which never goes again by itself: where the disk takes no new file, it is written over its
/// old one, as that would send it after a restart. What is cut off there counts as damaged, and so as unclear too.
pub(super) fn store_unclear(dir: Option<&Path>, waiting: &mut Waiting) {
    if store(dir, waiting) || !waiting.head.unclear || !waiting.written {
        return;
    }
    let Some(dir) = dir else { return };
    let written = serde_json::to_vec_pretty(&bare(&waiting.head))
        .map_err(std::io::Error::other)
        .and_then(|bytes| over(&dir.join(&waiting.file), &bytes));
    if let Err(error) = written {
        ide_core::diag::report("server", format!("an unclear prompt was not marked whole: {error}"));
    }
}

/// Writes `bytes` over the file at `path`, which is there.
fn over(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new().write(true).truncate(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// The files of a prompt let go.
pub(super) struct Left {
    file: String,
    order: u64,
    damaged: bool,
    images: bool,
}

impl Left {
    fn of(waiting: &Waiting) -> Left {
        Left {
            file: waiting.file.clone(),
            order: waiting.head.order,
            damaged: waiting.damaged,
            images: waiting.damaged || !waiting.head.prompt.message.attachments.is_empty(),
        }
    }

    /// Removes them, the copy kept of a damaged one as well.
    pub(super) fn remove(&self, dir: &Path) -> std::io::Result<()> {
        let file = dir.join(&self.file);
        if self.damaged {
            ide_core::atomic_write::remove(&ide_core::atomic_write::bad_copy(&file))?;
        }
        ide_core::atomic_write::remove(&file)?;
        if self.images {
            for image in images_of(dir, self.order) {
                ide_core::atomic_write::remove(&image)?;
            }
        }
        Ok(())
    }
}

/// Removes the files of `waiting`, which is let go; what stays behind where the disk does not allow that, emptied
/// where it would go out again after a restart.
pub(super) fn let_go(dir: &Path, waiting: &Waiting) -> Option<Left> {
    let left = Left::of(waiting);
    let error = left.remove(dir).err()?;
    ide_core::diag::report("server", format!("a prompt let go stays on the disk: {error}"));
    let goes_again = waiting.stale || (waiting.head.handed.is_none() && !waiting.head.unclear);
    if goes_again && let Err(error) = over(&dir.join(&waiting.file), b"") {
        ide_core::diag::report("server", format!("nor was it emptied: {error}"));
    }
    Some(left)
}

/// The name of the file of `head`, which tells its tab and thread even where the file is damaged; an id that does not
/// fit a name is left out.
pub(super) fn name_of(head: &Head) -> String {
    let fits = |id: &&str| {
        id.len() <= 80 && !id.is_empty() && (id.chars()).all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    };
    let part = |id: &Option<String>| id.as_deref().filter(fits).unwrap_or_default().to_owned();
    let (tab, thread) = (part(&head.tab), part(&head.thread));
    format!("{}{BETWEEN}{tab}{BETWEEN}{thread}.json", head.order)
}

/// The order, tab and thread the name of `file` tells.
fn named(file: &Path) -> Option<(u64, Option<String>, Option<String>)> {
    let mut parts = file.file_stem()?.to_str()?.split(BETWEEN);
    let order = parts.next()?.parse().ok()?;
    let mut part = || parts.next().filter(|part| !part.is_empty()).map(str::to_owned);
    Some((order, part(), part()))
}

fn image_file(dir: &Path, order: u64, image: usize) -> PathBuf {
    dir.join(format!("{order}-{image}.image"))
}

/// The images the disk holds for the prompt of `order`.
fn images_of(dir: &Path, order: u64) -> Vec<PathBuf> {
    let begins = format!("{order}-");
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter(|file| (file.file_name().to_str()).is_some_and(|name| name.starts_with(&begins)))
        .map(|file| file.path())
        .collect()
}

/// Writes `waiting`, its images first where they are not there yet, so a head on the disk always has them.
fn write(dir: &Path, waiting: &Waiting) -> std::io::Result<()> {
    if !waiting.written {
        for (at, attachment) in waiting.head.prompt.message.attachments.iter().enumerate() {
            if let Attachment::Image { data, .. } = attachment {
                ide_core::atomic_write::write(&image_file(dir, waiting.head.order, at), data)?;
            }
        }
    }
    ide_core::atomic_write::write_json(&dir.join(&waiting.file), &bare(&waiting.head))
}

/// `head` without the bytes of its images, which have files of their own.
fn bare(head: &Head) -> Head {
    let mut bare = head.clone();
    for attachment in &mut bare.prompt.message.attachments {
        if let Attachment::Image { data, .. } = attachment {
            *data = Arc::from(Vec::new());
        }
    }
    bare
}

/// The prompts kept in `dir` in their order, and the highest order a file there has.
pub(super) fn read_all(dir: &Path) -> std::io::Result<(Vec<Waiting>, u64)> {
    let files = ide_core::atomic_write::json_files(dir)?;
    let mut waiting: Vec<Waiting> = files.iter().filter_map(|file| read(dir, file)).collect();
    waiting.sort_by_key(|waiting| waiting.head.order);
    let last = waiting.last().map_or(0, |waiting| waiting.head.order);
    Ok((waiting, last))
}

/// The prompt kept in `file` with its images; one that is damaged or lacks an image counts as unclear.
fn read(dir: &Path, file: &Path) -> Option<Waiting> {
    let head = match ide_core::atomic_write::read_json::<Head>(file) {
        Ok(Some(head)) => Some(head),
        Ok(None) if !file.exists() => return None,
        Ok(None) => {
            ide_core::diag::report("server", format!("a waiting prompt is empty: {}", file.display()));
            None
        }
        Err(error) => {
            ide_core::diag::report("server", format!("a waiting prompt could not be read: {error}"));
            None
        }
    };
    let damaged = head.is_none();
    let mut head = head.or_else(|| unknown(file))?;
    for (at, attachment) in head.prompt.message.attachments.iter_mut().enumerate() {
        if let Attachment::Image { data, .. } = attachment {
            match std::fs::read(image_file(dir, head.order, at)) {
                Ok(bytes) => *data = Arc::from(bytes),
                Err(error) => {
                    ide_core::diag::report("server", format!("an image of a waiting prompt was lost: {error}"));
                    head.unclear = true;
                }
            }
        }
    }
    Some(Waiting {
        bytes: weight(&head.prompt),
        head,
        file: file.file_name()?.to_str()?.to_owned(),
        queued: None,
        asker: None,
        back: None,
        told: None,
        written: true,
        stale: false,
        damaged,
        stray: false,
    })
}

/// What the name of the damaged `file` tells of its prompt; `None` for a file of something else.
fn unknown(file: &Path) -> Option<Head> {
    let (order, tab, thread) = named(file)?;
    Some(Head {
        key: format!("damaged-{order}"),
        order,
        conversation: None,
        tab,
        thread,
        handed: None,
        unclear: true,
        prompt: Prompt::default(),
    })
}
