//! What the commit message's text view decides without AppKit.

/// Return and the Return of the number block.
const RETURN_KEYS: [u16; 2] = [36, 76];

/// Whether a key with `key_code`, with or without ⌘, commits.
pub(crate) fn commits(command: bool, key_code: u16) -> bool {
    command && RETURN_KEYS.contains(&key_code)
}

/// Where the corner `corner_width` wide that the text flows around begins in a container `width` wide: at the
/// trailing edge, which is the left one in a right-to-left layout.
pub(crate) fn corner_x(width: f64, corner_width: f64, rtl: bool) -> f64 {
    if rtl { 0.0 } else { (width - corner_width).max(0.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_return_commits_from_either_return_key() {
        assert!(commits(true, 36));
        assert!(commits(true, 76));
        assert!(!commits(false, 36));
        assert!(!commits(true, 48));
    }

    #[test]
    fn the_button_corner_sits_at_the_trailing_edge_and_never_before_the_start() {
        assert!((corner_x(200.0, 20.0, false) - 180.0).abs() < f64::EPSILON);
        assert!(corner_x(200.0, 20.0, true).abs() < f64::EPSILON);
        assert!(corner_x(10.0, 20.0, false).abs() < f64::EPSILON);
    }
}
