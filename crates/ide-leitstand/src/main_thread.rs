//! The thread the runtime lives on and what only that thread may reach: on macOS AppKit's main thread with objc2's
//! token and dispatch2's binding; elsewhere, as in the Linux server, the one thread `ide_core::main_thread` runs its
//! jobs on, with a token and a binding of the same shape. A host creates, binds and drives the [`crate::Leitstand`]
//! only from jobs of `ide_core::main_thread::main_soon`.

#[cfg(target_vendor = "apple")]
pub use dispatch2::MainThreadBound as MainBound;
#[cfg(target_vendor = "apple")]
pub use objc2::MainThreadMarker as MainThread;
#[cfg(not(target_vendor = "apple"))]
pub use stand_in::{MainBound, MainThread};

#[cfg(not(target_vendor = "apple"))]
mod stand_in {
    use std::marker::PhantomData;
    use std::mem::ManuallyDrop;

    /// The name `ide_core::main_thread` gives the one thread of its lane outside macOS.
    const MAIN_LANE: &str = "ide-main";

    /// Proof that the caller runs on the stand-in main thread; it cannot leave that thread.
    #[derive(Debug, Clone, Copy)]
    pub struct MainThread(PhantomData<*mut ()>);

    impl MainThread {
        /// The token, when the calling thread is the stand-in main thread.
        pub fn new() -> Option<MainThread> {
            (std::thread::current().name() == Some(MAIN_LANE)).then_some(MainThread(PhantomData))
        }
    }

    /// A value that may travel to any thread but is only reached, and only dropped, on the stand-in main thread; one
    /// dropped elsewhere is left alone.
    pub struct MainBound<T>(ManuallyDrop<T>);

    // SAFETY: The value is reached only through `get`, which takes the token only the stand-in main thread holds, and
    // dropped only there, so it never is used on two threads.
    unsafe impl<T> Send for MainBound<T> {}

    // SAFETY: As for `Send`: a shared reference reaches the value only on the stand-in main thread.
    unsafe impl<T> Sync for MainBound<T> {}

    impl<T> MainBound<T> {
        /// Binds `value` to the stand-in main thread.
        pub fn new(value: T, _: MainThread) -> MainBound<T> {
            MainBound(ManuallyDrop::new(value))
        }

        /// The value.
        pub fn get(&self, _: MainThread) -> &T {
            &self.0
        }
    }

    impl<T> Drop for MainBound<T> {
        fn drop(&mut self) {
            if MainThread::new().is_some() {
                // SAFETY: Dropped once, here, on the thread the value belongs to.
                unsafe { ManuallyDrop::drop(&mut self.0) };
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use std::rc::Rc;
        use std::sync::mpsc;

        use super::*;

        #[test]
        fn only_the_stand_in_main_thread_reaches_a_bound_value() {
            assert!(MainThread::new().is_none());
            let (tx, rx) = mpsc::channel();
            ide_core::main_thread::main_soon(move || {
                let Some(mtm) = MainThread::new() else {
                    return;
                };
                let bound = MainBound::new(Rc::new(7), mtm);
                let _ = tx.send((**bound.get(mtm), bound));
            });
            let (value, bound) = rx.recv().unwrap();
            assert_eq!(value, 7);
            drop(bound);
        }
    }
}
