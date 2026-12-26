use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use super::*;

/// A keychain in memory, which can be `locked` as the iPhone's is before the first unlock.
#[derive(Default)]
struct Memory {
    items: RefCell<BTreeMap<String, Vec<u8>>>,
    locked: Cell<bool>,
    /// Takes nothing new.
    full: Cell<bool>,
}

impl Memory {
    fn with(items: &[(&str, &[u8])]) -> Memory {
        let memory = Memory::default();
        for (account, data) in items {
            memory.save(account, data).unwrap();
        }
        memory
    }

    fn item(&self, account: &str) -> Option<Vec<u8>> {
        self.items.borrow().get(account).cloned()
    }

    fn open(&self, writes: bool) -> io::Result<()> {
        if self.locked.get() || writes && self.full.get() {
            return Err(io::Error::other("keychain status -25308"));
        }
        Ok(())
    }
}

impl Store for Memory {
    fn load(&self, account: &str) -> io::Result<Option<Vec<u8>>> {
        self.open(false)?;
        Ok(self.item(account))
    }

    fn save(&self, account: &str, data: &[u8]) -> io::Result<()> {
        self.open(true)?;
        self.items.borrow_mut().insert(account.to_owned(), data.to_vec());
        Ok(())
    }

    fn clear(&self, account: &str) -> io::Result<()> {
        self.open(true)?;
        self.items.borrow_mut().remove(account);
        Ok(())
    }
}

fn server(mark: u8) -> Server {
    super::super::tests::server("box", mark)
}

#[test]
fn a_keychain_that_cannot_be_read_is_an_error_and_keeps_what_it_holds() {
    let store = Memory::default();
    let mine = identity(&store, 1000, &[]).unwrap();
    change(&store, |_| Some(vec![server(1)])).unwrap();
    change_ids(&store, |ids| ids.with_records(&[])).unwrap();
    let before = store.items.borrow().clone();

    store.locked.set(true);
    assert!(servers(&store).is_err());
    assert!(ids(&store).is_err());
    assert!(identity(&store, 1000, &[]).is_err(), "no second identity");
    assert!(change(&store, |_| panic!("nothing was read")).is_err());
    assert!(change_ids(&store, |_| panic!("nothing was read")).is_err());
    store.locked.set(false);
    assert_eq!(*store.items.borrow(), before);
    assert_eq!(identity(&store, 1000, &[]).unwrap(), mine);
}

#[test]
fn what_is_damaged_is_put_aside_and_the_app_goes_on() {
    let damaged: &[u8] = b"[{\"name\":\"box\xff";
    let store = Memory::with(&[(SERVERS, damaged), (IDENTITY, damaged), (IDS, damaged)]);
    assert_eq!(servers(&store).unwrap(), []);
    assert_eq!(ids(&store).unwrap(), Ids::default());
    let mine = identity(&store, 1000, &[]).unwrap();
    for account in [SERVERS, IDENTITY, IDS] {
        assert_eq!(store.item(&aside(account)).as_deref(), Some(damaged), "{account}");
    }
    assert!(change(&store, |servers| Some([servers, &[server(1)]].concat())).unwrap());
    assert_eq!(servers(&store).unwrap(), [server(1)]);
    assert_eq!(identity(&store, 1001, &[]).unwrap(), mine);
    assert_eq!(
        store.item(&aside(SERVERS)).as_deref(),
        Some(damaged),
        "what was put aside stays"
    );
}

#[test]
fn servers_lost_with_damaged_data_are_told_of_until_the_user_heard_and_knows_a_server_again() {
    let store = Memory::with(&[(SERVERS, b"[{\"key\":\"secret")]);
    assert!(pairings(&store).unwrap().lost, "the read that finds the damage says so");
    assert!(pairings(&store).unwrap().lost, "and so does the next launch");
    assert!(!heard(&store, false).unwrap(), "no server is left to use");
    assert!(pairings(&store).unwrap().lost);

    change(&store, |_| Some(vec![server(1)])).unwrap();
    let handed = pairings(&store).unwrap();
    assert!(handed.lost, "a Mac handed one on, another may still be missing");
    assert_eq!(handed.servers, [server(1)]);
    assert!(heard(&store, false).unwrap());
    assert!(!pairings(&store).unwrap().lost);
    assert!(store.item(&aside(SERVERS)).is_some(), "what was put aside stays");
}

#[test]
fn pairing_a_server_again_by_hand_settles_the_loss() {
    let store = Memory::with(&[(SERVERS, b"{")]);
    change(&store, |servers| Some([servers, &[server(1)]].concat())).unwrap();
    assert!(pairings(&store).unwrap().lost);
    assert!(heard(&store, true).unwrap());
    assert!(!pairings(&store).unwrap().lost);
}

#[test]
fn only_damaged_servers_count_as_lost() {
    let store = Memory::with(&[(IDENTITY, b"{"), (IDS, b"{")]);
    identity(&store, 1000, &[]).unwrap();
    ids(&store).unwrap();
    assert!(!pairings(&store).unwrap().lost, "nothing was paired yet");
    store.locked.set(true);
    assert!(pairings(&store).is_err());
    assert!(heard(&store, false).is_err());
}

#[test]
fn damage_that_cannot_be_put_aside_is_not_written_over() {
    let store = Memory::with(&[(SERVERS, b"{"), (IDENTITY, b"{")]);
    store.full.set(true);
    assert!(servers(&store).is_err());
    assert!(change(&store, |_| panic!("nothing was read")).is_err());
    assert!(identity(&store, 1000, &[]).is_err());
    assert_eq!(store.item(SERVERS).as_deref(), Some(&b"{"[..]));
    assert_eq!(store.item(IDENTITY).as_deref(), Some(&b"{"[..]));
}
