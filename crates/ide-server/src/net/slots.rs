//! The places for connections that are still opening (docs/phase-32.md, E467): an address holds only a few of them, so
//! one machine cannot keep the others out, and one place stays free for a device that pairs.

use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};

use ide_core::LockIgnoringPoison;

/// How many connections open at once.
const PLACES: usize = 16;
/// How many of them one address holds at most; every ssh tunnel comes from the loopback and shares its share.
const PER_ADDRESS: usize = 4;

/// An address that holds a place, and whether it is the one kept for pairing.
type Taken = Vec<(IpAddr, bool)>;

fn locked(taken: &Mutex<Taken>) -> MutexGuard<'_, Taken> {
    taken.lock_ignoring_poison()
}

#[derive(Default)]
pub(super) struct Slots(Arc<Mutex<Taken>>);

/// A place held by one opening, free again once this is dropped.
pub(super) struct Slot {
    taken: Arc<Mutex<Taken>>,
    held: (IpAddr, bool),
}

impl Slot {
    /// Whether it is the place kept for a device that pairs.
    pub(super) fn only_pairing(&self) -> bool {
        self.held.1
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut taken = locked(&self.taken);
        if let Some(index) = taken.iter().position(|held| *held == self.held) {
            taken.swap_remove(index);
        }
    }
}

impl Slots {
    /// A place for a connection from `address`, `None` when it must go. Once all others are taken, the last one goes
    /// to an address that holds none, while a device may pair at all (`pairing`).
    pub(super) fn take(&self, address: IpAddr, pairing: bool) -> Option<Slot> {
        let address = one_loopback(address);
        let mut taken = locked(&self.0);
        let own = taken.iter().filter(|(held, _)| *held == address).count();
        let others = taken.iter().filter(|(_, kept)| !kept).count();
        let kept = if own < PER_ADDRESS && others < PLACES - 1 {
            false
        } else if own == 0 && pairing && taken.len() < PLACES {
            true
        } else {
            return None;
        };
        taken.push((address, kept));
        Some(Slot {
            taken: Arc::clone(&self.0),
            held: (address, kept),
        })
    }
}

/// `address` with every form of the loopback as one.
fn one_loopback(address: IpAddr) -> IpAddr {
    let address = address.to_canonical();
    if address.is_loopback() {
        IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
    } else {
        address
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(last: u8) -> IpAddr {
        IpAddr::from([100, 64, 0, last])
    }

    /// All general places, held by four addresses.
    fn full(slots: &Slots) -> Vec<Slot> {
        (0..PLACES - 1)
            .map(|index| {
                slots
                    .take(address(u8::try_from(index / PER_ADDRESS).unwrap()), false)
                    .unwrap()
            })
            .collect()
    }

    #[test]
    fn an_address_holds_a_few_places_and_leaves_the_others_alone() {
        let slots = Slots::default();
        let mut held: Vec<Slot> = (0..PER_ADDRESS)
            .map(|_| slots.take(address(1), true).unwrap())
            .collect();
        assert!(slots.take(address(1), true).is_none());
        assert!(slots.take(address(2), true).is_some());
        held.pop();
        assert!(
            slots.take(address(1), true).is_some(),
            "an ended opening frees its place"
        );
    }

    #[test]
    fn the_loopback_counts_as_one_address_in_every_form() {
        let slots = Slots::default();
        let forms = ["127.0.0.1", "127.0.0.2", "::1", "::ffff:127.0.0.1"];
        let _held: Vec<Slot> = forms
            .map(|form| slots.take(form.parse().unwrap(), false).unwrap())
            .into();
        assert!(slots.take("127.0.0.1".parse().unwrap(), true).is_none());
        let mapped = slots.take("::ffff:100.64.0.1".parse().unwrap(), false).unwrap();
        assert!(mapped.held.0 == address(1));
    }

    #[test]
    fn the_last_place_is_kept_for_a_pairing_from_an_address_that_holds_none() {
        let slots = Slots::default();
        let mut held = full(&slots);
        assert!(held.iter().all(|slot| !slot.only_pairing()));
        assert!(slots.take(address(9), false).is_none(), "no code is open");
        assert!(slots.take(address(3), true).is_none(), "an address that holds others");
        let pairing = slots.take(address(9), true).unwrap();
        assert!(pairing.only_pairing());
        assert!(slots.take(address(10), true).is_none());
        held.pop();
        assert!(!slots.take(address(10), true).unwrap().only_pairing());
        drop(pairing);
        assert!(slots.take(address(11), true).is_some());
    }
}
