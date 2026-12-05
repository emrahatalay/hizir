//! Segment planning: which connection downloads which byte range. Pure functions, no I/O.

use crate::domain::ByteRange;

/// Parts below this size are not split: opening a connection would cost more than it gains.
pub const MIN_SPLIT: u64 = 1024 * 1024;

/// Split points are aligned to this boundary so writes land on page boundaries.
const SPLIT_ALIGNMENT: u64 = 64 * 1024;

/// Initial plan: splits `size` bytes into at most `connections` equal parts, none smaller
/// than `min_split` (a file smaller than `min_split` gets one part).
pub fn initial_plan(size: u64, connections: u16, min_split: u64) -> Vec<ByteRange> {
    if size == 0 {
        return Vec::new();
    }
    let max_parts = (size / min_split.max(1)).max(1);
    let parts = u64::from(connections.max(1)).min(max_parts);
    let base = size / parts;
    let extra = size % parts;
    let mut start = 0;
    (0..parts)
        .map(|index| {
            let length = base + u64::from(index < extra);
            let range = ByteRange::new(start, start + length);
            start += length;
            range
        })
        .collect()
}

/// Dynamic split decision: the part at index `victim` is cut at `at`, and
/// `[at, old_end)` moves to a new connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Split {
    pub victim: usize,
    pub at: u64,
}

/// Picks the part with the most work left and splits it in the middle. `pending[i]` is the
/// not yet fetched rest of part i. No split below `2 * min_split`, so both halves keep at
/// least `min_split`.
pub fn choose_split(pending: impl IntoIterator<Item = ByteRange>, min_split: u64) -> Option<Split> {
    let (victim, range) = pending
        .into_iter()
        .enumerate()
        .filter(|(_, range)| range.is_bounded())
        .max_by_key(|(_, range)| range.len())?;
    if range.len() < min_split.saturating_mul(2) {
        return None;
    }
    let middle = range.start + range.len() / 2;
    let aligned = middle - middle % SPLIT_ALIGNMENT;
    let at = if aligned - range.start >= min_split {
        aligned
    } else {
        middle
    };
    Some(Split { victim, at })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::UNBOUNDED;

    const MIB: u64 = 1024 * 1024;

    fn covers_exactly(plan: &[ByteRange], size: u64) -> bool {
        plan.first().is_some_and(|r| r.start == 0)
            && plan.last().is_some_and(|r| r.end == size)
            && plan.windows(2).all(|pair| pair[0].end == pair[1].start)
    }

    #[test]
    fn plan_splits_evenly_and_covers_file() {
        let plan = initial_plan(100 * MIB + 3, 8, MIB);
        assert_eq!(plan.len(), 8);
        assert!(covers_exactly(&plan, 100 * MIB + 3));
        let lengths: Vec<u64> = plan.iter().map(|r| r.len()).collect();
        assert!(lengths.iter().max().unwrap() - lengths.iter().min().unwrap() <= 1);
    }

    #[test]
    fn small_files_get_fewer_parts() {
        assert_eq!(initial_plan(3 * MIB, 8, MIB).len(), 3);
        assert_eq!(initial_plan(10, 8, MIB), vec![ByteRange::new(0, 10)]);
        assert_eq!(initial_plan(0, 8, MIB), Vec::new());
    }

    #[test]
    fn zero_connections_means_one() {
        assert_eq!(initial_plan(10 * MIB, 0, MIB).len(), 1);
    }

    #[test]
    fn splits_the_largest_pending_part_in_the_middle() {
        let pending = [
            ByteRange::new(0, 4 * MIB),
            ByteRange::new(10 * MIB, 30 * MIB),
        ];
        let split = choose_split(pending, MIB).unwrap();
        assert_eq!(split.victim, 1);
        assert_eq!(split.at, 20 * MIB);
    }

    #[test]
    fn split_point_is_aligned_and_leaves_min_on_both_sides() {
        let pending = [ByteRange::new(12_345, 12_345 + 5 * MIB)];
        let split = choose_split(pending, MIB).unwrap();
        assert_eq!(split.at % SPLIT_ALIGNMENT, 0);
        assert!(split.at - 12_345 >= MIB);
        assert!(12_345 + 5 * MIB - split.at >= MIB);
    }

    #[test]
    fn does_not_split_below_minimum() {
        assert_eq!(choose_split([ByteRange::new(0, 2 * MIB - 1)], MIB), None);
        assert!(choose_split([ByteRange::new(0, 2 * MIB)], MIB).is_some());
        assert_eq!(choose_split([], MIB), None);
    }

    #[test]
    fn never_splits_unbounded_streams() {
        assert_eq!(choose_split([ByteRange::new(0, UNBOUNDED)], MIB), None);
    }
}
