//! Which of a run's reports changed since the last look.

/// The places in a parser's reports that changed since they were last taken.
#[derive(Debug, Default)]
pub(crate) struct Changes {
    marked: Vec<bool>,
    list: Vec<usize>,
}

impl Changes {
    pub(crate) fn mark(&mut self, index: usize) {
        if self.marked.len() <= index {
            self.marked.resize(index + 1, false);
        }
        if !self.marked[index] {
            self.marked[index] = true;
            self.list.push(index);
        }
    }

    pub(crate) fn take(&mut self) -> Vec<usize> {
        for index in &self.list {
            self.marked[*index] = false;
        }
        let mut list = std::mem::take(&mut self.list);
        list.sort_unstable();
        list
    }
}
