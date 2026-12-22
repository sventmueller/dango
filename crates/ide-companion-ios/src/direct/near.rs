//! Which of a server's addresses lie in the network the iPhone is in: whatever goes the direct way goes there first, as
//! the local network needs no Tailscale and is the shortest way (E499).

use std::net::{SocketAddr, TcpStream};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// How long an address in the local network may take to answer; away from home every new connection waits as long.
const NEAR: Duration = Duration::from_millis(250);

/// `addresses` with those in private networks that answer now first, and those that do not last.
pub(super) fn first(addresses: Vec<String>) -> Vec<String> {
    let private: Vec<SocketAddr> = (addresses.iter())
        .filter_map(|address| address.parse().ok())
        .filter(|address: &SocketAddr| ide_companion::is_private(address.ip()))
        .collect();
    if private.is_empty() || addresses.len() == 1 {
        return addresses;
    }
    let near = answering(&private);
    let rank = |address: &String| match address.parse::<SocketAddr>() {
        Ok(address) if near == Some(address) => 0,
        Ok(address) if private.contains(&address) => 2,
        _ => 1,
    };
    let mut addresses = addresses;
    addresses.sort_by_key(rank);
    addresses
}

/// The first of `addresses` that takes a connection within [`NEAR`].
fn answering(addresses: &[SocketAddr]) -> Option<SocketAddr> {
    let (tell, told) = channel();
    for &address in addresses {
        let tell = tell.clone();
        let tried = std::thread::Builder::new().name("near".into()).spawn(move || {
            if TcpStream::connect_timeout(&address, NEAR).is_ok() {
                let _ = tell.send(address);
            }
        });
        if let Err(why) = tried {
            eprintln!("companion: no thread to look for {address}: {why}");
        }
    }
    drop(tell);
    let until = Instant::now() + NEAR;
    told.recv_timeout(until.saturating_duration_since(Instant::now())).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_outside_private_networks_keep_their_order() {
        let all: Vec<String> = ["mac.tail1.ts.net:1", "100.64.0.1:1"].map(str::to_owned).into();
        assert_eq!(first(all.clone()), all);
    }

    #[test]
    fn what_takes_no_connection_does_not_answer() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let open = listener.local_addr().unwrap();
        assert_eq!(answering(&[open]), Some(open));
        drop(listener);
        assert_eq!(answering(&[open]), None);
    }
}
