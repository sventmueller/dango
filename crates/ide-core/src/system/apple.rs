//! The process table through libproc and sysctl.

use std::sync::OnceLock;

/// `PROC_PGRP_ONLY` from `<sys/proc_info.h>`, which the libc crate does not define.
const PROC_PGRP_ONLY: u32 = 2;

/// The processes of the system for several questions at once; macOS answers each cheaply, so each is asked anew.
pub struct Processes;

impl Processes {
    pub fn now() -> Processes {
        Processes
    }

    /// The members of the process group `group`.
    pub fn group_members(&self, group: i32) -> Vec<i32> {
        group_members(group)
    }

    /// The processes `parent` started that still run.
    pub fn children(&self, parent: u32) -> Vec<u32> {
        children(parent)
    }
}

pub fn group_members(group: i32) -> Vec<i32> {
    let Ok(typeinfo) = u32::try_from(group) else {
        return Vec::new();
    };
    listed(|pids| {
        let capacity = libc::c_int::try_from(std::mem::size_of_val(pids)).ok()?;
        // SAFETY: The buffer holds `capacity` bytes and outlives the call, which writes no more than that.
        let filled = unsafe { libc::proc_listpids(PROC_PGRP_ONLY, typeinfo, pids.as_mut_ptr().cast(), capacity) };
        usize::try_from(filled)
            .ok()
            .map(|bytes| bytes / size_of::<libc::pid_t>())
    })
}

/// The physical footprint reported by macOS for a live process, in bytes.
pub fn physical_footprint(pid: u32) -> Option<u64> {
    let pid = i32::try_from(pid).ok()?;
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v0>::uninit();
    // SAFETY: The requested flavor writes a rusage_info_v0 into the supplied buffer.
    let status = unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V0, usage.as_mut_ptr().cast()) };
    // SAFETY: On success the buffer contains a complete rusage_info_v0.
    (status == 0).then(|| unsafe { usage.assume_init().ri_phys_footprint })
}

/// The processes `parent` started that still run.
pub fn children(parent: u32) -> Vec<u32> {
    let Ok(parent) = libc::pid_t::try_from(parent) else {
        return Vec::new();
    };
    listed(|pids| {
        let capacity = libc::c_int::try_from(std::mem::size_of_val(pids)).ok()?;
        // SAFETY: The buffer holds `capacity` bytes and outlives the call, which writes no more than that.
        let count = unsafe { libc::proc_listchildpids(parent, pids.as_mut_ptr().cast(), capacity) };
        usize::try_from(count).ok()
    })
    .into_iter()
    .filter_map(|pid| u32::try_from(pid).ok())
    .collect()
}

/// The numbers `fill` writes into a buffer and counts, in a buffer grown until the list fits; the system fills a
/// buffer that is too small to the brim without saying more were there.
fn listed(mut fill: impl FnMut(&mut [libc::pid_t]) -> Option<usize>) -> Vec<libc::pid_t> {
    let mut pids: Vec<libc::pid_t> = vec![0; 256];
    loop {
        let Some(count) = fill(&mut pids) else {
            return Vec::new();
        };
        if count < pids.len() {
            pids.truncate(count);
            pids.retain(|&pid| pid > 0);
            return pids;
        }
        let Some(grown) = pids.len().checked_mul(4) else {
            return Vec::new();
        };
        pids.resize(grown, 0);
    }
}

/// The short name the system keeps for `pid`, as `ps` shows it without arguments.
pub fn name(pid: i32) -> Option<String> {
    let mut buffer = [0u8; 256];
    let capacity = u32::try_from(buffer.len()).ok()?;
    // SAFETY: The buffer holds `capacity` bytes and outlives the call, which writes no more than that.
    let length = unsafe { libc::proc_name(pid, buffer.as_mut_ptr().cast(), capacity) };
    let length = usize::try_from(length).ok().filter(|&n| n > 0)?;
    Some(String::from_utf8_lossy(&buffer[..length.min(buffer.len())]).into_owned())
}

/// The arguments `pid` was started with, `None` when the system does not tell (another user's process, a zombie);
/// `buffer` is the room the system writes into, which a caller asking about many processes keeps for the next.
pub fn arguments(pid: i32, buffer: &mut Vec<u8>) -> Option<Vec<String>> {
    let space = argument_space()?;
    if buffer.len() < space {
        buffer.resize(space, 0);
    }
    let size = sysctl(&mut [libc::CTL_KERN, libc::KERN_PROCARGS2, pid], &mut buffer[..space])?;
    super::parse_procargs(&buffer[..size.min(space)])
}

/// Reads the value `mib` names into `out`; how many bytes it took, `None` when the system refused.
fn sysctl(mib: &mut [libc::c_int], out: &mut [u8]) -> Option<usize> {
    let names = libc::c_uint::try_from(mib.len()).ok()?;
    let mut size = out.len();
    // SAFETY: mib holds `names` integers, `out` holds `size` bytes and sysctl writes no more than that into it.
    let status = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            names,
            out.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0).then_some(size)
}

/// The most bytes a process's arguments and environment take, which is what `KERN_PROCARGS2` needs room for.
fn argument_space() -> Option<usize> {
    static SPACE: OnceLock<Option<usize>> = OnceLock::new();
    *SPACE.get_or_init(|| {
        let mut value = [0u8; size_of::<libc::c_int>()];
        sysctl(&mut [libc::CTL_KERN, libc::KERN_ARGMAX], &mut value)?;
        usize::try_from(libc::c_int::from_ne_bytes(value)).ok()
    })
}

/// The working directory of `pid`, where the system tells (not for another user's process).
pub fn working_directory(pid: i32) -> Option<std::path::PathBuf> {
    let mut info = std::mem::MaybeUninit::<libc::proc_vnodepathinfo>::zeroed();
    let size = i32::try_from(size_of::<libc::proc_vnodepathinfo>()).ok()?;
    // SAFETY: The buffer holds one `proc_vnodepathinfo` of `size` bytes, which the call fills at most.
    let read = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDVNODEPATHINFO, 0, info.as_mut_ptr().cast(), size) };
    if read != size {
        return None;
    }
    // SAFETY: The whole structure was written by proc_pidinfo, and a zeroed one is valid as well.
    let info = unsafe { info.assume_init() };
    let path = &info.pvi_cdir.vip_path;
    let bytes: Vec<u8> = path
        .as_flattened()
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c.cast_unsigned())
        .collect();
    (!bytes.is_empty())
        .then(|| std::path::PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(bytes)))
}

/// When `pid` started, in microseconds since 1970, which together with the number names one process for good: the
/// system hands a number out again, but not with the same start.
pub fn start_time(pid: u32) -> Option<u64> {
    let info = bsd_info(pid)?;
    info.pbi_start_tvsec
        .checked_mul(1_000_000)?
        .checked_add(info.pbi_start_tvusec)
}

/// What the system keeps about `pid`.
pub fn status(pid: u32) -> Option<super::Status> {
    let info = bsd_info(pid)?;
    Some(super::Status {
        started: info
            .pbi_start_tvsec
            .checked_mul(1_000_000)?
            .checked_add(info.pbi_start_tvusec)?,
        parent: info.pbi_ppid,
        group: info.pbi_pgid,
        zombie: info.pbi_status == libc::SZOMB,
        stopped: info.pbi_status == libc::SSTOP,
    })
}

/// The BSD info of `pid`, when the system gives all of it.
fn bsd_info(pid: u32) -> Option<libc::proc_bsdinfo> {
    let pid = libc::c_int::try_from(pid).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    let size = libc::c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: The buffer holds one `proc_bsdinfo` of `size` bytes, which the call fills at most.
    let read = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) };
    if read != size {
        return None;
    }
    // SAFETY: The whole structure was written by proc_pidinfo, and a zeroed one is valid as well.
    Some(unsafe { info.assume_init() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_longer_than_the_first_buffer_comes_whole() {
        let all: Vec<libc::pid_t> = (1..=1000).collect();
        let mut calls = 0;
        let whole = listed(|pids| {
            calls += 1;
            let n = pids.len().min(all.len());
            pids[..n].copy_from_slice(&all[..n]);
            Some(n)
        });
        assert_eq!(whole, all);
        assert_eq!(
            calls, 2,
            "a full first buffer of 256, then one of 1024 with room to spare"
        );
        assert!(listed(|_| None).is_empty());
    }
}
