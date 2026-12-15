//! What a row does once the pointer's wait on it is over, decided without AppKit.

/// What follows the end of a wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Waited {
    /// The pointer left the row.
    Nothing,
    /// The list scrolled or a mouse button is down, so the wait begins again.
    Again,
    /// The pointer rested on a list that stood still.
    Rested,
}

/// What follows a wait after which the pointer is still on the row or not, the list moved or not and a mouse button
/// is held or not.
pub(crate) fn waited(under_pointer: bool, scrolled: bool, pressed: bool) -> Waited {
    if !under_pointer {
        Waited::Nothing
    } else if scrolled || pressed {
        Waited::Again
    } else {
        Waited::Rested
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pointer_that_left_ends_the_wait_whatever_else_happened() {
        assert_eq!(waited(false, false, false), Waited::Nothing);
        assert_eq!(waited(false, true, true), Waited::Nothing);
    }

    #[test]
    fn scrolling_or_a_held_button_starts_the_wait_again() {
        assert_eq!(waited(true, true, false), Waited::Again);
        assert_eq!(waited(true, false, true), Waited::Again);
    }

    #[test]
    fn a_pointer_resting_on_a_still_list_reads_the_row() {
        assert_eq!(waited(true, false, false), Waited::Rested);
    }
}
