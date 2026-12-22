//! The name a machine goes by in its network, as the system's resolver knows it.

use std::ffi::CStr;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The name the system's resolver gives `address`, `None` where it has none; it may take the resolver's time-out.
pub fn host_name(address: IpAddr) -> Option<String> {
    match address {
        IpAddr::V4(v4) => name_of(&raw_v4(v4)),
        IpAddr::V6(v6) => name_of(&raw_v6(v6)),
    }
}

/// A socket address as the system lays it out.
trait Raw {}

impl Raw for libc::sockaddr_in {}
impl Raw for libc::sockaddr_in6 {}

fn name_of<A: Raw>(address: &A) -> Option<String> {
    let mut host = [0u8; 1025];
    // SAFETY: `address` is a whole socket address of its family, of the length given, and `host` is written up to its
    // own.
    let failed = unsafe {
        libc::getnameinfo(
            std::ptr::from_ref(address).cast(),
            libc::socklen_t::try_from(size_of::<A>()).ok()?,
            host.as_mut_ptr().cast(),
            libc::socklen_t::try_from(host.len()).ok()?,
            std::ptr::null_mut(),
            0,
            libc::NI_NAMEREQD,
        )
    };
    if failed != 0 {
        return None;
    }
    let name = CStr::from_bytes_until_nul(&host).ok()?.to_str().ok()?;
    Some(name.trim_end_matches('.').to_owned())
}

fn raw_v4(address: Ipv4Addr) -> libc::sockaddr_in {
    libc::sockaddr_in {
        #[cfg(target_vendor = "apple")]
        sin_len: u8::try_from(size_of::<libc::sockaddr_in>()).unwrap_or_default(),
        sin_family: libc::sa_family_t::try_from(libc::AF_INET).unwrap_or_default(),
        sin_port: 0,
        sin_addr: libc::in_addr {
            s_addr: u32::from(address).to_be(),
        },
        sin_zero: [0; 8],
    }
}

fn raw_v6(address: Ipv6Addr) -> libc::sockaddr_in6 {
    libc::sockaddr_in6 {
        #[cfg(target_vendor = "apple")]
        sin6_len: u8::try_from(size_of::<libc::sockaddr_in6>()).unwrap_or_default(),
        sin6_family: libc::sa_family_t::try_from(libc::AF_INET6).unwrap_or_default(),
        sin6_port: 0,
        sin6_flowinfo: 0,
        sin6_addr: libc::in6_addr {
            s6_addr: address.octets(),
        },
        sin6_scope_id: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loopback_has_the_name_every_machine_gives_it() {
        assert_eq!(host_name(Ipv4Addr::LOCALHOST.into()).as_deref(), Some("localhost"));
    }
}
