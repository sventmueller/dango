use super::*;
use crate::disk::tests::scratch;

fn version(path: &Path, text: &str, revision: u64) -> Version {
    Version {
        path: path.to_path_buf(),
        text: Text::new(text),
        format: FileFormat::default(),
        charset: None,
        revision: Revision::new(revision),
        copy: false,
        reason: Reason::Saved,
        automatic: false,
    }
}

fn order(history: &History, nanos: u64) -> Order {
    Order {
        nanos,
        number: history.next_order().number,
    }
}

/// The order `step` nanoseconds from now, which no pruning by age removes.
fn recent(history: &History, step: u64) -> Order {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    order(history, u64::try_from(now).unwrap() + step)
}

#[test]
fn a_kept_version_comes_back_with_its_format_newest_first() {
    let dir = scratch("history-kept");
    let history = History::new(dir.join("history"));
    let path = dir.join("a.txt");
    assert!(
        history
            .write(recent(&history, 1), &version(&path, "one\r\n", 1))
            .unwrap()
    );
    let mut latin = version(&path, "zwei ü\r\n", 2);
    latin.charset = Some(Charset::Latin1);
    latin.reason = Reason::Replaced;
    assert!(history.write(recent(&history, 2), &latin).unwrap());
    let entries = history.versions(&path).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(
        (entries[0].revision, entries[0].reason),
        (Revision::new(2), Reason::Replaced)
    );
    let kept = history.read(&path, &entries[0].id).unwrap();
    assert_eq!(kept.text, "zwei ü\r\n");
    assert_eq!(
        (kept.encoding.as_str(), kept.line_ending),
        ("iso-8859-1", LineEnding::Crlf)
    );
    assert!(history.versions(&dir.join("other.txt")).unwrap().is_empty());
}

#[test]
fn an_older_version_handed_in_earlier_never_overtakes_a_newer_one() {
    let dir = scratch("history-order");
    let history = History::new(dir.join("history"));
    let path = dir.join("a.txt");
    let older = recent(&history, 10);
    let newer = recent(&history, 20);
    assert!(history.write(newer, &version(&path, "new", 2)).unwrap());
    assert!(
        !history.write(older, &version(&path, "old", 1)).unwrap(),
        "came too late"
    );
    let entries = history.versions(&path).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(history.read(&path, &entries[0].id).unwrap().text, "new");
}

#[test]
fn the_same_text_twice_is_kept_once() {
    let dir = scratch("history-same");
    let history = History::new(dir.join("history"));
    let path = dir.join("a.txt");
    assert!(history.write(recent(&history, 1), &version(&path, "same", 1)).unwrap());
    assert!(!history.write(recent(&history, 2), &version(&path, "same", 2)).unwrap());
    assert_eq!(history.versions(&path).unwrap().len(), 1);
}

/// The texts kept for `path`, newest first.
fn texts(history: &History, path: &Path) -> Vec<String> {
    let entries = history.versions(path).unwrap();
    entries
        .iter()
        .map(|entry| history.read(path, &entry.id).unwrap().text)
        .collect()
}

#[test]
fn automatic_versions_leave_one_behind_every_five_minutes() {
    let dir = scratch("history-automatic");
    let history = History::new(dir.join("history"));
    let path = dir.join("a.txt");
    let start = recent(&history, 0).nanos;
    let minute = 60 * 1_000_000_000;
    let write = |nanos: u64, text: &str, automatic: bool| {
        let version = version(&path, text, 1);
        let version = if automatic { version.automatic() } else { version };
        history.write(order(&history, nanos), &version).unwrap()
    };
    assert!(write(start, "by hand", false));
    assert!(write(start + 1, "auto 1", true));
    assert!(write(start + minute, "auto 2", true));
    assert_eq!(
        texts(&history, &path),
        ["auto 2", "by hand"],
        "only the automatic one goes"
    );
    assert!(write(start + 4 * minute, "auto 3", true));
    assert!(write(start + 6 * minute, "auto 4", true));
    assert_eq!(
        texts(&history, &path),
        ["auto 4", "auto 3", "by hand"],
        "a row without a break leaves one behind too"
    );
    assert!(write(start + 7 * minute, "by hand 2", false));
    assert!(write(start + 8 * minute, "auto 5", true));
    assert_eq!(
        texts(&history, &path),
        ["auto 5", "by hand 2", "auto 4", "auto 3", "by hand"],
        "a save by hand ends the row"
    );
}

#[test]
fn a_save_by_hand_keeps_the_text_an_automatic_one_wrote() {
    let dir = scratch("history-automatic-same");
    let history = History::new(dir.join("history"));
    let path = dir.join("a.txt");
    let automatic = |text: &str| version(&path, text, 1).automatic();
    assert!(history.write(recent(&history, 1), &automatic("text")).unwrap());
    assert!(!history.write(recent(&history, 2), &automatic("text")).unwrap());
    assert!(history.write(recent(&history, 3), &version(&path, "text", 1)).unwrap());
    assert_eq!(texts(&history, &path), ["text"], "kept once");
    assert!(!history.write(recent(&history, 4), &automatic("text")).unwrap());
    assert!(history.write(recent(&history, 5), &automatic("more")).unwrap());
    assert_eq!(texts(&history, &path), ["more", "text"]);
}

#[test]
fn a_file_keeps_at_most_fifty_versions_and_none_older_than_thirty_days() {
    let dir = scratch("history-limits");
    let history = History::new(dir.join("history"));
    let path = dir.join("a.txt");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let now = u64::try_from(now).unwrap();
    let month = 31 * 24 * 60 * 60 * 1_000_000_000u64;
    history
        .write(order(&history, now - month), &version(&path, "ancient", 0))
        .unwrap();
    for n in 1..=55u64 {
        history
            .write(order(&history, now + n), &version(&path, &format!("v{n}"), n))
            .unwrap();
    }
    let entries = history.versions(&path).unwrap();
    assert_eq!(entries.len(), VERSIONS_PER_FILE);
    assert_eq!(entries[0].revision, Revision::new(55));
    assert_eq!(entries.last().unwrap().revision, Revision::new(6));
}

#[test]
fn all_files_together_give_up_their_oldest_versions_beyond_the_total() {
    let dir = scratch("history-total");
    let history = History::new(dir.join("history"));
    let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
    let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()).unwrap();
    history
        .write(order(&history, now), &version(&a, &"a".repeat(1000), 1))
        .unwrap();
    history
        .write(order(&history, now + 1), &version(&b, &"b".repeat(1000), 1))
        .unwrap();
    history.change(|total| history.prune_total(total, 1500)).unwrap();
    assert!(history.versions(&a).unwrap().is_empty(), "the oldest went");
    assert_eq!(history.versions(&b).unwrap().len(), 1);
}

#[test]
fn large_files_and_remote_copies_keep_no_history() {
    let path = Path::new("/tmp/x.txt");
    assert!(version(path, "small", 1).is_kept());
    assert!(!version(path, &"x".repeat(LARGEST_FILE + 1), 1).is_kept());
    let mut copy = version(path, "small", 1);
    copy.copy = true;
    assert!(!copy.is_kept());
}

/// Shifts each byte by one, the least a [`Sealer`] can do.
struct Shifted;

impl Sealer for Shifted {
    fn seal(&self, plain: &[u8]) -> io::Result<Vec<u8>> {
        Ok(plain.iter().map(|byte| byte.wrapping_add(1)).collect())
    }

    fn open(&self, sealed: &[u8]) -> io::Result<Vec<u8>> {
        Ok(sealed.iter().map(|byte| byte.wrapping_sub(1)).collect())
    }
}

#[test]
fn a_sealed_history_holds_neither_text_nor_path_in_plain_text() {
    let dir = scratch("history-sealed");
    let history = History::sealed(dir.join("history"), Arc::new(Shifted));
    let path = dir.join("secret-name.txt");
    history
        .write(recent(&history, 1), &version(&path, "geheim", 1))
        .unwrap();
    let folder = history.folder(&path);
    for entry in fs::read_dir(&folder).unwrap() {
        let bytes = fs::read(entry.unwrap().path()).unwrap();
        let plain = String::from_utf8_lossy(&bytes);
        assert!(!plain.contains("geheim") && !plain.contains("secret-name"), "{plain}");
    }
    let entries = history.versions(&path).unwrap();
    assert_eq!(history.read(&path, &entries[0].id).unwrap().text, "geheim");
}

#[test]
fn a_save_hands_its_written_text_to_the_history() {
    let dir = scratch("history-save");
    let path = dir.join("a.txt");
    fs::write(&path, "one").unwrap();
    let mut document = crate::Document::open(&path).unwrap();
    document.replace_all("two").unwrap();
    let saved = document
        .begin_save(crate::ChangedOnDisk::Refuse, None)
        .unwrap()
        .run()
        .unwrap();
    let kept = saved.version();
    assert!(document.end_save(saved));
    assert_eq!((kept.text.to_string(), kept.reason), ("two".to_string(), Reason::Saved));
    let before = document.snapshot().replaced_version().unwrap();
    assert_eq!(before.reason, Reason::Replaced);
}

#[test]
fn a_new_encoding_or_byte_order_mark_of_the_same_text_is_a_version_of_its_own() {
    let dir = scratch("history-format");
    let history = History::new(dir.join("history"));
    let path = dir.join("a.txt");
    let mut latin = version(&path, "zwei ü\n", 1);
    latin.charset = Some(Charset::Latin1);
    assert!(history.write(recent(&history, 1), &latin).unwrap());
    assert!(
        history
            .write(recent(&history, 2), &version(&path, "zwei ü\n", 2))
            .unwrap()
    );
    let mut bom = version(&path, "zwei ü\n", 3);
    bom.format.bom = true;
    assert!(history.write(recent(&history, 3), &bom).unwrap());
    let entries = history.versions(&path).unwrap();
    assert_eq!(entries.len(), 3);
    let kept = history.read(&path, &entries[0].id).unwrap();
    assert!(kept.bom && kept.encoding == "utf-8");
}

#[test]
fn versions_past_their_age_are_neither_listed_nor_kept_without_a_new_version() {
    let dir = scratch("history-age");
    let history = History::new(dir.join("history"));
    let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
    let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()).unwrap();
    let month = 31 * 24 * 60 * 60 * 1_000_000_000u64;
    let old = order(&history, now - month);
    history.write(old, &version(&a, "old a", 1)).unwrap();
    history
        .write(order(&history, now - month + 1), &version(&b, "old b", 1))
        .unwrap();
    assert!(history.versions(&a).unwrap().is_empty());
    assert!(names(&history.folder(&a)).unwrap().is_empty(), "listing removed it");
    history.prune_all(SystemTime::now()).unwrap();
    assert!(
        names(&history.folder(&b)).unwrap().is_empty(),
        "the sweep removed the other file's"
    );
}

#[test]
fn orders_handed_out_never_go_back_with_the_clock() {
    let history = History::new(PathBuf::from("/nonexistent"));
    *history.inner.handed.lock().unwrap() = Order {
        nanos: u64::MAX - 1,
        number: 7,
    };
    let next = history.next_order();
    assert_eq!(
        next,
        Order {
            nanos: u64::MAX - 1,
            number: 8
        }
    );
}

#[test]
fn a_description_names_no_path() {
    let dir = scratch("history-no-path");
    let history = History::new(dir.join("history"));
    let path = dir.join("secret-name.txt");
    history.write(recent(&history, 1), &version(&path, "x", 1)).unwrap();
    for entry in fs::read_dir(history.folder(&path)).unwrap() {
        let bytes = fs::read(entry.unwrap().path()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("secret-name"));
    }
}

/// Counts how often something is unsealed.
#[derive(Default)]
struct Counting(std::sync::atomic::AtomicUsize);

impl Sealer for Counting {
    fn seal(&self, plain: &[u8]) -> io::Result<Vec<u8>> {
        Ok(plain.to_vec())
    }

    fn open(&self, sealed: &[u8]) -> io::Result<Vec<u8>> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(sealed.to_vec())
    }
}

#[test]
fn a_new_version_unseals_only_the_newest_description() {
    let dir = scratch("history-newest");
    let sealer = Arc::new(Counting::default());
    let history = History::sealed(dir.join("history"), sealer.clone());
    let path = dir.join("a.txt");
    for n in 1..=5 {
        let text = format!("v{n}");
        history.write(recent(&history, n), &version(&path, &text, n)).unwrap();
    }
    let before = sealer.0.load(std::sync::atomic::Ordering::SeqCst);
    history.write(recent(&history, 6), &version(&path, "v6", 6)).unwrap();
    assert_eq!(sealer.0.load(std::sync::atomic::Ordering::SeqCst) - before, 1);
    let newest = recent(&history, 7);
    fs::write(
        history.folder(&path).join(format!("{}.{DESCRIPTION}", newest.name())),
        "torn",
    )
    .unwrap();
    assert!(
        !history.write(recent(&history, 8), &version(&path, "v6", 8)).unwrap(),
        "an unreadable description does not hide the one before it"
    );
}

/// What `history` believes all versions take, and what they take.
fn totals(history: &History) -> (Option<u64>, u64) {
    let known = history.inner.total.lock().unwrap().bytes;
    (known, history.sizes().unwrap().iter().map(|(_, _, size)| size).sum())
}

#[test]
fn the_running_total_stays_what_the_versions_take() {
    let dir = scratch("history-running-total");
    let history = History::new(dir.join("history"));
    let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
    for n in 1..=60u64 {
        let text = "x".repeat(usize::try_from(n * 7).unwrap());
        let path = if n % 5 == 0 { &b } else { &a };
        history.write(recent(&history, n), &version(path, &text, n)).unwrap();
        let (known, real) = totals(&history);
        assert_eq!(known, Some(real), "after version {n}");
    }

    let other = History::new(dir.join("history"));
    other
        .write(recent(&other, 61), &version(&b, &"y".repeat(5000), 61))
        .unwrap();
    assert_ne!(totals(&history).0, Some(totals(&history).1));
    history
        .write(recent(&history, 62), &version(&a, "after the other", 62))
        .unwrap();
    let (known, real) = totals(&history);
    assert_eq!(known, Some(real), "another process wrote");
}

#[test]
fn what_a_crash_left_without_a_description_is_counted_and_goes_with_its_age() {
    let dir = scratch("history-crash");
    let history = History::new(dir.join("history"));
    let path = dir.join("a.txt");
    history.write(recent(&history, 1), &version(&path, "one", 1)).unwrap();
    let cut_off = recent(&history, 2);
    let text = history.folder(&path).join(format!("{}.{TEXT}", cut_off.name()));
    fs::write(&text, "x".repeat(900)).unwrap();
    let started = History::new(dir.join("history"));
    started.write(recent(&started, 3), &version(&path, "two", 3)).unwrap();
    let (known, real) = totals(&started);
    assert_eq!(known, Some(real));
    assert!(real > 900);
    assert_eq!(started.versions(&path).unwrap().len(), 2, "it is no version");
    let later = SystemTime::now() + KEPT_FOR + Duration::from_secs(60);
    started.prune_all(later).unwrap();
    assert!(!text.exists());
    assert_eq!(totals(&started), (Some(0), 0));
}

#[test]
fn beyond_the_total_a_tenth_of_it_is_freed() {
    let dir = scratch("history-tenth");
    let history = History::new(dir.join("history"));
    for n in 1..=10u64 {
        let path = dir.join(format!("{n}.txt"));
        history
            .write(recent(&history, n), &version(&path, &"x".repeat(1000), n))
            .unwrap();
    }
    let (_, all) = totals(&history);
    history.change(|total| history.prune_total(total, all)).unwrap();
    assert_eq!(totals(&history).1, all, "within the total nothing goes");
    history.change(|total| history.prune_total(total, all - 1)).unwrap();
    let (known, left) = totals(&history);
    assert_eq!(known, Some(left));
    assert!(left <= (all - 1) - (all - 1) / 10 && left > all / 2, "{left} of {all}");
}

#[test]
fn a_version_whose_description_is_damaged_leaves_the_others_readable() {
    let dir = scratch("history-damaged");
    let history = History::new(dir.join("history"));
    let path = dir.join("a.txt");
    for n in 1..=2 {
        history
            .write(recent(&history, n), &version(&path, &format!("v{n}"), n))
            .unwrap();
    }
    let folder = history.folder(&path);
    let oldest = names(&folder).unwrap()[0];
    fs::write(folder.join(format!("{}.{DESCRIPTION}", oldest.name())), "{ no JSON").unwrap();
    let entries = history.versions(&path).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(history.read(&path, &entries[0].id).unwrap().text, "v2");
}
