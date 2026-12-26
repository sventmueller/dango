//! Autorelease pools for threads the app starts itself: macOS gives them none, so what its frameworks autorelease there
//! would stay until the thread ends, which a thread that serves for as long as the app runs never does.

/// Runs `f` and then frees what the system's frameworks autoreleased meanwhile, for one turn of a thread's loop.
#[cfg(target_vendor = "apple")]
pub fn draining<R>(f: impl FnOnce() -> R) -> R {
    objc2::rc::autoreleasepool(|_| f())
}

/// Runs `f`; this system has no autorelease pools.
#[cfg(not(target_vendor = "apple"))]
pub fn draining<R>(f: impl FnOnce() -> R) -> R {
    f()
}

#[cfg(all(test, target_vendor = "apple"))]
pub(crate) mod tests {
    use std::sync::mpsc::{Sender, channel};
    use std::time::Duration;

    use objc2::rc::Retained;
    use objc2::{AnyThread, define_class, msg_send};
    use objc2_foundation::NSObject;

    struct TellsOnDrop(Sender<()>);

    impl Drop for TellsOnDrop {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements and `Autoreleased` does not implement Drop.
        #[unsafe(super(NSObject))]
        #[name = "IDEPoolTestObject"]
        #[ivars = TellsOnDrop]
        struct Autoreleased;
    );

    /// Leaves an object to the calling thread's autorelease pool that tells `freed` once it goes.
    pub(crate) fn autorelease(freed: Sender<()>) {
        let object = Autoreleased::alloc().set_ivars(TellsOnDrop(freed));
        // SAFETY: NSObject's designated initializer, on an allocation that `set_ivars` filled.
        let object: Retained<Autoreleased> = unsafe { msg_send![super(object), init] };
        let _ = Retained::autorelease_ptr(object);
    }

    #[test]
    fn a_thread_that_lives_on_frees_what_a_turn_autoreleased() {
        let (freed, heard) = channel();
        let (end, ended) = channel::<()>();
        let thread = std::thread::spawn(move || {
            super::draining(|| autorelease(freed));
            let _ = ended.recv();
        });
        assert_eq!(heard.recv_timeout(Duration::from_secs(5)), Ok(()));
        drop(end);
        thread.join().expect("the thread ends");
    }
}
