//! What the Leitstand keeps on the disk: order logs and their repair, confirmations, dates, the day and quotas, whole
//! after a crash and never written over while damaged or unreadable.

use ide_factory::budget::Spend;
use ide_factory::event::{Event, Phase};
use ide_factory::log::{LOG_VERSION, LogFailure, read};
use ide_factory::quota::{QuotaKey, QuotaObservation, QuotaStatus};
use ide_factory::{Stamp, workflow::rules::Confirmations};

use ide_factory::ids::ConfirmationHash;

use super::*;

fn temp(name: &str) -> ide_core::testing::Scratch {
    ide_core::testing::scratch(&format!("leitstand-store-{name}"))
}

fn entry(order: &str, seq: u64) -> LogEntry {
    LogEntry {
        v: LOG_VERSION,
        order: OrderId(order.into()),
        seq,
        at: Stamp::new(seq, 1_700_000_000_000 + seq),
        event: Event::Phase { phase: Phase::Refs },
    }
}

fn line(order: &str, seq: u64) -> String {
    entry(order, seq).line().unwrap()
}

#[test]
fn each_order_log_gets_its_own_lines_in_order_and_reads_back() {
    let project = temp("logs");
    let entries = [entry("a", 0), entry("b", 0), entry("a", 1)];
    let groups = group(&project, &entries);
    assert_eq!(groups.len(), 2);
    let appended = append_all(&groups);
    assert_eq!(appended.written, [(OrderId("a".into()), 2), (OrderId("b".into()), 1)]);
    assert!(append_all(&group(&project, &[entry("a", 2)])).failed.is_empty());
    let (logs, unread) = read_logs(&project);
    assert!(unread.is_empty());
    assert_eq!(logs.len(), 2);
    let a = read(&logs[0]);
    assert_eq!(a.entries.iter().map(|e| e.seq).collect::<Vec<_>>(), [0, 1, 2]);
    assert!(!a.cut && a.stopped_at.is_none());
}

#[test]
fn a_log_that_cannot_be_read_is_named_and_the_others_come_back() {
    let project = temp("unreadable");
    append_all(&group(&project, &[entry("a", 0), entry("b", 0)]));
    std::fs::write(log_file(&project, &OrderId("b".into())), [0xff, 0xfe]).unwrap();
    let (logs, unread) = read_logs(&project);
    assert_eq!(logs.len(), 1);
    let named: Vec<_> = unread.iter().map(|p| (p.order.clone(), p.unreadable)).collect();
    assert_eq!(named, [(Some(OrderId("b".into())), true)]);
}

#[test]
fn a_log_cut_inside_a_character_is_cut_back_like_any_other() {
    let project = temp("cut-character");
    let file = log_file(&project, &OrderId("a".into()));
    std::fs::create_dir_all(orders(&project)).unwrap();
    let mut bytes = line("a", 0).into_bytes();
    bytes.extend_from_slice(b"{\"text\":\"f");
    bytes.push("ü".as_bytes()[0]);
    std::fs::write(&file, &bytes).unwrap();
    let (logs, problems) = read_logs(&project);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(logs.len(), 1);
    assert_eq!(read(&logs[0]).entries.len(), 1);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), line("a", 0));
}

#[test]
fn a_log_damaged_before_its_last_line_is_named_and_left_as_it_is() {
    let project = temp("damaged-middle");
    let file = log_file(&project, &OrderId("a".into()));
    std::fs::create_dir_all(orders(&project)).unwrap();
    let bytes = [line("a", 0).as_bytes(), b"\xff\n", line("a", 1).as_bytes()].concat();
    std::fs::write(&file, &bytes).unwrap();
    let (logs, problems) = read_logs(&project);
    assert!(logs.is_empty());
    assert!(
        problems.iter().all(|p| p.unreadable) && problems.len() == 1,
        "{problems:?}"
    );
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
}

#[test]
fn a_log_that_cannot_be_written_is_named() {
    let project = temp("unwritable");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(orders(&project), "a file where the folder should be").unwrap();
    let appended = append_all(&group(&project, &[entry("a", 0), entry("a", 1)]));
    let failure = LogFailure {
        order: OrderId("a".into()),
        seq: 0,
    };
    assert_eq!(appended.failed, [failure]);
    assert!(appended.holds_back(&OrderId("a".into())));
}

#[test]
fn entries_that_do_not_continue_the_log_are_not_written() {
    let project = temp("gap");
    assert_eq!(append_all(&group(&project, &[entry("a", 0)])).written.len(), 1);
    let gap = append_all(&group(&project, &[entry("a", 2)]));
    assert_eq!(gap.refused, [OrderId("a".into())]);
    assert!(
        gap.failed.is_empty(),
        "the failure the gap follows was reported already"
    );
    let again = append_all(&group(&project, &[entry("a", 0)]));
    assert_eq!(again.refused.len(), 1, "an entry is never written twice");
    assert_eq!(append_all(&group(&project, &[entry("a", 1)])).written.len(), 1);
    let a = read(&std::fs::read_to_string(log_file(&project, &OrderId("a".into()))).unwrap());
    assert_eq!(a.entries.iter().map(|e| e.seq).collect::<Vec<_>>(), [0, 1]);
}

/// Restores the logs as the app does at its start, appends `seq` to order `a`, and reads its log back.
fn restart_and_append(project: &Path, seq: u64) -> ide_factory::log::Read {
    let (logs, _) = read_logs(project);
    assert_eq!(logs.len(), 1);
    let appended = append_all(&group(project, &[entry("a", seq)]));
    assert_eq!(appended.written, [(OrderId("a".into()), seq + 1)]);
    read(&std::fs::read_to_string(log_file(project, &OrderId("a".into()))).unwrap())
}

#[test]
fn a_crash_in_the_middle_of_a_line_is_cut_back_before_the_next_entry() {
    let project = temp("cut");
    let file = log_file(&project, &OrderId("a".into()));
    let whole = format!("{}{}", line("a", 0), line("a", 1));
    std::fs::create_dir_all(orders(&project)).unwrap();
    std::fs::write(&file, &whole[..whole.len() - 9]).unwrap();
    let back = restart_and_append(&project, 1);
    assert_eq!((back.entries.len(), back.cut, back.stopped_at), (2, false, None));
    let kept = std::fs::read_to_string(file.with_extension("1.dropped")).unwrap();
    assert!(line("a", 1).starts_with(&kept), "the cut line is kept aside");
}

#[test]
fn a_crash_before_the_line_break_keeps_the_entry_and_the_next_one_starts_a_line() {
    let project = temp("unbroken");
    let file = log_file(&project, &OrderId("a".into()));
    let whole = format!("{}{}", line("a", 0), line("a", 1));
    std::fs::create_dir_all(orders(&project)).unwrap();
    std::fs::write(&file, &whole[..whole.len() - 1]).unwrap();
    let back = restart_and_append(&project, 2);
    assert_eq!((back.entries.len(), back.cut, back.stopped_at), (3, false, None));
    std::fs::write(&file, &whole[..whole.len() - 1]).unwrap();
    let appended = append_all(&group(&project, &[entry("a", 2)]));
    assert_eq!(appended.written.len(), 1, "also without the repair at the start");
    let back = read(&std::fs::read_to_string(&file).unwrap());
    assert_eq!((back.entries.len(), back.stopped_at), (3, None));
}

#[test]
fn a_damaged_line_is_set_aside_so_later_entries_are_read_again() {
    let project = temp("damaged");
    let file = log_file(&project, &OrderId("a".into()));
    std::fs::create_dir_all(orders(&project)).unwrap();
    std::fs::write(&file, format!("{}garbage\n{}", line("a", 0), line("a", 1))).unwrap();
    let back = restart_and_append(&project, 1);
    assert_eq!((back.entries.len(), back.stopped_at), (2, None));
}

/// The log of order `a` with one entry and `rest` after it, as an earlier run left it.
fn log_with(project: &Path, rest: &str) -> PathBuf {
    let file = log_file(project, &OrderId("a".into()));
    std::fs::create_dir_all(orders(project)).unwrap();
    std::fs::write(&file, format!("{}{rest}", line("a", 0))).unwrap();
    file
}

#[test]
fn a_second_damage_keeps_what_the_first_one_dropped() {
    let project = temp("dropped-twice");
    let file = log_with(&project, "first\n");
    read_logs(&project);
    log_with(&project, "second\n");
    read_logs(&project);
    log_with(&project, "second\n");
    read_logs(&project);
    let kept = |n: u32| std::fs::read_to_string(file.with_extension(format!("{n}.dropped"))).ok();
    assert_eq!(kept(1).as_deref(), Some("first\n"));
    assert_eq!(kept(2).as_deref(), Some("second\n"));
    assert_eq!(kept(3), None, "the same damage is kept once");
}

#[cfg(unix)]
#[test]
fn a_log_whose_damaged_end_cannot_be_kept_is_not_cut_and_its_order_is_named() {
    use std::os::unix::fs::PermissionsExt;
    let project = temp("undroppable");
    let file = log_with(&project, "garbage\n");
    let before = std::fs::read(&file).unwrap();
    let writable = |yes: bool| {
        let mode = if yes { 0o755 } else { 0o555 };
        std::fs::set_permissions(orders(&project), std::fs::Permissions::from_mode(mode)).unwrap();
    };
    writable(false);
    let (logs, problems) = read_logs(&project);
    writable(true);
    assert!(
        logs.is_empty(),
        "its order does not run on a log that cannot be written on"
    );
    assert!(problems[0].unreadable && problems[0].order == Some(OrderId("a".into())));
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn a_log_a_newer_build_wrote_in_stays_whole() {
    let project = temp("newer");
    let newer = line("a", 1).replace("\"v\":1", "\"v\":2");
    let file = log_with(&project, &newer);
    let before = std::fs::read_to_string(&file).unwrap();
    let (logs, problems) = read_logs(&project);
    assert_eq!((logs, problems.len()), (vec![before.clone()], 0));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    assert_eq!(
        std::fs::read_dir(orders(&project)).unwrap().count(),
        1,
        "nothing is set aside"
    );
}

#[test]
fn damaged_dates_are_set_aside_and_make_no_recurring_order_due() {
    use ide_factory::workflow::recurring::{Interval, RecurringOrder};
    let project = temp("dates");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(schedule_file(&project), "{\"slots\":").unwrap();
    let (dates, problem) = load_dates(&project, 7);
    let file = problem.and_then(|p| p.file).unwrap();
    assert!(file.dates());
    let aside = project.join(file.aside.unwrap());
    assert_eq!(std::fs::read_to_string(aside).unwrap(), "{\"slots\":");
    let list = [RecurringOrder::new(
        "Dead code",
        "Remove it.",
        &["it builds"],
        Interval::Daily,
    )];
    let again = load_dates(&project, 8);
    assert!(again.1.is_none(), "told once");
    for dates in [dates, again.0] {
        let Dates::Known(mut schedule) = dates else {
            panic!("they start anew");
        };
        assert!(schedule.due(&list, 8, |_| false).is_empty());
    }
}

#[test]
fn dates_the_disk_does_not_give_are_unknown_and_stay_where_they_are() {
    let project = temp("dates-unread");
    std::fs::create_dir_all(schedule_file(&project)).unwrap();
    let (dates, problem) = load_dates(&project, 7);
    assert!(matches!(dates, Dates::Unknown));
    assert_eq!(problem.and_then(|p| p.file).unwrap().aside, None);
    assert!(schedule_file(&project).is_dir());
}

#[test]
fn a_kept_file_the_disk_does_not_give_is_neither_moved_nor_written_over() {
    let project = temp("save-unread");
    std::fs::create_dir_all(confirmations_file(&project)).unwrap();
    save_confirmations(&project, &Confirmations::new([ConfirmationHash::new("abc")]));
    assert!(confirmations_file(&project).is_dir());
    assert_eq!(std::fs::read_dir(&project).unwrap().count(), 1, "nothing is set aside");
}

#[test]
fn damaged_confirmations_confirm_nothing_and_are_never_written_over() {
    let project = temp("confirmations");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(confirmations_file(&project), "damaged").unwrap();
    save_confirmations(&project, &Confirmations::new([ConfirmationHash::new("abc")]));
    assert!(load_confirmations(&project, 7).0.has(&ConfirmationHash::new("abc")));
    std::fs::write(confirmations_file(&project), "damaged again").unwrap();
    let (none, problem) = load_confirmations(&project, 7);
    assert_eq!(none, Confirmations::default());
    assert!(problem.is_some_and(|p| p.file.is_some_and(|f| !f.dates() && f.aside.is_some())));
    let mut aside: Vec<String> = std::fs::read_dir(&project)
        .unwrap()
        .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
        .collect();
    aside.sort();
    assert_eq!(aside, ["damaged", "damaged again"]);
}

#[test]
fn a_last_line_longer_than_what_is_read_at_once_is_found() {
    let project = temp("long");
    let mut long = entry("a", 1);
    long.event = Event::Findings {
        text: "x".repeat(10_000),
        round: false,
    };
    let appended = append_all(&group(&project, &[entry("a", 0), long]));
    assert_eq!(appended.written, [(OrderId("a".into()), 2)]);
    assert_eq!(append_all(&group(&project, &[entry("a", 2)])).written.len(), 1);
}

#[test]
fn the_day_the_quotas_and_the_confirmations_come_back_as_kept() {
    let base = temp("kept");
    let mut day = DailyAccount::new("2026-11-16");
    day.add("2026-11-16", Some("anthropic-api"), &Spend::new(1.5, 100, 0.0));
    assert_eq!(
        load_day(&base).unwrap(),
        DailyAccount::default(),
        "nothing was spent yet"
    );
    save_day(&base, &day).unwrap();
    assert_eq!(load_day(&base).unwrap(), day);
    let mut quotas = QuotaBook::default();
    for (window, utilization) in [("five_hour", 0.4), ("seven_day", 0.8)] {
        quotas.observe(QuotaObservation {
            key: QuotaKey {
                account: "me".into(),
                service: "claude-subscription".into(),
                window: window.into(),
            },
            utilization: Some(utilization),
            status: QuotaStatus::Allowed,
            window_seconds: 18_000,
            resets_at: Some(1_700_000_000_000),
            observed_at: 1_699_999_000_000,
        });
    }
    save_quotas(&base, &quotas);
    assert_eq!(load_quotas(&base, 7), quotas);
    let project = project(&base, Path::new("/work/shop"));
    assert_eq!(load_confirmations(&project, 7), (Confirmations::default(), None));
    let confirmed = Confirmations::new([ConfirmationHash::new("abc")]);
    save_confirmations(&project, &confirmed);
    assert!(load_confirmations(&project, 7).0.has(&ConfirmationHash::new("abc")));
}

#[test]
fn two_writers_of_one_file_each_leave_it_whole_and_nothing_beside_it() {
    let base = temp("whole");
    let file = base.join("intake.json");
    let writers: Vec<_> = b"ab"
        .iter()
        .copied()
        .map(|byte| {
            let file = file.clone();
            std::thread::spawn(move || {
                for _ in 0..20 {
                    write_atomically(&file, &[byte; 4096]).unwrap();
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let bytes = std::fs::read(&file).unwrap();
    assert!(bytes.len() == 4096 && bytes.iter().all(|b| *b == bytes[0]));
    assert_eq!(std::fs::read_dir(&base).unwrap().count(), 1);
}
