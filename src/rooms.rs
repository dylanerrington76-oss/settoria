//! The rooms: one table for each room code, each behind a lock of its own.
//!
//! The server keeps `Arc<Mutex<HashMap<RoomCode, Arc<Mutex<Room>>>>>`. The outer lock guards only the *list* of rooms
//! (finding one, opening one, removing one) and is held for a moment; a game is played under the lock of its own room,
//! so a busy game never makes another wait.
//!
//! **Lock order: the list, then a room. Never ask this module for anything while holding a room's lock.** The only code
//! that holds both is `close_if_abandoned`, and it takes them in that order.
//!
//! This file knows nothing about what a room is: it is generic over `Table`, which is what lets it be tested on its own.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Letters in a room code. Short enough to read out over a call.
pub const CODE_LEN: usize = 4;

/// The letters a code is made of: A to Z without I and O, which are too easily taken for 1 and 0.
/// (`web/src/roomStore.ts` has the same list.)
const LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";

/// The most rooms open at once. Every room holds a lobby, maybe a game and a clock, all in memory, and anyone who can
/// reach the server can open one, so there has to be an end to it.
pub const MAX_ROOMS: usize = 200;

/// How many codes are tried before giving up on finding a free one (there are 24^4, so this is never reached unless
/// the list is nearly full, which `MAX_ROOMS` prevents).
const CODE_TRIES: usize = 50;

/// A room's short code: `CODE_LEN` capital letters.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RoomCode(String);

impl RoomCode {
    /// The code a person typed or a link carried: surrounding spaces and the case are ignored. `None` if it isn't
    /// one, which is how a room that could never exist gets the same answer as one that has closed.
    pub fn parse(text: &str) -> Option<RoomCode> {
        let code = text.trim().to_ascii_uppercase();
        let good = code.len() == CODE_LEN && code.bytes().all(|b| LETTERS.contains(&b));
        good.then(|| RoomCode(code))
    }

    /// A random code. `below(n)` must give a number from 0 to n - 1 (the caller brings the random numbers, so this file
    /// needs no crate for them).
    pub fn random(mut below: impl FnMut(usize) -> usize) -> RoomCode {
        RoomCode((0..CODE_LEN).map(|_| LETTERS[below(LETTERS.len()) % LETTERS.len()] as char).collect())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RoomCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What the list needs to know about a room.
pub trait Table {
    /// Is nobody left at this table? (No person is connected. Computer players don't count: they can't keep a table
    /// alive.)
    fn is_abandoned(&self) -> bool;

    /// The room has been taken off the list. Whoever still holds it (a socket that looked it up a moment ago, the
    /// room's clock) finds out from this and lets go.
    fn close(&mut self);
}

/// Why a room could not be opened.
#[derive(Debug, PartialEq, Eq)]
pub enum CreateError {
    /// `MAX_ROOMS` rooms are open.
    Full,
    /// No unused code turned up (not expected).
    NoFreeCode,
}

/// The rooms that are open, by code. Cloning it gives another handle to the same list.
pub struct Rooms<R> {
    list: Arc<Mutex<HashMap<RoomCode, Arc<Mutex<R>>>>>,
}

impl<R> Clone for Rooms<R> {
    fn clone(&self) -> Self {
        Rooms { list: Arc::clone(&self.list) }
    }
}

impl<R> Default for Rooms<R> {
    fn default() -> Self {
        Rooms { list: Arc::new(Mutex::new(HashMap::new())) }
    }
}

impl<R: Table> Rooms<R> {
    /// The list. Nothing done under this lock can panic, so a poisoned lock still holds a sound list.
    fn locked(&self) -> MutexGuard<'_, HashMap<RoomCode, Arc<Mutex<R>>>> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The room with this code, if it is open. Only the list is locked, and not for long: the room itself isn't, so
    /// asking after a room never waits for its game.
    pub fn get(&self, code: &RoomCode) -> Option<Arc<Mutex<R>>> {
        self.locked().get(code).cloned()
    }

    /// Every room that is open, with its code, in no particular order. The list is locked only while it is copied (not
    /// while the rooms are looked at), so a caller that goes on to lock the rooms one by one never holds up the list.
    pub fn snapshot(&self) -> Vec<(RoomCode, Arc<Mutex<R>>)> {
        self.locked().iter().map(|(code, room)| (code.clone(), Arc::clone(room))).collect()
    }

    /// How many rooms are open.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.locked().len()
    }

    /// Open `room` under a code that nobody has. `next_code` supplies codes to try (random ones, in the server).
    pub fn create(&self, room: R, mut next_code: impl FnMut() -> RoomCode) -> Result<(RoomCode, Arc<Mutex<R>>), CreateError> {
        let mut list = self.locked();
        if list.len() >= MAX_ROOMS {
            return Err(CreateError::Full);
        }
        for _ in 0..CODE_TRIES {
            let code = next_code();
            if !list.contains_key(&code) {
                let shared = Arc::new(Mutex::new(room));
                list.insert(code.clone(), Arc::clone(&shared));
                return Ok((code, shared));
            }
        }
        Err(CreateError::NoFreeCode)
    }

    /// Take the room off the list if nobody is left in it, and close it. Returns whether it did.
    ///
    /// Called when a connection ends, after the room has been told. `room` is the room the caller holds: if the list now
    /// has a different room under `code` (this one closed and the code was reused) nothing is touched. The room's own
    /// lock is taken *inside* the list's, so a person joining at the same moment either gets in first (the room isn't
    /// abandoned and stays) or finds the room closed.
    pub fn close_if_abandoned(&self, code: &RoomCode, room: &Arc<Mutex<R>>) -> bool {
        let mut list = self.locked();
        match list.get(code) {
            Some(listed) if Arc::ptr_eq(listed, room) => {}
            _ => return false,
        }
        {
            let mut table = room.lock().unwrap_or_else(PoisonError::into_inner);
            if !table.is_abandoned() {
                return false;
            }
            table.close();
        }
        list.remove(code);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A room that is just whether anyone is there.
    #[derive(Default)]
    struct Stub {
        people: usize,
        closed: bool,
    }

    impl Table for Stub {
        fn is_abandoned(&self) -> bool {
            self.people == 0
        }
        fn close(&mut self) {
            self.closed = true;
        }
    }

    fn code(text: &str) -> RoomCode {
        RoomCode::parse(text).expect("a good code")
    }

    #[test]
    fn a_code_is_four_capital_letters_and_is_read_leniently() {
        assert_eq!(RoomCode::parse("ABCD").unwrap().as_str(), "ABCD");
        assert_eq!(RoomCode::parse("  abcd \n").unwrap().as_str(), "ABCD");
        assert_eq!(RoomCode::parse("wXyZ").unwrap().to_string(), "WXYZ");
        for bad in ["", "ABC", "ABCDE", "AB CD", "ABC1", "ABCI", "ABCO", "ÄBCD", "ABC\u{0301}", "ABCD/", "../.."] {
            assert!(RoomCode::parse(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn random_codes_are_good_codes_whatever_the_dice_say() {
        let mut n = 0;
        let made = RoomCode::random(|below| {
            n += 7;
            n + below * 1000 // too big on purpose
        });
        assert!(RoomCode::parse(made.as_str()).is_some(), "{made}");
        // every letter can come up, and none outside the list
        let mut seen = std::collections::HashSet::new();
        for start in 0..LETTERS.len() {
            let mut i = start;
            let c = RoomCode::random(|below| {
                i += 1;
                i % below
            });
            seen.extend(c.as_str().chars());
            assert!(RoomCode::parse(c.as_str()).is_some());
        }
        assert_eq!(seen.len(), LETTERS.len());
    }

    #[test]
    fn a_room_is_found_by_its_code_and_only_by_that() {
        let rooms: Rooms<Stub> = Rooms::default();
        let (a, room_a) = rooms.create(Stub { people: 1, closed: false }, || code("AAAA")).unwrap();
        assert_eq!(a, code("AAAA"));
        assert!(Arc::ptr_eq(&rooms.get(&code("AAAA")).unwrap(), &room_a));
        assert!(rooms.get(&code("BBBB")).is_none());
        assert_eq!(rooms.len(), 1);
        // a handle to the list is the list
        let same = rooms.clone();
        assert!(same.get(&code("AAAA")).is_some());
    }

    #[test]
    fn a_code_that_is_taken_is_not_reused_for_another_room() {
        let rooms: Rooms<Stub> = Rooms::default();
        let (first, _) = rooms.create(Stub::default(), || code("AAAA")).unwrap();
        let mut offered = vec!["AAAA", "AAAA", "CCCC"].into_iter();
        let (second, _) = rooms.create(Stub::default(), || code(offered.next().unwrap())).unwrap();
        assert_eq!((first.as_str(), second.as_str()), ("AAAA", "CCCC"));
        assert_eq!(rooms.len(), 2);
        // and if nothing free ever turns up it is an error, not a hang or an overwrite
        let stuck = rooms.create(Stub::default(), || code("AAAA"));
        assert_eq!(stuck.err(), Some(CreateError::NoFreeCode));
        assert_eq!(rooms.len(), 2);
    }

    /// The i-th code in alphabetical order, so a test can make as many different ones as it likes.
    fn nth_code(i: usize) -> RoomCode {
        let mut left = i;
        let mut digits = [0usize; CODE_LEN];
        for d in digits.iter_mut() {
            *d = left % LETTERS.len();
            left /= LETTERS.len();
        }
        let mut at = 0;
        RoomCode::random(|_| {
            at += 1;
            digits[at - 1]
        })
    }

    #[test]
    fn no_more_than_max_rooms_are_open() {
        let rooms: Rooms<Stub> = Rooms::default();
        for i in 0..MAX_ROOMS {
            rooms.create(Stub::default(), || nth_code(i)).expect("a room under the limit");
        }
        assert_eq!(rooms.len(), MAX_ROOMS);
        assert_eq!(rooms.create(Stub::default(), || nth_code(MAX_ROOMS)).err(), Some(CreateError::Full));
        assert_eq!(rooms.len(), MAX_ROOMS);
        // a room that closes makes room for another
        let (first, room) = (nth_code(0), rooms.get(&nth_code(0)).unwrap());
        assert!(rooms.close_if_abandoned(&first, &room));
        assert!(rooms.create(Stub::default(), || nth_code(MAX_ROOMS)).is_ok());
    }

    #[test]
    fn a_room_with_someone_in_it_stays() {
        let rooms: Rooms<Stub> = Rooms::default();
        let (a, room) = rooms.create(Stub { people: 1, closed: false }, || code("AAAA")).unwrap();
        assert!(!rooms.close_if_abandoned(&a, &room));
        assert!(rooms.get(&a).is_some());
        assert!(!room.lock().unwrap().closed);
    }

    #[test]
    fn an_abandoned_room_is_closed_and_taken_off_the_list() {
        let rooms: Rooms<Stub> = Rooms::default();
        let (a, room) = rooms.create(Stub { people: 1, closed: false }, || code("AAAA")).unwrap();
        let (b, other) = rooms.create(Stub { people: 1, closed: false }, || code("BBBB")).unwrap();
        room.lock().unwrap().people = 0;
        assert!(rooms.close_if_abandoned(&a, &room));
        assert!(rooms.get(&a).is_none());
        assert!(room.lock().unwrap().closed, "whoever still holds it can tell");
        // the other room is not touched, and a second call finds nothing to do
        assert!(rooms.get(&b).is_some() && !other.lock().unwrap().closed);
        assert!(!rooms.close_if_abandoned(&a, &room));
        assert_eq!(rooms.len(), 1);
    }

    #[test]
    fn a_stale_handle_does_not_close_a_newer_room_with_the_same_code() {
        let rooms: Rooms<Stub> = Rooms::default();
        let (a, old) = rooms.create(Stub::default(), || code("AAAA")).unwrap();
        assert!(rooms.close_if_abandoned(&a, &old));
        let (again, new) = rooms.create(Stub { people: 0, closed: false }, || code("AAAA")).unwrap();
        assert_eq!(again, a);
        // `old` is gone; asking about it must not take `new` away, even though `new` is empty too
        assert!(!rooms.close_if_abandoned(&a, &old));
        assert!(rooms.get(&a).is_some() && !new.lock().unwrap().closed);
    }

    #[test]
    fn rooms_have_locks_of_their_own() {
        let rooms: Rooms<Stub> = Rooms::default();
        let (a, room_a) = rooms.create(Stub { people: 1, closed: false }, || code("AAAA")).unwrap();
        let (b, room_b) = rooms.create(Stub { people: 1, closed: false }, || code("BBBB")).unwrap();
        let _busy = room_a.lock().unwrap();
        // the busy game holds nothing but its own lock: another room, and the list itself, are free
        assert!(room_b.try_lock().is_ok());
        assert!(rooms.get(&a).is_some());
        assert!(rooms.get(&b).is_some());
        assert!(rooms.create(Stub::default(), || code("CCCC")).is_ok());
    }

    #[test]
    fn a_room_that_panicked_can_still_be_removed() {
        let rooms: Rooms<Stub> = Rooms::default();
        let (a, room) = rooms.create(Stub::default(), || code("AAAA")).unwrap();
        let held = Arc::clone(&room);
        let _ = std::thread::spawn(move || {
            let _guard = held.lock().unwrap();
            panic!("a bug in one game");
        })
        .join();
        assert!(room.is_poisoned());
        assert!(rooms.close_if_abandoned(&a, &room), "the list and the other rooms don't care");
        assert!(rooms.get(&a).is_none());
    }
}
