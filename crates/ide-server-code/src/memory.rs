//! How much memory the machine has, and how many language servers that allows.

use std::path::Path;
use std::time::Duration;

use ide_process::Supervisor;
use ide_process::tool::Helper;

/// The most language servers that run at once, and on a machine below [`ROOMY`].
const MOST: usize = 2;
const MOST_ON_SMALL: usize = 1;
/// The bytes from which a machine holds more than one.
const ROOMY: u64 = 16_000_000_000;
/// The bytes that have to be free before one starts.
const NEEDED: u64 = 4_000_000_000;

/// How long macOS may take to tell.
const ASKING: Duration = Duration::from_secs(5);

/// The machine's memory in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    pub total: u64,
    /// What programs can still get without the system swapping.
    pub free: u64,
}

impl Memory {
    pub(crate) fn now() -> Option<Memory> {
        if cfg!(target_os = "linux") {
            let told = std::fs::read_to_string("/proc/meminfo");
            let told = ide_core::diag::unless_missing("reading the memory", Path::new("/proc/meminfo"), told)?;
            return Memory::of_meminfo(&told);
        }
        let helper = Helper {
            supervisor: Supervisor::global(),
            env: &[],
            timeout: ASKING,
            cancel: None,
        };
        let names = ["-n", "hw.memsize", "kern.memorystatus_level"];
        let told = helper
            .run(Path::new("/usr/sbin/sysctl"), &names, Path::new("/"), &mut |_| {})
            .inspect_err(|error| ide_core::diag::report("reading the memory", error))
            .ok()?;
        Memory::of_sysctl(&told.stdout)
    }

    /// Reads Linux's `/proc/meminfo`.
    fn of_meminfo(text: &str) -> Option<Memory> {
        let bytes = |name: &str| {
            let line = text.lines().find_map(|line| line.strip_prefix(name))?;
            let kilobytes: u64 = line.trim_start_matches(':').split_whitespace().next()?.parse().ok()?;
            Some(kilobytes.saturating_mul(1024))
        };
        Some(Memory {
            total: bytes("MemTotal")?,
            free: bytes("MemAvailable")?,
        })
    }

    /// Reads the bytes of memory and the percentage of it that macOS counts as available, a line each.
    fn of_sysctl(text: &str) -> Option<Memory> {
        let mut lines = text.lines().map(|line| line.trim().parse::<u64>().ok());
        let (total, percent) = (lines.next()??, lines.next()??);
        Some(Memory {
            total,
            free: total / 100 * percent.min(100),
        })
    }
}

/// How many servers may run on a machine with `memory`; one where it does not say.
pub(crate) fn most(memory: Option<Memory>) -> usize {
    if memory.is_some_and(|memory| memory.total >= ROOMY) {
        MOST
    } else {
        MOST_ON_SMALL
    }
}

/// Why no further server starts beside those that run, `running` as an agent reads them, on a machine with `memory`.
pub(crate) fn refusal(memory: Option<Memory>, running: &[String]) -> Option<String> {
    let most = most(memory);
    if running.len() >= most {
        let small = if most < MOST {
            ", as the machine has less than 16 GB of memory"
        } else {
            ""
        };
        return Some(format!(
            "No further language server starts: at most {most} may run on this server at once{small}, and now {} \
             runs. One ends five minutes after an agent last asked it. Search the text meanwhile.",
            running.join(" and ")
        ));
    }
    let free = memory?.free;
    (free < NEEDED).then(|| {
        format!(
            "No language server starts: only {:.1} GB of memory are free on this server, and one starts only while 4 \
             GB are. Search the text meanwhile.",
            free as f64 / 1e9
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    #[test]
    fn both_systems_say_how_much_there_is_and_is_free() {
        let linux = "MemTotal:       32594940 kB\nMemFree:          612340 kB\nMemAvailable:   20133412 kB\n";
        assert_eq!(
            Memory::of_meminfo(linux),
            Some(Memory {
                total: 32_594_940 * 1024,
                free: 20_133_412 * 1024
            })
        );
        assert_eq!(Memory::of_meminfo("MemTotal: 1 kB\n"), None);
        let mac = Memory::of_sysctl("17179869184\n39\n").expect("both lines");
        assert_eq!((mac.total, mac.free / GB), (17_179_869_184, 6));
        assert_eq!(Memory::of_sysctl("17179869184\n"), None);
    }

    #[test]
    fn a_small_machine_runs_one_server_and_a_full_one_starts_none() {
        let machine = |total: u64, free: u64| {
            Some(Memory {
                total: total * GB,
                free: free * GB,
            })
        };
        let one = ["gopls for /a".to_owned()];
        let two = [one[0].clone(), "rust-analyzer for /b".to_owned()];
        assert_eq!(refusal(machine(32, 8), &one), None);
        let full = refusal(machine(32, 8), &two).expect("two run");
        assert!(full.contains("at most 2") && full.contains("gopls for /a and rust-analyzer for /b"));
        let small = refusal(machine(8, 6), &one).expect("one runs");
        assert!(small.contains("at most 1") && small.contains("less than 16 GB"));
        assert_eq!(refusal(machine(8, 6), &[]), None);
        assert!(
            refusal(machine(32, 3), &[])
                .expect("too little is free")
                .contains("3.0 GB")
        );
        assert_eq!(refusal(None, &[]), None, "a machine that does not say gets one");
        assert!(refusal(None, &one).is_some());
    }
}
