//! The renderer's shaped runs, kept between frames.

use std::collections::HashMap;

use crate::face::Face;
use crate::shape::ShapedRun;

/// Shaped runs by face and text in two generations: a run found in the older one moves to the newer, and once the
/// newer holds `SHAPED_GENERATION` runs the older goes. What the screens show stays while they show it, and the
/// cache holds at most twice that many runs. A lookup hashes the text instead of copying it.
#[derive(Default)]
pub(crate) struct ShapeCache {
    newer: HashMap<u64, (Face, Box<str>, ShapedRun)>,
    older: HashMap<u64, (Face, Box<str>, ShapedRun)>,
}

const SHAPED_GENERATION: usize = 2048;

impl ShapeCache {
    pub(crate) fn key(face: Face, text: &str) -> u64 {
        use std::hash::{BuildHasher, Hash, Hasher};
        static STATE: std::sync::OnceLock<std::collections::hash_map::RandomState> = std::sync::OnceLock::new();
        let mut hasher = STATE.get_or_init(Default::default).build_hasher();
        face.hash(&mut hasher);
        text.hash(&mut hasher);
        hasher.finish()
    }

    pub(crate) fn find(&mut self, key: u64, face: Face, text: &str) -> Option<ShapedRun> {
        let same = |entry: &(Face, Box<str>, ShapedRun)| entry.0 == face && &*entry.1 == text;
        if let Some(entry) = self.newer.get(&key).filter(|entry| same(entry)) {
            return Some(entry.2.clone());
        }
        let entry = self.older.remove(&key).filter(same)?;
        let found = entry.2.clone();
        self.newer.insert(key, entry);
        Some(found)
    }

    pub(crate) fn keep(&mut self, key: u64, face: Face, text: &str, run: ShapedRun) {
        if self.newer.len() >= SHAPED_GENERATION {
            self.older = std::mem::take(&mut self.newer);
        }
        self.newer.insert(key, (face, text.into(), run));
    }
}
