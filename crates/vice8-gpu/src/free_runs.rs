//! First-fit search shared by the RT pools and placed buffer heaps.
use std::collections::BTreeMap;

/// A failed search learns the exact largest hole. Taking bytes can only
/// shrink that bound. Freeing a merged run must raise it before the next
/// search. A loose bound costs a scan but never changes the chosen address.
#[inline]
pub(crate) fn first(runs: &BTreeMap<u64, u64>, bound: &mut u64, need: u64) -> Option<(u64, u64)> {
    if need > *bound {
        return None;
    }
    let mut largest = 0;
    for (&at, &len) in runs {
        if len >= need {
            return Some((at, len));
        }
        largest = largest.max(len);
    }
    *bound = largest;
    None
}

#[cfg(test)]
#[test]
fn rejects_fragmented_space_until_a_large_enough_run_returns() {
    let mut runs = BTreeMap::from([(0, 3), (10, 4), (30, 2)]);
    let mut bound = 9;
    assert_eq!(first(&runs, &mut bound, 5), None);
    assert_eq!(bound, 4);
    assert_eq!(first(&runs, &mut bound, 4), Some((10, 4)));
    assert_eq!(first(&runs, &mut bound, 3), Some((0, 3)));
    runs.insert(0, 9);
    bound = bound.max(9);
    assert_eq!(first(&runs, &mut bound, 9), Some((0, 9)));
}
