//! The names a Mac may take for `.git`, which the copy never holds.

/// Whether a volume may take `name` for `.git`, where git would read a configuration that names programs: git's own rules
/// for HFS+, which leaves out some invisible characters, and for NTFS with its short name, streams and trailing dots.
pub(crate) fn is_git_name(name: &str) -> bool {
    let seen: String = name
        .chars()
        .filter(
            |c| !matches!(c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}'),
        )
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let first = seen.split(['\\', ':']).next().unwrap_or_default();
    matches!(first.trim_end_matches([' ', '.']), ".git" | "git~1")
}
