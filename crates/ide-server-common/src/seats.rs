//! The connections a listener serves at once: a seat is taken before a connection gets a thread of its own and given
//! back when its conversation ends, so a flood of connections cannot start threads without end.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The seats of one listener.
pub struct Seats {
    taken: Arc<AtomicUsize>,
    most: usize,
}

/// One connection's seat, given back when it is dropped.
#[derive(Debug)]
pub struct Seat(Arc<AtomicUsize>);

impl Seats {
    /// Seats for at most `most` connections at once.
    pub fn new(most: usize) -> Seats {
        Seats {
            taken: Arc::new(AtomicUsize::new(0)),
            most,
        }
    }

    /// A seat for one more connection, `None` while every seat is taken.
    pub fn take(&self) -> Option<Seat> {
        let taken = self.taken.try_update(Ordering::AcqRel, Ordering::Acquire, |taken| {
            (taken < self.most).then_some(taken + 1)
        });
        taken.ok().map(|_| Seat(Arc::clone(&self.taken)))
    }

    /// How many connections hold a seat now.
    pub fn taken(&self) -> usize {
        self.taken.load(Ordering::Acquire)
    }

    /// How many connections are served at once at most.
    pub fn most(&self) -> usize {
        self.most
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listener_seats_no_more_than_its_most_and_a_seat_given_back_is_free_again() {
        let seats = Seats::new(2);
        let first = seats.take().expect("a free seat");
        let second = seats.take().expect("a second free seat");
        assert!(seats.take().is_none(), "every seat is taken");
        assert_eq!(seats.taken(), 2);
        drop(first);
        assert_eq!(seats.taken(), 1);
        let third = seats.take().expect("the seat given back");
        assert!(seats.take().is_none());
        drop((second, third));
        assert_eq!(seats.taken(), 0);
    }

    #[test]
    fn a_seat_outlives_its_listener() {
        let seats = Seats::new(1);
        let seat = seats.take().expect("a free seat");
        drop(seats);
        drop(seat);
    }

    #[test]
    fn seats_taken_from_many_threads_never_exceed_the_most() {
        let seats = Arc::new(Seats::new(8));
        let held: Vec<Option<Seat>> = std::thread::scope(|scope| {
            let takers: Vec<_> = (0..32)
                .map(|_| {
                    let seats = Arc::clone(&seats);
                    scope.spawn(move || seats.take())
                })
                .collect();
            takers.into_iter().map(|taker| taker.join().unwrap()).collect()
        });
        assert_eq!(held.iter().filter(|seat| seat.is_some()).count(), 8);
        assert_eq!(seats.taken(), 8);
        drop(held);
        assert_eq!(seats.taken(), 0);
    }
}
