//! A graphics load that hangs, as on a network volume that stopped answering (E27): the screen stays free for the
//! owner, keys still reach the program, the output after the load goes on once it is given up, and the next read
//! fails at once instead of waiting again. In a file of its own, as what stalled is refused for the whole process.

#![allow(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

#[allow(
    dead_code,
    reason = "the harness is shared with the session tests, which use the rest of it"
)]
mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Harness, command, temporary};
use term_session::graphics::{Loader, Medium, Pixels};

/// A loader whose reads hang until the test lets them go.
struct Stalled {
    reads: AtomicUsize,
    gate: Mutex<Receiver<()>>,
}

impl Loader for Stalled {
    fn read(&self, _medium: Medium, _name: &str, _offset: u64, _size: u64) -> Option<Vec<u8>> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let _ = self.gate.lock().unwrap().recv();
        None
    }

    fn decode(&self, _bytes: &[u8]) -> Option<Pixels> {
        None
    }

    fn deadline(&self) -> Duration {
        Duration::from_secs(2)
    }
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(TABLE[usize::try_from(n >> (18 - 6 * i) & 63).unwrap()]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[test]
fn a_hanging_read_keeps_the_screen_free_ends_at_its_deadline_and_the_next_one_fails_at_once() {
    let dir = temporary("stalled-load");
    let send = |id: u32, then: &str| {
        format!(
            r"printf '\033_Ga=T,t=f,f=32,s=1,v=1,i={id};{}\033\\{then}\n'",
            base64(b"/Volumes/gone/image.rgba")
        )
    };
    let script = format!("read go; {}; read go; {}; read go", send(7, "after"), send(8, "second"));
    let mut harness = Harness::start(command("/bin/sh", &["-c", &script], &dir), &dir);
    let (release, gate) = channel();
    let loader = Arc::new(Stalled {
        reads: AtomicUsize::new(0),
        gate: Mutex::new(gate),
    });
    harness
        .session
        .set_graphics_loader(Arc::clone(&loader) as Arc<dyn Loader>);
    harness.session.write("go\n");
    assert!(
        harness.wait_until(|_| loader.reads.load(Ordering::SeqCst) == 1),
        "the read began"
    );
    let started = Instant::now();

    let session = &harness.session;
    let (asked, answered) = (Instant::now(), session.visible_text());
    assert!(
        asked.elapsed() < Duration::from_millis(500),
        "the screen waited for the read"
    );
    assert!(
        !answered.concat().contains("after"),
        "the output after the image waits for it"
    );
    assert!(session.key(&term_session::Key::text('k')), "keys still go out");

    assert!(
        harness.wait_until(|h| h.screen_has("after")),
        "{:?}",
        harness.session.visible_text()
    );
    let waited = started.elapsed();
    assert!(waited >= Duration::from_millis(1500), "given up after {waited:?}");

    let sent = Instant::now();
    harness.session.write("go\n");
    assert!(
        harness.wait_until(|h| h.screen_has("second")),
        "{:?}",
        harness.session.visible_text()
    );
    assert!(
        sent.elapsed() < Duration::from_millis(1500),
        "a read after one stalled fails at once, not after {:?}",
        sent.elapsed()
    );
    assert_eq!(
        loader.reads.load(Ordering::SeqCst),
        1,
        "the stalled kind of read is not tried again"
    );
    drop(release);
}
