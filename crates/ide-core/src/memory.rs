//! Handing the pages that no longer hold anything back to macOS. The allocator otherwise keeps them until the system
//! runs short, so what the app freed after a large release, such as its start, a closed tab or a history packed after
//! a flood of output, would stay in its footprint.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[cfg(target_vendor = "apple")]
unsafe extern "C" {
    /// libmalloc: hands the free pages of `zone`, or of every zone when null, back to the system, up to `goal` bytes
    /// or all of them when 0.
    fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
}

/// How long after a large release its pages are handed back, so that what went with it later is gone too.
const SETTLE: Duration = Duration::from_secs(2);

/// Hands the free pages back shortly, once for all calls until then.
pub fn give_back_soon() {
    static PENDING: AtomicBool = AtomicBool::new(false);
    if PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    crate::timer::after(SETTLE, || {
        PENDING.store(false, Ordering::Release);
        give_back_now();
    });
}

/// Hands the free pages back at once, after a release whose size the next reading of the footprint should not hold.
#[cfg(target_vendor = "apple")]
pub fn give_back_now() {
    // SAFETY: A null zone stands for every zone; the call returns only pages that no allocation uses.
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

/// Hands the free pages back at once, after a release whose size the next reading of the footprint should not hold.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn give_back_now() {
    // SAFETY: malloc_trim only releases memory that no allocation uses.
    unsafe { libc::malloc_trim(0) };
}

/// Hands the free pages back at once, which this allocator offers no call for.
#[cfg(not(any(target_vendor = "apple", all(target_os = "linux", target_env = "gnu"))))]
pub fn give_back_now() {}

/// The system allocator, except that blocks of `DIRECT` bytes and more come from the kernel and go back to it when
/// freed: libmalloc keeps freed large blocks in a cache that counts toward the footprint and that
/// `malloc_zone_pressure_relief` does not empty, so reading a 100 MB file would leave its buffers there (E235).
pub struct Allocator;

/// The size from which a block is mapped on its own.
const DIRECT: usize = 32 << 20;

/// The alignment a fresh mapping always has.
const PAGE: usize = 4096;

fn direct(size: usize, align: usize) -> bool {
    size >= DIRECT && align <= PAGE
}

// SAFETY: Each block is freed by the path that allocated it, which its size and alignment decide alike at both ends;
// mapped blocks are page-aligned, zeroed and as long as asked for.
unsafe impl std::alloc::GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        if !direct(layout.size(), layout.align()) {
            // SAFETY: The caller's layout, passed on unchanged.
            return unsafe { std::alloc::System.alloc(layout) };
        }
        // SAFETY: An anonymous private mapping, which touches no existing memory.
        let block = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                layout.size(),
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        if block == libc::MAP_FAILED {
            std::ptr::null_mut()
        } else {
            block.cast()
        }
    }

    unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
        if direct(layout.size(), layout.align()) {
            // SAFETY: The caller's layout; a fresh mapping is zeroed.
            unsafe { self.alloc(layout) }
        } else {
            // SAFETY: The caller's layout, passed on unchanged.
            unsafe { std::alloc::System.alloc_zeroed(layout) }
        }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: std::alloc::Layout) {
        if direct(layout.size(), layout.align()) {
            // SAFETY: `alloc` mapped exactly `layout.size()` bytes at `block` for this layout.
            unsafe { libc::munmap(block.cast(), layout.size()) };
        } else {
            // SAFETY: `System` allocated `block` for this layout.
            unsafe { std::alloc::System.dealloc(block, layout) };
        }
    }

    unsafe fn realloc(&self, block: *mut u8, layout: std::alloc::Layout, size: usize) -> *mut u8 {
        if !direct(layout.size(), layout.align()) && !direct(size, layout.align()) {
            // SAFETY: `System` allocated `block` for `layout`, and stays the allocator of the new size.
            return unsafe { std::alloc::System.realloc(block, layout, size) };
        }
        // SAFETY: The caller guarantees `size` forms a valid layout with the old alignment.
        let grown = unsafe { std::alloc::Layout::from_size_align_unchecked(size, layout.align()) };
        // SAFETY: A layout of non-zero size, as the caller guarantees.
        let moved = unsafe { self.alloc(grown) };
        if !moved.is_null() {
            // SAFETY: Both blocks are live, distinct and at least as long as the bytes copied.
            unsafe { std::ptr::copy_nonoverlapping(block, moved, layout.size().min(size)) };
            // SAFETY: `block` was allocated by this allocator for `layout`.
            unsafe { self.dealloc(block, layout) };
        }
        moved
    }
}

pub mod held;
pub mod pressure;

#[cfg(test)]
mod tests {
    use std::alloc::{GlobalAlloc, Layout};

    use super::{Allocator, DIRECT};

    #[test]
    fn a_block_keeps_its_bytes_across_the_size_where_it_is_mapped_on_its_own() {
        let small = Layout::from_size_align(1024, 8).unwrap();
        // SAFETY: Each block is used within its size and freed once with the layout it has then.
        unsafe {
            let block = Allocator.alloc(small);
            block.write_bytes(7, 1024);
            let grown = Allocator.realloc(block, small, DIRECT + 1);
            assert_eq!(std::slice::from_raw_parts(grown, 1024), &[7; 1024][..]);
            grown.add(DIRECT).write(9);
            let large = Layout::from_size_align(DIRECT + 1, 8).unwrap();
            let shrunk = Allocator.realloc(grown, large, 16);
            assert_eq!(std::slice::from_raw_parts(shrunk, 16), &[7; 16][..]);
            Allocator.dealloc(shrunk, Layout::from_size_align(16, 8).unwrap());
        }
    }

    #[test]
    fn a_large_zeroed_block_is_zeroed() {
        let layout = Layout::from_size_align(DIRECT, 64).unwrap();
        // SAFETY: The block is read within its size and freed once with its layout.
        unsafe {
            let block = Allocator.alloc_zeroed(layout);
            assert!(!block.is_null() && block.align_offset(64) == 0);
            assert!(std::slice::from_raw_parts(block, DIRECT).iter().all(|b| *b == 0));
            Allocator.dealloc(block, layout);
        }
    }
}
