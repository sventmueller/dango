//! The frames of the main thread while it hangs, read from another thread: the main thread is suspended for the few
//! microseconds it takes to walk its frame pointers, which arm64 macOS code always keeps, and resumed at once.

/// How many frames a sample holds at most.
const DEPTH: usize = 64;

/// The main thread as another thread samples it: its Mach port and the bounds of its stack.
#[derive(Debug, Clone, Copy)]
pub struct MainThread {
    #[cfg_attr(
        not(all(target_vendor = "apple", target_arch = "aarch64")),
        expect(dead_code, reason = "only arm64 macOS is sampled")
    )]
    port: u32,
    low: usize,
    high: usize,
}

/// `thread_get_state`'s flavor for the registers of an arm64 thread.
#[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
const ARM_THREAD_STATE64: i32 = 6;

/// `arm_thread_state64_t`.
#[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
#[repr(C)]
#[derive(Default)]
struct ThreadState {
    x: [u64; 29],
    fp: u64,
    lr: u64,
    sp: u64,
    pc: u64,
    cpsr: u32,
    flags: u32,
}

#[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
unsafe extern "C" {
    fn thread_suspend(thread: libc::mach_port_t) -> libc::kern_return_t;
    fn thread_resume(thread: libc::mach_port_t) -> libc::kern_return_t;
    fn thread_get_state(
        thread: libc::mach_port_t,
        flavor: i32,
        state: *mut u32,
        count: *mut u32,
    ) -> libc::kern_return_t;
}

impl MainThread {
    /// The calling thread, which is the main thread, as the watchdog samples it; `None` where it cannot be sampled.
    #[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
    pub fn current() -> Option<MainThread> {
        // SAFETY: Asks about the calling thread, whose port and stack stay as long as the process.
        let (main, port, top, size) = unsafe {
            let me = libc::pthread_self();
            (
                libc::pthread_main_np() == 1,
                libc::pthread_mach_thread_np(me),
                libc::pthread_get_stackaddr_np(me) as usize,
                libc::pthread_get_stacksize_np(me),
            )
        };
        main.then_some(MainThread {
            port,
            low: top.checked_sub(size)?,
            high: top,
        })
    }

    #[cfg(not(all(target_vendor = "apple", target_arch = "aarch64")))]
    pub fn current() -> Option<MainThread> {
        None
    }

    /// The return addresses on the main thread's stack now, innermost first; empty if it could not be read. Nothing
    /// allocates while the thread is suspended, as it may hold the allocator's lock.
    #[cfg(all(target_vendor = "apple", target_arch = "aarch64"))]
    pub fn sample(&self) -> Vec<usize> {
        let mut frames = [0usize; DEPTH];
        let mut found = 0;
        let mut state = ThreadState::default();
        let mut count = u32::try_from(size_of::<ThreadState>() / 4).unwrap_or(0);
        // SAFETY: The main thread's port is valid for the life of the process; it is resumed below on every path.
        if unsafe { thread_suspend(self.port) } != 0 {
            return Vec::new();
        }
        // SAFETY: `state` holds `count` 32-bit words of the flavor's layout.
        let got = unsafe { thread_get_state(self.port, ARM_THREAD_STATE64, (&raw mut state).cast(), &raw mut count) };
        if got == 0 {
            frames[0] = usize::try_from(state.pc).unwrap_or(0);
            found = 1;
            let mut fp = usize::try_from(state.fp).unwrap_or(0);
            while found < DEPTH && fp >= self.low && fp + 16 <= self.high && fp.is_multiple_of(8) {
                // SAFETY: `fp` lies within the suspended main thread's stack, where a frame record holds the previous
                // frame pointer and the return address.
                let (next, back) = unsafe { (*(fp as *const usize), *((fp + 8) as *const usize)) };
                if back == 0 {
                    break;
                }
                frames[found] = back;
                found += 1;
                if next <= fp {
                    break;
                }
                fp = next;
            }
        }
        // SAFETY: Resumes the thread suspended above.
        unsafe { thread_resume(self.port) };
        frames[..found].to_vec()
    }

    #[cfg(not(all(target_vendor = "apple", target_arch = "aarch64")))]
    pub fn sample(&self) -> Vec<usize> {
        let _ = (self.low, self.high, DEPTH);
        Vec::new()
    }
}

/// `address` as a crash report names a frame: its image, the offset in it and the symbol where the image has one;
/// a build without symbols still gives image and offset, which its dSYM resolves.
pub fn describe(address: usize) -> String {
    // SAFETY: `Dl_info` is plain data that `dladdr` fills.
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    // SAFETY: `dladdr` only reads the loader's tables for the address.
    if unsafe { libc::dladdr(address as *const libc::c_void, &raw mut info) } == 0 || info.dli_fname.is_null() {
        return format!("{address:#x}");
    }
    // SAFETY: `dladdr` set the image's path to a string of the loader's.
    let path = unsafe { std::ffi::CStr::from_ptr(info.dli_fname) }.to_string_lossy();
    let image = path.rsplit('/').next().unwrap_or_default();
    let offset = address.saturating_sub(info.dli_fbase as usize);
    if info.dli_sname.is_null() {
        return format!("{image}+{offset:#x}");
    }
    // SAFETY: `dladdr` set the name to a string of the image's symbol table.
    let symbol = unsafe { std::ffi::CStr::from_ptr(info.dli_sname) }.to_string_lossy();
    format!("{image}+{offset:#x} {symbol}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_names_its_image_and_offset() {
        let here = describe as *const () as usize;
        let named = describe(here);
        // A statically linked Linux program has no loader to ask, so the address stands alone.
        if cfg!(target_env = "musl") {
            assert!(named.contains("+0x") || named == format!("{here:#x}"), "{named}");
        } else {
            assert!(named.contains("+0x"), "{named}");
        }
    }

    #[test]
    fn only_the_main_thread_is_sampled() {
        let other = std::thread::spawn(MainThread::current).join().unwrap();
        assert!(other.is_none());
    }
}
