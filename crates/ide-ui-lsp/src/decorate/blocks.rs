//! Ranges into a document kept in blocks with an offset each (E329): an edit adds its shift to the offsets of the
//! blocks behind it, and only the items of the blocks it reaches into move one by one, so typing at the start of a
//! long file costs the number of blocks, not of diagnostics, tokens or symbols.

use std::ops::Range;

use ide_document::Change;

/// How many items a block holds when it is made.
pub(crate) const BLOCK: usize = 64;

/// Something placed in the document by one or more UTF-16 ranges, which all move with the text.
pub(crate) trait Ranged {
    /// The range that says where it is.
    fn range(&self) -> &Range<usize>;
    /// Calls `f` with each of its ranges.
    fn each_range(&mut self, f: impl FnMut(&mut Range<usize>));
    /// The least start and the greatest end of its ranges.
    fn span(&self) -> (usize, usize) {
        (self.range().start, self.range().end)
    }
}

/// `range` moved by the wrapping offset `by`.
fn moved(range: &Range<usize>, by: usize) -> Range<usize> {
    range.start.wrapping_add(by)..range.end.wrapping_add(by)
}

#[derive(Debug)]
struct Block<T> {
    /// Added, wrapping, to every range stored in the block, so that a deletion moves the block back.
    by: usize,
    items: Vec<T>,
    /// The least start and greatest end of the stored ranges.
    low: usize,
    high: usize,
}

impl<T: Ranged> Block<T> {
    fn new(items: Vec<T>) -> Block<T> {
        let mut block = Block {
            by: 0,
            items,
            low: 0,
            high: 0,
        };
        block.measure();
        block
    }

    fn measure(&mut self) {
        (self.low, self.high) = self.items.iter().fold((usize::MAX, 0), |(low, high), item| {
            let (start, end) = item.span();
            (low.min(start), high.max(end))
        });
    }

    /// Moves the stored ranges by the block's offset, which becomes 0.
    fn settle(&mut self) {
        if self.by == 0 {
            return;
        }
        let by = self.by;
        for item in &mut self.items {
            item.each_range(|range| *range = moved(range, by));
        }
        self.low = self.low.wrapping_add(by);
        self.high = self.high.wrapping_add(by);
        self.by = 0;
    }
}

/// Items ordered as they came, each with its ranges where its text is now.
#[derive(Debug)]
pub(crate) struct Blocks<T> {
    blocks: Vec<Block<T>>,
    /// How many items the edits so far moved or looked at one by one.
    #[cfg(test)]
    touched: usize,
}

impl<T> Default for Blocks<T> {
    fn default() -> Blocks<T> {
        Blocks {
            blocks: Vec::new(),
            #[cfg(test)]
            touched: 0,
        }
    }
}

impl<T: Ranged> From<Vec<T>> for Blocks<T> {
    fn from(items: Vec<T>) -> Blocks<T> {
        let mut blocks = Vec::with_capacity(items.len().div_ceil(BLOCK));
        let mut items = items.into_iter().peekable();
        while items.peek().is_some() {
            blocks.push(Block::new(items.by_ref().take(BLOCK).collect()));
        }
        Blocks {
            blocks,
            #[cfg(test)]
            touched: 0,
        }
    }
}

/// An item of [`Blocks`] with the offset of its block: the ranges of `item` itself are off by it, so read them through
/// [`Placed::range`] and [`Placed::at`].
pub(crate) struct Placed<'a, T> {
    by: usize,
    pub(crate) item: &'a T,
}

impl<T: Ranged> Placed<'_, T> {
    /// Where the item is.
    pub(crate) fn range(&self) -> Range<usize> {
        self.at(self.item.range())
    }

    /// Where `range`, one of the item's, is.
    pub(crate) fn at(&self, range: &Range<usize>) -> Range<usize> {
        moved(range, self.by)
    }

    /// A copy of the item with its ranges where they are.
    pub(crate) fn resolved(&self) -> T
    where
        T: Clone,
    {
        let mut item = self.item.clone();
        item.each_range(|range| *range = moved(range, self.by));
        item
    }
}

impl<T: Ranged> Blocks<T> {
    pub(crate) fn len(&self) -> usize {
        self.blocks.iter().map(|b| b.items.len()).sum()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = Placed<'_, T>> {
        self.blocks
            .iter()
            .flat_map(|block| block.items.iter().map(move |item| Placed { by: block.by, item }))
    }

    /// The items with their ranges where they are, in order.
    pub(crate) fn into_vec(self) -> Vec<T> {
        let mut items = Vec::with_capacity(self.len());
        for mut block in self.blocks {
            block.settle();
            items.append(&mut block.items);
        }
        items
    }

    /// Copies of the items of the blocks that reach `range` or touch it, with their ranges where they are; for items
    /// ordered by place and apart from each other, a stretch of them that holds all that reach into `range`.
    pub(crate) fn near(&self, range: &Range<usize>) -> Vec<T>
    where
        T: Clone,
    {
        self.blocks
            .iter()
            .filter(|b| b.low.wrapping_add(b.by) <= range.end && b.high.wrapping_add(b.by) >= range.start)
            .flat_map(|block| block.items.iter().map(move |item| Placed { by: block.by, item }))
            .map(|placed| placed.resolved())
            .collect()
    }

    /// Follows `change`: blocks wholly before it stay, blocks wholly behind it move by their offset, and the items of
    /// the others go one by one through `each`, which moves the item with the change and says whether it stays.
    /// `each` must leave an item ending at or before the change alone and move one starting behind it by the change's
    /// shift, as [`Change::carry`] does, so that the blocks it does not see come out the same.
    pub(crate) fn shift(&mut self, change: &Change, mut each: impl FnMut(&mut T) -> bool) {
        let old = &change.utf16;
        let by = change.text_utf16.wrapping_sub(old.end - old.start);
        // `Change::carry` leaves an empty range where text is inserted, so only a block starting after it moves whole.
        let behind = old.end.max(old.start + 1);
        for block in &mut self.blocks {
            if block.high.wrapping_add(block.by) <= old.start {
                continue;
            }
            if block.low.wrapping_add(block.by) >= behind {
                block.by = block.by.wrapping_add(by);
                continue;
            }
            #[cfg(test)]
            {
                self.touched += block.items.len();
            }
            block.settle();
            block.items.retain_mut(&mut each);
            block.measure();
        }
        self.blocks.retain(|block| !block.items.is_empty());
    }

    #[cfg(test)]
    pub(crate) fn touched(&self) -> usize {
        self.touched
    }

    #[cfg(test)]
    pub(crate) fn block_count(&self) -> usize {
        self.blocks.len()
    }
}

#[cfg(test)]
pub(crate) mod generated;
