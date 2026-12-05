//! The ceiling a terminal on this Mac reaches at most (E26, P6): how fast `cat` gets a large file through a PTY whose
//! master side is only read and thrown away, with the kernel's usual output processing on the slave side. No parsing
//! and no drawing take part, so a terminal's throughput for plain text cannot exceed this rate.
//!
//! `cargo test --release -p ide-terminal --test pty_rate -- --ignored --nocapture`

#![expect(clippy::unwrap_used, reason = "a measurement, which fails loudly")]

use std::io::{Read, Write};
use std::os::fd::{FromRawFd, OwnedFd};
use std::process::{Command, Stdio};
use std::time::Instant;

/// Bytes per run, and how many runs are measured.
const BYTES: usize = 64 << 20;
const RUNS: usize = 7;

/// Lines of 40 to 189 printable characters, as `perf suite` writes them.
fn sample(path: &std::path::Path) {
    let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut written = 0;
    let mut n = 0usize;
    while written < BYTES {
        let width = 40 + n * 37 % 150;
        let line: String = (0..width)
            .map(|i| char::from(b' ' + u8::try_from((n + i) % 95).unwrap()))
            .collect();
        file.write_all(line.as_bytes()).unwrap();
        file.write_all(b"\n").unwrap();
        written += width + 1;
        n += 1;
    }
}

/// The master and slave of a new PTY.
fn pty() -> (std::fs::File, OwnedFd) {
    let (mut master, mut slave) = (-1, -1);
    // SAFETY: openpty writes two descriptors into live values; name, termios and winsize may be null.
    let result = unsafe {
        libc::openpty(
            &raw mut master,
            &raw mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(result, 0, "openpty failed");
    // SAFETY: openpty succeeded, so both descriptors are open and owned by nothing else.
    unsafe { (std::fs::File::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) }
}

#[test]
#[ignore = "a measurement of the Mac, not a check; run it on an idle Mac"]
fn the_rate_a_pty_carries_plain_text_at() {
    let dir = std::env::temp_dir().join(format!("pty-rate-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // `PTY_RATE_FILE` measures another file, such as one of `perf suite`'s.
    let file = std::env::var_os("PTY_RATE_FILE").map_or_else(
        || {
            let file = dir.join("sample.txt");
            sample(&file);
            file
        },
        std::path::PathBuf::from,
    );
    let size = std::fs::metadata(&file).unwrap().len();
    let mut rates = Vec::new();
    for _ in 0..RUNS {
        let (mut master, slave) = pty();
        let started = Instant::now();
        let mut cat = Command::new("/bin/cat")
            .arg(&file)
            .stdin(Stdio::null())
            .stdout(Stdio::from(slave))
            .spawn()
            .unwrap();
        // `cat` writes in the same 64 KiB pieces as the bench's probe, and with the same output processing.
        let mut buffer = vec![0u8; 64 * 1024];
        let mut read = 0u64;
        while read < size {
            match master.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => read += n as u64,
            }
        }
        let seconds = started.elapsed().as_secs_f64();
        // Output processing turned newlines into two bytes, so a little is left for `cat` to write before it ends.
        while matches!(master.read(&mut buffer), Ok(n) if n > 0) {}
        cat.wait().unwrap();
        #[expect(clippy::cast_precision_loss, reason = "a size in bytes as megabytes")]
        rates.push(size as f64 / 1e6 / seconds);
    }
    rates.sort_by(f64::total_cmp);
    println!(
        "pty: median {:.0} MB/s, from {:.0} to {:.0} MB/s over {RUNS} runs of {} MB",
        rates[RUNS / 2],
        rates[0],
        rates[RUNS - 1],
        size / 1_000_000
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
