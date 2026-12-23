//! The iPhone's own photos of prompts that arrived (E413): kept small with the app's data by their command's id, so
//! the user line that carries that id shows them; at most [`MOST_BYTES`] and [`MOST_AGE`], the oldest going first.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ide_companion::MAX_IMAGES;

/// How large the kept photos may grow together.
#[cfg(target_os = "ios")]
const MOST_BYTES: u64 = 100 * 1024 * 1024;
/// How long a kept photo stays.
#[cfg(target_os = "ios")]
const MOST_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The long side of a kept photo, in pixels.
#[cfg(target_os = "ios")]
const LONGEST: f64 = 512.0;

/// Where the photos are kept.
#[cfg(target_os = "ios")]
pub(crate) fn folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/sent-images"))
}

/// The file of photo `at` of command `command` in `folder`; the id is cut to the characters a file name takes safely.
pub(crate) fn file(folder: &Path, command: &str, at: usize) -> PathBuf {
    let id: String = command
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(80)
        .collect();
    folder.join(format!("{id}-{at}.jpg"))
}

/// The files the photos of command `command` would have, in their order.
pub(crate) fn files(folder: &Path, command: &str) -> Vec<PathBuf> {
    (0..MAX_IMAGES).map(|at| file(folder, command, at)).collect()
}

/// A kept photo: its file, its size and when it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Kept {
    pub(crate) path: PathBuf,
    pub(crate) bytes: u64,
    pub(crate) written: SystemTime,
}

/// The photos of `kept` to remove at `now`: those older than `age`, then the oldest until the rest fit in `most`.
pub(crate) fn over(mut kept: Vec<Kept>, now: SystemTime, (most, age): (u64, Duration)) -> Vec<PathBuf> {
    kept.sort_by_key(|photo| photo.written);
    let mut total: u64 = kept.iter().map(|photo| photo.bytes).sum();
    let mut out = Vec::new();
    for photo in kept {
        let old = now.duration_since(photo.written).is_ok_and(|since| since > age);
        if old || total > most {
            total -= photo.bytes;
            out.push(photo.path);
        }
    }
    out
}

/// Removes the photos beyond the limits.
#[cfg(target_os = "ios")]
pub(crate) fn sweep() {
    let Some(folder) = folder() else { return };
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return;
    };
    let kept = (entries.flatten())
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            Some(Kept {
                path: entry.path(),
                bytes: meta.len(),
                written: meta.modified().ok()?,
            })
        })
        .collect();
    for path in over(kept, SystemTime::now(), (MOST_BYTES, MOST_AGE)) {
        let _ = std::fs::remove_file(path);
    }
}

/// Keeps a small copy of each photo of `arrived`, by command id, and removes the files sent; off the main thread.
#[cfg(target_os = "ios")]
pub(crate) fn keep(arrived: Vec<(String, Vec<PathBuf>)>) {
    if arrived.is_empty() {
        return;
    }
    crate::worker::run("companion-photos", move || {
        let folder = folder().filter(|folder| std::fs::create_dir_all(folder).is_ok());
        for (command, images) in arrived {
            for (at, image) in images.into_iter().enumerate() {
                if let Some(folder) = &folder {
                    let to = file(folder, &command, at);
                    if crate::thread::shrink(&image, &to, LONGEST) {
                        crate::remote::protect(&to);
                    }
                }
                let _ = std::fs::remove_file(image);
            }
        }
        sweep();
    });
}

/// Removes the photos beyond the limits, off the main thread.
#[cfg(target_os = "ios")]
pub(crate) fn sweep_soon() {
    crate::worker::run("companion-photos", sweep);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_is_kept_under_its_commands_id_and_index() {
        let folder = Path::new("/data/sent-images");
        assert_eq!(
            file(folder, "00ab-17f/../x", 2),
            PathBuf::from("/data/sent-images/00ab-17fx-2.jpg"),
            "nothing of the id leaves the folder"
        );
        let all = files(folder, "c1");
        assert_eq!(all.len(), MAX_IMAGES);
        assert_eq!(all[0], PathBuf::from("/data/sent-images/c1-0.jpg"));
    }

    #[test]
    fn the_oldest_photos_go_first_once_they_are_too_old_or_too_many() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let photo = |name: &str, bytes, days: u64| Kept {
            path: PathBuf::from(name),
            bytes,
            written: start + Duration::from_secs(days * 24 * 60 * 60),
        };
        let now = start + Duration::from_secs(40 * 24 * 60 * 60);
        let limits = (100, Duration::from_secs(30 * 24 * 60 * 60));
        let kept = vec![
            photo("new", 40, 39),
            photo("ancient", 1, 5),
            photo("mid", 40, 20),
            photo("older", 40, 15),
        ];
        assert_eq!(
            over(kept, now, limits),
            [PathBuf::from("ancient"), PathBuf::from("older")]
        );
        let fits = vec![photo("a", 50, 39), photo("b", 50, 38)];
        assert!(over(fits, now, limits).is_empty());
    }
}
