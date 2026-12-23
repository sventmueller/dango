//! The notice above a terminal view.

use std::cell::OnceCell;

use crate::banner::Banner;
use crate::pace::Latest;

#[derive(Default)]
pub(crate) struct Notice {
    /// Built the first time a notice shows.
    pub(crate) banner: OnceCell<Banner>,
    pub(crate) shown: Latest,
}

impl Notice {
    pub(crate) fn dismiss(&self) {
        if let Some(banner) = self.banner.get() {
            banner.hide();
        }
    }
}
