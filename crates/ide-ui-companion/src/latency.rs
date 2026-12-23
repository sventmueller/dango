//! The log that measures the way from the iPhone and back.

/// How large the latency log grows before it starts anew, keeping one older log.
const LATENCY_LOG_BYTES: u64 = 1024 * 1024;

/// Appends `what` with the time to the log that measures the way from the iPhone and back, on the disk lane; a line
/// that finds the lane full is dropped. A release build keeps none.
pub fn latency(what: &str) {
    if !cfg!(any(debug_assertions, feature = "selftest")) {
        return;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let line = format!("{now} {what}");
    let log = std::env::temp_dir().join(format!("{}-latency.log", ide_core::identity::identity().bundle_id));
    let _ = ide_core::lane::DISK.try_run(move || {
        let _ = ide_health::log_file::append(&log, &line, LATENCY_LOG_BYTES);
    });
}
