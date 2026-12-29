//! Translation of the nondiscardable local handle paths in WIN31/CORE/KERNEL.
//!
//! The original entries overlay a free-list link and a block address. Encode
//! that union as an enum and let Rust borrows enforce the lifetime of a lock.
//! No application can retain a raw pointer while a table block is relocated.

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

/// LINTERF.ASM: LocalInit sets hi_hdelta to 32.
const DELTA: usize = 32;

/// An allocation identity. Serial numbers protect against a delayed message
/// dereferencing a freed slot after reuse or in a different task's table.
/// The Win16 original used an offset alone, relative to the current heap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Handle {
    slot: usize,
    serial: NonZeroU64,
}

fn next_serial() -> NonZeroU64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let n = NEXT
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .expect("handle identity space exhausted");
    NonZeroU64::new(n).unwrap()
}

enum Entry<T> {
    Free(Option<usize>),
    Live(NonZeroU64, T),
}

pub struct HandleTable<T> {
    entries: Vec<Entry<T>>,
    free: Option<usize>,
    count: usize,
}

impl<T> Default for HandleTable<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            free: None,
            count: 0,
        }
    }
}

impl<T> HandleTable<T> {
    /// LINTERF.ASM lhexpand + HANDLE.ASM hthread. A block has DELTA
    /// consecutive links ending with a null link. The block's position in
    /// the vector takes the place of the old block header and trailer.
    fn expand(&mut self) {
        debug_assert!(self.free.is_none());
        let first = self.entries.len();
        let end = first + DELTA;
        self.entries
            .extend((first..end).map(|i| Entry::Free((i + 1 < end).then_some(i + 1))));
        self.free = Some(first);
    }

    /// LHANDLE.ASM halloc. Only expand when the free chain is exhausted.
    pub fn insert(&mut self, value: T) -> Handle {
        if self.free.is_none() {
            self.expand();
        }
        let slot = self.free.unwrap();
        let Entry::Free(next) = self.entries[slot] else {
            unreachable!("live handle in free chain")
        };
        let serial = next_serial();
        self.entries[slot] = Entry::Live(serial, value);
        self.free = next;
        self.count += 1;
        Handle { slot, serial }
    }

    /// LHANDLE.ASM lhdref. Free entries have no object to dereference.
    pub fn get(&self, h: Handle) -> Option<&T> {
        match self.entries.get(h.slot)? {
            Entry::Live(serial, object) if *serial == h.serial => Some(object),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, h: Handle) -> Option<&mut T> {
        match self.entries.get_mut(h.slot)? {
            Entry::Live(serial, object) if *serial == h.serial => Some(object),
            _ => None,
        }
    }

    /// LHANDLE.ASM lhfree. A repeated free must leave the chain unchanged.
    pub fn remove(&mut self, h: Handle) -> Option<T> {
        self.get(h)?;
        let old = std::mem::replace(&mut self.entries[h.slot], Entry::Free(self.free));
        self.free = Some(h.slot);
        self.count -= 1;
        match old {
            Entry::Live(_, object) => Some(object),
            Entry::Free(_) => unreachable!(),
        }
    }

    /// LHANDLE.ASM henum at discard level zero: newest block first,
    /// ascending within each block. Unallocated entries are skipped.
    pub fn handles(&self) -> impl Iterator<Item = Handle> + '_ {
        self.entries
            .chunks_exact(DELTA)
            .enumerate()
            .rev()
            .flat_map(|(block, entries)| {
                entries
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, entry)| match entry {
                        Entry::Free(_) => None,
                        Entry::Live(serial, _) => Some(Handle {
                            slot: block * DELTA + index,
                            serial: *serial,
                        }),
                    })
            })
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hthread_and_henum_preserve_win31_block_order() {
        let mut t = HandleTable::default();
        assert!(t.is_empty());
        let hs: Vec<_> = (0..66).map(|i| t.insert(i)).collect();
        assert_eq!(t.entries.len(), 96);
        for (i, h) in hs.iter().enumerate() {
            assert_eq!(i, h.slot);
        }
        t.remove(hs[6]);
        t.remove(hs[32]);
        let order = t.handles().map(|h| *t.get(h).unwrap()).collect::<Vec<_>>();
        let expected = (64..66)
            .chain(33..64)
            .chain(0..6)
            .chain(7..32)
            .collect::<Vec<_>>();
        assert_eq!(order, expected);
        assert_eq!(t.len(), 64);
    }

    #[test]
    fn lhfree_is_lifo_and_double_free_does_not_corrupt_the_chain() {
        let mut t = HandleTable::default();
        let first = t.insert("first");
        let second = t.insert("second");
        assert_eq!(t.remove(first), Some("first"));
        assert_eq!(t.remove(first), None);
        assert_eq!(t.remove(second), Some("second"));
        assert!(t.is_empty());
        let a = t.insert("a");
        let b = t.insert("b");
        assert_eq!(a.slot, second.slot);
        assert_eq!(b.slot, first.slot);
        assert_eq!(t.insert("c").slot, 2);
        assert_eq!(t.get_mut(first), None);
        assert_eq!(t.remove(second), None);
        *t.get_mut(b).unwrap() = "updated";
        assert_eq!(t.get(b), Some(&"updated"));
    }

    #[test]
    fn handles_are_scoped_to_lifetime_and_heap() {
        let mut t1 = HandleTable::default();
        let mut t2 = HandleTable::default();
        let a = t1.insert(42);
        let b = t2.insert(43);
        assert_ne!(a, b);
        assert_eq!(t1.get(b), None);
        assert_eq!(t2.get(a), None);
        assert_eq!(t1.remove(a), Some(42));
        for i in 0..2000 {
            let h = t1.insert(i);
            assert_eq!(t1.get(a), None);
            assert_eq!(t1.remove(h), Some(i));
        }
    }
}
