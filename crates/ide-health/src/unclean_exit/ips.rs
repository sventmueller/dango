//! The part of a crash report macOS writes (`.ips`: a line of JSON as its head, then one JSON document) that a report
//! of the app may hold: a few fields of the head, the exception and the crashed thread's frames, never the other
//! threads, registers, paths of images or the rest of the file.

use serde_json::Value;

/// The fields of the head that a report keeps.
const HEAD: [&str; 7] = [
    "app_name",
    "app_version",
    "build_version",
    "os_version",
    "timestamp",
    "bug_type",
    "incident_id",
];

/// How many frames of the crashed thread a report keeps.
const FRAMES: usize = 64;

/// The excerpt of the crash report `text` if it is of process `pid`, or why it is no report.
pub(super) fn excerpt(text: &str, pid: u32) -> serde_json::Result<Option<String>> {
    let (head, body) = text.split_once('\n').unwrap_or((text, ""));
    let head: Value = serde_json::from_str(head)?;
    let body: Value = serde_json::from_str(body)?;
    if body.get("pid").and_then(Value::as_u64) != Some(u64::from(pid)) {
        return Ok(None);
    }
    let mut out = String::new();
    for key in HEAD {
        if let Some(value) = head.get(key) {
            out.push_str(&format!("{key}: {}\n", plain(value)));
        }
    }
    if let Some(exception) = body.get("exception") {
        let fields = ["type", "signal", "subtype", "codes"].map(|key| exception.get(key).map(plain));
        let fields: Vec<String> = fields.into_iter().flatten().collect();
        out.push_str(&format!("exception: {}\n", fields.join(", ")));
    }
    if let Some(indicator) = body.pointer("/termination/indicator") {
        out.push_str(&format!("termination: {}\n", plain(indicator)));
    }
    out.push_str(&crashed_thread(&body).unwrap_or_default());
    Ok(Some(out))
}

/// The thread of the report `body` that crashed, with its frames; `None` where it names none.
fn crashed_thread(body: &Value) -> Option<String> {
    let crashed = body.get("faultingThread")?.as_u64()?;
    let thread = body.get("threads")?.get(usize::try_from(crashed).ok()?)?;
    let mut out = format!("crashed thread {crashed}");
    for key in ["name", "queue"] {
        if let Some(value) = thread.get(key) {
            out.push_str(&format!(" {key} {}", plain(value)));
        }
    }
    out.push('\n');
    let images = body.get("usedImages").and_then(Value::as_array);
    for (n, frame) in thread.get("frames")?.as_array()?.iter().take(FRAMES).enumerate() {
        out.push_str(&format!("{n:3} {}\n", frame_text(frame, images)));
    }
    Some(out)
}

/// A frame as `image +0xoffset symbol + n`, by what the report knows of it.
fn frame_text(frame: &Value, images: Option<&Vec<Value>>) -> String {
    let image = frame
        .get("imageIndex")
        .and_then(Value::as_u64)
        .and_then(|index| images?.get(usize::try_from(index).ok()?))
        .and_then(|image| image.get("name"))
        .map_or_else(|| "???".to_string(), plain);
    let offset = frame.get("imageOffset").and_then(Value::as_u64).unwrap_or_default();
    let mut text = format!("{image} +{offset:#x}");
    if let Some(symbol) = frame.get("symbol") {
        text.push_str(&format!(" {}", plain(symbol)));
        if let Some(at) = frame.get("symbolLocation") {
            text.push_str(&format!(" + {}", plain(at)));
        }
    }
    text
}

/// A JSON value as text, strings without their quotes.
fn plain(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_string)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A crash report of process 4242 as macOS writes it, shortened.
    pub(in crate::unclean_exit) const REPORT: &str = r#"{"app_name":"Dango","timestamp":"2026-12-12 14:03:05.00 +0100","app_version":"1.0.43","slice_uuid":"x","build_version":"1","bug_type":"309","os_version":"macOS 27.2 (26B131)","name":"Dango","incident_id":"ABC"}
{
  "pid" : 4242,
  "procPath" : "/Applications/Dango.app/Contents/MacOS/Dango",
  "exception" : {"codes":"0x1, 0x0","type":"EXC_BAD_ACCESS","signal":"SIGSEGV","subtype":"KERN_INVALID_ADDRESS at 0x0"},
  "termination" : {"namespace":"SIGNAL","indicator":"Segmentation fault: 11"},
  "faultingThread" : 1,
  "threads" : [
    {"id":1,"queue":"com.apple.main-thread","frames":[{"imageOffset":16,"symbol":"not the crashed thread","imageIndex":0}]},
    {"id":2,"name":"ide-disk","triggered":true,"threadState":{"x":[{"value":1}]},"frames":[
      {"imageOffset":4660,"symbol":"ide_core::lane::run","symbolLocation":12,"imageIndex":0},
      {"imageOffset":32,"imageIndex":1},
      {"imageOffset":48}
    ]}
  ],
  "usedImages" : [{"name":"Dango","path":"/Applications/Dango.app/Contents/MacOS/Dango"},{"name":"libsystem_pthread.dylib","path":"/usr/lib/system/libsystem_pthread.dylib"}]
}"#;

    #[test]
    fn the_excerpt_holds_the_head_the_exception_and_the_crashed_thread_only() {
        let text = excerpt(REPORT, 4242).unwrap().unwrap();
        assert!(
            text.contains("app_name: Dango\n") && text.contains("app_version: 1.0.43\n"),
            "{text}"
        );
        assert!(!text.contains("slice_uuid"), "{text}");
        assert!(
            text.contains("exception: EXC_BAD_ACCESS, SIGSEGV, KERN_INVALID_ADDRESS at 0x0, 0x1, 0x0\n"),
            "{text}"
        );
        assert!(text.contains("termination: Segmentation fault: 11\n"), "{text}");
        assert!(text.contains("crashed thread 1 name ide-disk\n"), "{text}");
        assert!(text.contains("  0 Dango +0x1234 ide_core::lane::run + 12\n"), "{text}");
        assert!(text.contains("  1 libsystem_pthread.dylib +0x20\n"), "{text}");
        assert!(text.contains("  2 ??? +0x30\n"), "{text}");
        assert!(!text.contains("not the crashed thread"), "{text}");
        assert!(
            !text.contains("/Applications") && !text.contains("threadState"),
            "{text}"
        );
    }

    #[test]
    fn a_report_of_another_process_or_not_of_this_shape_gives_nothing() {
        assert_eq!(excerpt(REPORT, 1).unwrap(), None);
        assert_eq!(excerpt("{}\n{}", 4242).unwrap(), None);
        for broken in ["not json\n{}", "{}\nnot json", "{}"] {
            assert!(excerpt(broken, 4242).is_err(), "{broken}");
        }
    }
}
