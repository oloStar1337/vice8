//! One byte of the varying address prefix selects a contiguous range in the
//! sorted BLAS snapshot. The final full address comparison is still mandatory.
const OFF: u32 = 64;
const MIN: usize = 2048;

pub(super) fn append(table: &[u64], offsets: &mut Vec<u32>) -> u32 {
    use std::sync::OnceLock;
    static DISABLED: OnceLock<bool> = OnceLock::new();
    if offsets.len() < MIN
        || *DISABLED.get_or_init(|| std::env::var("VICE8_RT_BUCKETS").as_deref() == Ok("0"))
    {
        return OFF;
    }
    build(table, offsets)
}

fn build(table: &[u64], offsets: &mut Vec<u32>) -> u32 {
    let n = offsets.len();
    if n < MIN || table.len() != 2 * n {
        return OFF;
    }
    let shift = 56u32.saturating_sub((table[0] ^ table[2 * n - 2]).leading_zeros());
    let mut bounds = [0u32; 257];
    let mut next = 0usize;
    let mut previous = 0;
    for (i, pair) in table.chunks_exact(2).enumerate() {
        let bucket = ((pair[0] >> shift) & 255) as usize;
        if bucket >= next {
            // Avoid an extra GPU load when almost every lookup would still
            // search the same range (e.g. one distant outlier).
            if i - previous > n / 2 {
                return OFF;
            }
            bounds[next..=bucket].fill(i as u32);
            previous = i;
            next = bucket + 1;
        }
    }
    if n - previous > n / 2 {
        return OFF;
    }
    bounds[next..].fill(n as u32);
    offsets.extend_from_slice(&bounds);
    shift
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_ranges_including_cross_dword_and_missing_keys() {
        for shift in 0..=56 {
            let table: Vec<_> = (0..4096u64)
                .flat_map(|i| [if shift < 4 { i } else { i << (shift - 4) }, !i])
                .collect();
            let mut offsets = vec![0; 4096];
            let s = build(&table, &mut offsets);
            assert_eq!(s, shift.max(4));
            let bounds = &offsets[4096..];
            for v in table.chunks_exact(2) {
                for key in [v[0], v[0].wrapping_add(1), v[0].wrapping_sub(1), u64::MAX] {
                    let k = ((key >> s) & 255) as usize;
                    let range = bounds[k] as usize..bounds[k + 1] as usize;
                    assert_eq!(
                        range.map(|i| table[2 * i]).any(|a| a == key),
                        key % (1u64 << shift.saturating_sub(4)) == 0 && key <= table[8190]
                    );
                }
            }
        }
    }

    #[test]
    fn reject_skew_and_tiny_tables() {
        for n in [0, 1, 2047, 2048, 8192] {
            let mut offsets = vec![42; n];
            let mut table: Vec<_> = (0..n as u64).flat_map(|i| [i, i]).collect();
            if n > 0 {
                table[2 * n - 2] = u64::MAX;
            }
            assert_eq!(build(&table, &mut offsets), OFF);
            assert_eq!(offsets, vec![42; n]);
        }
    }
}
