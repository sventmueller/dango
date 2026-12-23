//! How a server's executable is told from another build of the same version.

/// Tells the executable at `path` from another build: its size and when it was written.
pub fn build_stamp(path: &std::path::Path) -> String {
    let Ok(meta) = std::fs::metadata(path) else {
        return String::new();
    };
    let written = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    format!("{}-{written}", meta.len())
}
