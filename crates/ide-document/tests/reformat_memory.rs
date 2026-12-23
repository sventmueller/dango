//! What formatting a large file holds at its peak (E323), in bytes and in multiples of the text, on the path that
//! copies whole texts on the main thread and on the path that plans the edits on a snapshot and makes them on the
//! document.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use ide_document::{Document, Reformat};

struct Counting;

static HELD: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
fn grew(bytes: usize) {
    let held = HELD.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK.fetch_max(held, Ordering::Relaxed);
}

fn shrank(bytes: usize) {
    HELD.fetch_sub(bytes, Ordering::Relaxed);
}

// SAFETY: Every call is passed on to the system allocator unchanged; only the byte counts are added up.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: The caller's guarantees for `layout` hold for the system allocator too.
        let block = unsafe { System.alloc(layout) };
        if !block.is_null() {
            grew(layout.size());
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: `block` came from `alloc` or `realloc` above, which handed out the system allocator's blocks.
        unsafe { System.dealloc(block, layout) };
        shrank(layout.size());
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: As for `dealloc`; the caller vouches for `size`.
        let moved = unsafe { System.realloc(block, layout, size) };
        if !moved.is_null() {
            shrank(layout.size());
            grew(size);
        }
        moved
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// How many lines the file has, each about 75 bytes long: some 6 MB.
const LINES: usize = 80_000;

/// A source file of `LINES` lines and what a formatter makes of it, which spaces every seventh line anew.
fn texts() -> (String, String) {
    let (mut old, mut new) = (String::new(), String::new());
    for n in 0..LINES {
        let line = format!("export function handler{n:06}(request, response) {{ return request.id + {n}; }}\n");
        old.push_str(&line);
        if n % 7 == 0 {
            new.push_str(
                &line
                    .replace("(request, response)", "(request,response)")
                    .replace(" + ", "+"),
            );
        } else {
            new.push_str(&line);
        }
    }
    (old, new)
}

/// The bytes `work` held at its peak beyond what was held before.
fn peak_of(work: impl FnOnce()) -> usize {
    let before = HELD.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    work();
    PEAK.load(Ordering::Relaxed) - before
}

#[test]
fn formatting_a_large_file_holds_fewer_texts_at_its_peak() {
    let (old, new) = texts();

    // The baseline copies as the main thread did before it compared in place (E323): the formatter's text compared with
    // a copy of the document's, `reformat` diffing it against a second copy, the formatter's text alive throughout.
    let mut document = Document::untitled(&old);
    let formatted = new.clone();
    let before = peak_of(|| {
        let differs = formatted != document.text().to_string();
        let copy = document.text().to_string();
        if differs {
            document.reformat(&formatted).expect("an editable document");
        }
        drop(copy);
    });
    assert_eq!(document.text().to_string(), new);
    drop((document, formatted));

    // Now a worker plans the edits on a snapshot and lets go of the formatter's text and the snapshot; the main
    // thread only makes the edits.
    let mut document = Document::untitled(&old);
    let formatted = new.clone();
    let after = peak_of(|| {
        let snapshot = document.snapshot();
        let plan = Reformat::plan(snapshot.text(), snapshot.revision(), &formatted);
        drop((snapshot, formatted));
        document.apply_reformat(plan).expect("the revision of the snapshot");
    });
    assert_eq!(document.text().to_string(), new);

    // The diff's hash table and the syntax line cache grow past the text's size too, so single blocks do not tell a
    // copy of the text apart; the peak in multiples of the text does.
    let mb = |bytes: usize| bytes as f64 / 1e6;
    let texts = |bytes: usize| bytes as f64 / old.len() as f64;
    println!(
        "formatting {:.1} MB: peak {:.1} MB ({:.1} texts) before, {:.1} MB ({:.1} texts) after",
        mb(old.len()),
        mb(before),
        texts(before),
        mb(after),
        texts(after)
    );
    ide_core::perf::value(
        "ide-document: peak memory formatting a large file, in texts",
        "texts",
        true,
        texts(after),
    );
    ide_core::perf::value(
        "ide-document: peak memory formatting a large file",
        "MB",
        true,
        mb(after),
    );
    assert!(
        texts(before) - texts(after) >= 1.0,
        "the peak fell by less than one text: {:.1} MB before, {:.1} MB after",
        mb(before),
        mb(after)
    );
}
