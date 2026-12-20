//! Incremental BLAS page strategy inspired by Kestrel bd35fb4 (LarpCeption / Delusion).
//! Ordered snapshots of sparse address ranges. The output remains globally
//! sorted, including the last page of the u64 address space.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub(super) const SHIFT: u32 = 22;
const MASK: u64 = (1 << SHIFT) - 1;

pub(super) struct Changes {
    pages: BTreeSet<u64>,
    full: bool,
}

impl Changes {
    pub(super) const fn new() -> Self {
        Self {
            pages: BTreeSet::new(),
            full: false,
        }
    }

    /// Building the index pays for itself on dense tables with local changes.
    /// The previous flat pass counts the occupied pages without an extra scan.
    pub(super) fn incremental(&self, entries: usize, occupied: usize, current: usize) -> bool {
        !self.full
            && entries >= 4096
            && current >= 4096
            && occupied > 0
            && occupied <= entries / 64
            && self.pages.len() <= occupied / 8
    }

    pub(super) fn note(&mut self, address: u64) {
        if self.full {
            return;
        }
        self.pages.insert(address & !MASK);
        // Bound memory if a loading screen goes a long time without a TLAS.
        if self.pages.len() > 4096 {
            self.full = true;
            self.pages.clear();
        }
    }

    pub(super) fn refresh<T, P>(
        self,
        old: Option<&BTreeMap<u64, Arc<P>>>,
        source: &BTreeMap<u64, T>,
        mut collect: impl FnMut(std::collections::btree_map::Range<'_, u64, T>) -> Option<P>,
    ) -> BTreeMap<u64, Arc<P>> {
        let mut pages = BTreeMap::new();
        if let Some(old) = old.filter(|_| !self.full) {
            pages.clone_from(old);
            for start in self.pages {
                match collect(source.range(start..=(start | MASK))) {
                    Some(p) => {
                        pages.insert(start, Arc::new(p));
                    }
                    None => {
                        pages.remove(&start);
                    }
                }
            }
        } else {
            let mut last = None;
            for &address in source.keys() {
                let start = address & !MASK;
                if last != Some(start) {
                    if let Some(p) = collect(source.range(start..=(start | MASK))) {
                        pages.insert(start, Arc::new(p));
                    }
                    last = Some(start);
                }
            }
        }
        pages
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    type Row = Option<Arc<u64>>;
    fn collect(
        range: std::collections::btree_map::Range<'_, u64, Row>,
    ) -> Option<Vec<(u64, Arc<u64>)>> {
        let v: Vec<_> = range.filter_map(|(&k, v)| Some((k, v.clone()?))).collect();
        (!v.is_empty()).then_some(v)
    }

    #[test]
    fn unchanged_pages_shared_and_old_owners_retained() {
        let mut m = BTreeMap::from([
            (0, Some(Arc::new(1))),
            (MASK, Some(Arc::new(2))),
            (MASK + 1, Some(Arc::new(3))),
            (u64::MAX, Some(Arc::new(4))),
        ]);
        let old = Changes::new().refresh(None, &m, collect);
        let pin = Arc::downgrade(m[&0].as_ref().unwrap());
        m.insert(0, None);
        m.remove(&MASK);
        m.remove(&u64::MAX);
        let mut changes = Changes::new();
        for k in [0, MASK, u64::MAX] {
            changes.note(k);
        }
        let new = changes.refresh(Some(&old), &m, collect);
        assert_eq!(new.len(), 1);
        assert!(Arc::ptr_eq(&old[&(MASK + 1)], &new[&(MASK + 1)]));
        assert!(pin.upgrade().is_some());
        drop(old);
        assert!(pin.upgrade().is_none());
    }

    #[test]
    fn replacements_and_removals_match_full_snapshot() {
        let mut m = BTreeMap::new();
        let mut pages = BTreeMap::new();
        let mut seed = 41_u64;
        for generation in 0..400 {
            let mut changes = Changes::new();
            for _ in 0..64 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let key = ((seed >> 32) % 512) * (1 << 18);
                match seed >> 62 {
                    0 => {
                        m.remove(&key);
                    }
                    1 => {
                        m.insert(key, None);
                    }
                    _ => {
                        m.insert(key, Some(Arc::new(generation)));
                    }
                }
                changes.note(key);
            }
            pages = changes.refresh(Some(&pages), &m, collect);
            let actual: Vec<_> = pages.values().flat_map(|p| p.iter().cloned()).collect();
            assert_eq!(actual, collect(m.range(..)).unwrap_or_default());
        }
    }

    #[test]
    fn bounded_overflow_rebuilds_from_source() {
        let mut changes = Changes::new();
        for i in 0..4098 {
            changes.note(i << SHIFT);
        }
        assert!(changes.full);
        let m = BTreeMap::from([(1, Some(Arc::new(1)))]);
        assert_eq!(
            changes.refresh(Some(&BTreeMap::new()), &m, collect).len(),
            1
        );
    }
}

#[test]
fn narrow_updates_only_on_dense_tables() {
    let mut dirty = Changes::new();
    dirty.note(0);
    assert!(!dirty.incremental(2048, 32, 2048));
    assert!(!dirty.incremental(32768, 32768, 32768));
    assert!(!dirty.incremental(32768, 128, 512));
    assert!(dirty.incremental(32768, 128, 32768));
    for n in 1..17 {
        dirty.note(n << SHIFT);
    }
    assert!(!dirty.incremental(32768, 128, 32768));
}

// All mutation and reset calls are ordered by the RT map lock. The atomic
// is a fast hint so repeated changes in one page avoid a second lock.
const DISABLED: u64 = u64::MAX;
const EMPTY: u64 = u64::MAX - 1;
pub(super) struct Tracker {
    last: std::sync::atomic::AtomicU64,
    state: std::sync::Mutex<(Changes, usize)>,
}

impl Tracker {
    pub(super) const fn new() -> Self {
        Self {
            last: std::sync::atomic::AtomicU64::new(DISABLED),
            state: std::sync::Mutex::new((Changes::new(), 0)),
        }
    }

    pub(super) fn note(&self, address: u64) {
        use std::sync::atomic::Ordering::Relaxed;
        let page = address >> SHIFT;
        let last = self.last.load(Relaxed);
        if last == DISABLED || last == page {
            return;
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.0.note(address);
        let overflow = state.0.full || state.0.pages.len() > state.1;
        if overflow {
            state.0.full = true;
        }
        self.last
            .store(if overflow { DISABLED } else { page }, Relaxed);
    }

    pub(super) fn drain(&self) -> Changes {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut changes = std::mem::replace(&mut state.0, Changes::new());
        if state.1 == 0 {
            changes.full = true;
        }
        changes
    }

    pub(super) fn reset(&self, entries: usize, occupied: usize) {
        let limit = if entries >= 4096 && occupied <= entries / 64 {
            occupied / 8
        } else {
            0
        };
        self.state.lock().unwrap_or_else(|e| e.into_inner()).1 = limit;
        self.last.store(
            if limit == 0 { DISABLED } else { EMPTY },
            std::sync::atomic::Ordering::Relaxed,
        );
    }
}

#[test]
fn tracking_resets_and_bounds_dirty_work() {
    let t = Tracker::new();
    t.reset(1024, 1024);
    t.note(0);
    assert!(t.drain().full);
    for _ in 0..3 {
        t.reset(8192, 64);
        t.note(0);
        t.note(256);
        assert_eq!(t.drain().pages.len(), 1);
    }
    t.reset(8192, 64);
    for i in 0..64 {
        t.note(i << SHIFT);
    }
    let changes = t.drain();
    assert!(changes.full);
    assert_eq!(changes.pages.len(), 9);
}
