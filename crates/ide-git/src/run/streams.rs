//! What a git call keeps of its outputs: standard output whole up to a limit, standard error as a bounded tail.

use ide_process::tail::Tail;

/// Standard output up to a limit, and whether more came; what is kept is the output's start, without gaps.
pub(super) struct Limited {
    pub(super) kept: Vec<u8>,
    limit: usize,
    pub(super) overflow: bool,
}

impl Limited {
    pub(super) fn new(limit: usize) -> Limited {
        Limited {
            kept: Vec::new(),
            limit,
            overflow: false,
        }
    }

    pub(super) fn push(&mut self, bytes: &[u8]) {
        if self.overflow {
            return;
        }
        let room = self.limit.saturating_sub(self.kept.len());
        if bytes.len() > room {
            self.kept.extend_from_slice(&bytes[..room]);
            self.overflow = true;
        } else {
            self.kept.extend_from_slice(bytes);
        }
    }
}

/// Standard error: its tail, and the pieces between line ends or carriage returns for a progress listener.
pub(super) struct Errors {
    pub(super) tail: Tail,
    pending: Vec<u8>,
}

impl Errors {
    pub(super) fn new(limit: usize) -> Errors {
        Errors {
            tail: Tail::new(limit),
            pending: Vec::new(),
        }
    }

    pub(super) fn push<'p>(&mut self, bytes: &[u8], progress: Option<&mut (dyn FnMut(&str) + 'p)>) {
        self.tail.push(bytes);
        let Some(progress) = progress else {
            return;
        };
        for &byte in bytes {
            if byte == b'\n' || byte == b'\r' {
                if !self.pending.is_empty() {
                    progress(&String::from_utf8_lossy(&self.pending));
                    self.pending.clear();
                }
            } else if self.pending.len() < 4096 {
                self.pending.push(byte);
            }
        }
    }

    pub(super) fn finish<'p>(&mut self, progress: Option<&mut (dyn FnMut(&str) + 'p)>) {
        if let Some(progress) = progress
            && !self.pending.is_empty()
        {
            progress(&String::from_utf8_lossy(&self.pending));
            self.pending.clear();
        }
    }
}
