//! Whom a program answers (V8). libxpc has seen the caller's signature already, but any program of the user can start
//! a second server that is signed the same; so the caller also has to be a job of launchd's and the server that holds
//! the socket of the user's own data folder, of which there is only one.

use ide_product::SERVER_BUNDLE_ID;
use ide_wire::Endpoint;
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};

/// What macOS says about a process.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Facts {
    /// The job launchd runs it as; none for one that some other program started.
    pub job: Option<String>,
    /// The process that answers at the server's socket of the user's own data folder.
    pub serves: Option<u32>,
}

/// Whether the process `pid` is the one server of the build with `variant`.
pub fn is_the_server(pid: u32, facts: &Facts, variant: &str) -> bool {
    let led = facts.job.as_deref().is_some_and(|job| is_job_of(job, variant));
    pid > 0 && led && facts.serves == Some(pid)
}

/// Whether launchd calls the server so: by its identifier as a login item, or, opened as an app, by what Launch
/// Services makes of it, `application.<identifier>.<number>.<number>`, with a UUID behind it where it was opened as a new
/// instance, as a restarting server opens itself.
fn is_job_of(job: &str, variant: &str) -> bool {
    let server = format!("{SERVER_BUNDLE_ID}{variant}");
    if job == server {
        return true;
    }
    let numbers = job
        .strip_prefix("application.")
        .and_then(|job| job.strip_prefix(&server))
        .and_then(|job| job.strip_prefix('.'));
    numbers.is_some_and(|numbers| {
        let numbers = match numbers.rsplit_once('.') {
            Some((numbers, last)) if is_uuid(last) => numbers,
            _ => numbers,
        };
        (numbers.split('.')).all(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
    })
}

fn is_uuid(text: &str) -> bool {
    let is_hex = |part: &str| part.bytes().all(|byte| byte.is_ascii_hexdigit());
    text.split('-').map(str::len).eq([8, 4, 4, 4, 12]) && text.split('-').all(is_hex)
}

/// What macOS says about `pid` now.
pub fn facts(pid: u32, endpoint: &Endpoint) -> Facts {
    Facts {
        job: job_of(pid),
        serves: endpoint.connect().and_then(|stream| ide_wire::peer_pid(&stream)).ok(),
    }
}

/// The label of the user's launchd job whose process is `pid`.
fn job_of(pid: u32) -> Option<String> {
    #[expect(deprecated, reason = "nothing newer names the process of a job")]
    // SAFETY: The domain is one of the framework's constants; the array of dictionaries comes back retained.
    let jobs = unsafe {
        use objc2_service_management::{SMCopyAllJobDictionaries, kSMDomainUserLaunchd};
        SMCopyAllJobDictionaries(kSMDomainUserLaunchd)
    }?;
    // SAFETY: The function is documented to give dictionaries of property list values under strings.
    let jobs =
        unsafe { CFRetained::cast_unchecked::<objc2_core_foundation::CFArray<CFDictionary<CFString, CFType>>>(jobs) };
    let (of_pid, of_label) = (CFString::from_static_str("PID"), CFString::from_static_str("Label"));
    jobs.iter().find_map(|job| {
        let number = job.get(&of_pid)?.downcast::<CFNumber>().ok()?.as_i64()?;
        (number == i64::from(pid)).then(|| Some(job.get(&of_label)?.downcast::<CFString>().ok()?.to_string()))?
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(job: &str, serves: u32) -> Facts {
        Facts {
            job: Some(job.into()),
            serves: Some(serves),
        }
    }

    #[test]
    fn the_server_launchd_runs_is_answered() {
        for job in [
            SERVER_BUNDLE_ID.to_owned(),
            format!("application.{SERVER_BUNDLE_ID}.123.456"),
        ] {
            assert!(is_the_server(7, &facts(&job, 7), ""), "{job}");
        }
        assert!(is_the_server(
            7,
            &facts(&format!("{SERVER_BUNDLE_ID}.debug"), 7),
            ".debug"
        ));
    }

    #[test]
    fn a_server_that_restarted_itself_is_answered() {
        let job = format!("application.{SERVER_BUNDLE_ID}.784456630.784456635.90134413-60CD-4608-B726-D357023E09FB");
        assert!(is_the_server(7, &facts(&job, 7), ""));
        assert!(!is_the_server(7, &facts(&job, 5), ""), "one with a folder of its own");
        assert!(!is_the_server(7, &facts(&job, 7), ".debug"));
    }

    #[test]
    fn a_second_server_is_not_answered_however_it_was_started() {
        let started_by_a_program = Facts {
            job: None,
            serves: Some(5),
        };
        let started_with_a_folder_of_its_own = facts(&format!("application.{SERVER_BUNDLE_ID}.1.2"), 5);
        let while_no_server_runs = Facts {
            job: Some(SERVER_BUNDLE_ID.into()),
            serves: None,
        };
        for facts in [
            started_by_a_program,
            started_with_a_folder_of_its_own,
            while_no_server_runs,
        ] {
            assert!(!is_the_server(7, &facts, ""), "{facts:?}");
        }
    }

    #[test]
    fn a_server_started_past_launchd_is_not_answered_even_at_the_socket() {
        let facts = Facts {
            job: None,
            serves: Some(7),
        };
        assert!(!is_the_server(7, &facts, ""));
    }

    #[test]
    fn a_job_that_only_looks_like_the_server_is_none() {
        for job in [
            format!("{SERVER_BUNDLE_ID}.debug"),
            format!("{SERVER_BUNDLE_ID}fake"),
            format!("application.{SERVER_BUNDLE_ID}"),
            format!("application.{SERVER_BUNDLE_ID}."),
            format!("application.{SERVER_BUNDLE_ID}.debug.1.2"),
            format!("application.{SERVER_BUNDLE_ID}.90134413-60CD-4608-B726-D357023E09FB"),
            format!("application.{SERVER_BUNDLE_ID}.1.2.90134413-60CD-4608-B726"),
            format!("application.{SERVER_BUNDLE_ID}.1.2.90134413-60CD-4608-B726-D357023E09FZ"),
            format!("application.{SERVER_BUNDLE_ID}.90134413-60CD-4608-B726-D357023E09FB.1.2"),
            format!("com.evil.{SERVER_BUNDLE_ID}"),
        ] {
            assert!(!is_the_server(7, &facts(&job, 7), ""), "{job}");
        }
    }

    #[test]
    fn a_test_is_no_job_of_launchds() {
        assert_eq!(job_of(std::process::id()), None);
    }
}
