//! Segment table of a running download.
//!
//! No lock on the hot path: per-part progress is atomic. The mutex is taken only at part
//! boundaries (claim, split). During a split the owner may write up to one chunk past the cut;
//! that is harmless because both connections write the same bytes at the same offsets (the
//! source is validated with `If-Range`) and the writer clamps progress to the part's end.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicU64, Ordering},
};

use super::planner::choose_split;
use crate::domain::{ByteRange, SegmentView};

/// Live state of one part.
#[derive(Debug)]
pub struct Slot {
    /// Where the part began; fixed for its lifetime (for the progress view).
    pub(crate) start: u64,
    /// Last offset the owner received from the network (not necessarily written).
    pub(crate) fetched: AtomicU64,
    /// Last offset written to disk; checkpoints use this.
    pub(crate) written: AtomicU64,
    /// May shrink when the part is split.
    pub(crate) end: AtomicU64,
}

impl Slot {
    fn new(range: ByteRange) -> Self {
        Self {
            start: range.start,
            fetched: AtomicU64::new(range.start),
            written: AtomicU64::new(range.start),
            end: AtomicU64::new(range.end),
        }
    }

    pub(crate) fn end(&self) -> u64 {
        self.end.load(Ordering::Acquire)
    }

    fn pending(&self) -> ByteRange {
        ByteRange::new(self.fetched.load(Ordering::Acquire), self.end())
    }

    fn unwritten(&self) -> ByteRange {
        ByteRange::new(self.written.load(Ordering::Acquire), self.end())
    }
}

#[derive(Debug)]
struct Entry {
    slot: Arc<Slot>,
    owned: bool,
}

#[derive(Debug)]
pub struct SegmentTable {
    entries: Mutex<Vec<Entry>>,
    min_split: u64,
}

impl SegmentTable {
    pub fn new(ranges: impl IntoIterator<Item = ByteRange>, min_split: u64) -> Self {
        let entries = ranges
            .into_iter()
            .filter(|range| !range.is_empty())
            .map(|range| Entry {
                slot: Arc::new(Slot::new(range)),
                owned: false,
            })
            .collect();
        Self {
            entries: Mutex::new(entries),
            min_split,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Entry>> {
        // Poisoning only follows a panic; the atomics keep the data consistent, so carry on.
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns a free part, or else splits the part with most work left and returns its second half.
    pub fn claim(&self) -> Option<Arc<Slot>> {
        let mut entries = self.lock();
        if let Some(entry) = entries
            .iter_mut()
            .find(|entry| !entry.owned && !entry.slot.pending().is_empty())
        {
            entry.owned = true;
            return Some(Arc::clone(&entry.slot));
        }
        let owned: Vec<&Entry> = entries.iter().filter(|entry| entry.owned).collect();
        let split = choose_split(
            owned.iter().map(|entry| entry.slot.pending()),
            self.min_split,
        )?;
        let victim = Arc::clone(&owned[split.victim].slot);
        let old_end = victim.end.swap(split.at, Ordering::AcqRel);
        let slot = Arc::new(Slot::new(ByteRange::new(split.at, old_end)));
        entries.push(Entry {
            slot: Arc::clone(&slot),
            owned: true,
        });
        Some(slot)
    }

    /// Releases a part. Workers hand every fetched byte to the writer before releasing, so the
    /// next owner continues from `fetched`; bytes still queued for the writer are not refetched.
    pub fn release(&self, slot: &Arc<Slot>) {
        let mut entries = self.lock();
        if let Some(entry) = entries
            .iter_mut()
            .find(|entry| Arc::ptr_eq(&entry.slot, slot))
        {
            entry.owned = false;
        }
        entries.retain(|entry| entry.owned || !entry.slot.unwritten().is_empty());
    }

    /// Ranges not yet written to disk (for checkpoints).
    pub fn unwritten(&self) -> Vec<ByteRange> {
        let mut ranges: Vec<ByteRange> = self
            .lock()
            .iter()
            .map(|entry| entry.slot.unwritten())
            .filter(|range| !range.is_empty())
            .collect();
        ranges.sort_unstable_by_key(|range| range.start);
        ranges
    }

    /// Parts not fully written yet, sorted by start.
    pub fn segments(&self) -> Vec<SegmentView> {
        let mut segments: Vec<SegmentView> = self
            .lock()
            .iter()
            .filter(|entry| !entry.slot.unwritten().is_empty())
            .map(|entry| SegmentView {
                start: entry.slot.start,
                head: entry.slot.written.load(Ordering::Acquire),
                end: entry.slot.end(),
                active: entry.owned,
            })
            .collect();
        segments.sort_unstable_by_key(|segment| segment.start);
        segments
    }

    pub fn is_complete(&self) -> bool {
        self.lock()
            .iter()
            .all(|entry| entry.slot.unwritten().is_empty())
    }

    /// End of the contiguous written prefix of the file (for sequential hashing).
    pub fn contiguous_prefix(&self, size: u64) -> u64 {
        self.lock()
            .iter()
            .map(|entry| entry.slot.unwritten())
            .filter(|range| !range.is_empty())
            .map(|range| range.start)
            .min()
            .unwrap_or(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1024 * 1024;

    fn write(slot: &Slot, to: u64) {
        slot.fetched.store(to, Ordering::Release);
        slot.written.store(to, Ordering::Release);
    }

    #[test]
    fn claims_free_slots_first() {
        let table = SegmentTable::new([ByteRange::new(0, MIB), ByteRange::new(MIB, 2 * MIB)], MIB);
        let first = table.claim().unwrap();
        let second = table.claim().unwrap();
        assert_eq!(first.end(), MIB);
        assert_eq!(second.end(), 2 * MIB);
        assert!(table.claim().is_none(), "1 MiB parts must not be split");
    }

    #[test]
    fn steals_second_half_of_largest_slot() {
        let table = SegmentTable::new([ByteRange::new(0, 10 * MIB)], MIB);
        let owner = table.claim().unwrap();
        write(&owner, 2 * MIB);
        let thief = table.claim().unwrap();
        assert_eq!(owner.end(), 6 * MIB);
        assert_eq!(thief.pending(), ByteRange::new(6 * MIB, 10 * MIB));
    }

    #[test]
    fn released_unfinished_slot_is_claimed_again_from_fetched_offset() {
        let table = SegmentTable::new([ByteRange::new(0, 4 * MIB)], MIB);
        let slot = table.claim().unwrap();
        slot.written.store(MIB, Ordering::Release);
        slot.fetched.store(2 * MIB, Ordering::Release);
        table.release(&slot);
        let again = table.claim().unwrap();
        assert!(Arc::ptr_eq(&slot, &again));
        assert_eq!(again.pending(), ByteRange::new(2 * MIB, 4 * MIB));
    }

    #[test]
    fn completion_prefix_and_unwritten() {
        let table = SegmentTable::new(
            [ByteRange::new(0, 2 * MIB), ByteRange::new(2 * MIB, 4 * MIB)],
            MIB,
        );
        let first = table.claim().unwrap();
        let second = table.claim().unwrap();
        write(&second, 4 * MIB);
        write(&first, MIB);
        assert_eq!(table.contiguous_prefix(4 * MIB), MIB);
        assert_eq!(table.unwritten(), vec![ByteRange::new(MIB, 2 * MIB)]);
        assert!(!table.is_complete());
        write(&first, 2 * MIB);
        table.release(&first);
        table.release(&second);
        assert!(table.is_complete());
        assert_eq!(table.contiguous_prefix(4 * MIB), 4 * MIB);
    }
}
