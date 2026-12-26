//! What a click on the Dock icon does while no window shows.

/// An open window of the app.
pub struct Open<W> {
    pub window: W,
    pub minimised: bool,
    /// Grows with every window that takes the keyboard.
    pub used: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reopen<W> {
    /// This window comes back out of the Dock.
    BringBack(W),
    /// The windows are there already, such as those of a hidden app, which macOS shows itself.
    Leave,
    OpenNew,
}

/// The answer to a click on the Dock icon with the windows `open`: the minimised one used last comes back.
#[must_use]
pub fn reopen<W>(open: Vec<Open<W>>) -> Reopen<W> {
    if open.iter().any(|open| !open.minimised) {
        return Reopen::Leave;
    }
    open.into_iter()
        .max_by_key(|open| open.used)
        .map_or(Reopen::OpenNew, |last| Reopen::BringBack(last.window))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(window: u8, minimised: bool, used: u64) -> Open<u8> {
        Open {
            window,
            minimised,
            used,
        }
    }

    #[test]
    fn the_minimised_window_used_last_comes_back() {
        let open = vec![window(1, true, 4), window(2, true, 9), window(3, true, 0)];
        assert_eq!(reopen(open), Reopen::BringBack(2));
    }

    #[test]
    fn a_new_window_opens_only_without_any() {
        assert_eq!(reopen::<u8>(Vec::new()), Reopen::OpenNew);
        assert_eq!(reopen(vec![window(1, false, 1)]), Reopen::Leave);
    }

    #[test]
    fn a_minimised_window_stays_while_another_is_there() {
        assert_eq!(reopen(vec![window(1, true, 9), window(2, false, 1)]), Reopen::Leave);
    }
}
