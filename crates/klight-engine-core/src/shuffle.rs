//! Random order of the steps of a shuffled chaser (SPEC §7.5).
//!
//! The order of a pass is a pure function of the seed and the pass number, so
//! that a restored state or the sandbox's copy of the engine plays the same
//! steps as the live one. A small generator of our own keeps the core free of
//! a dependency for ~15 lines.

use klight_model::FunctionId;

/// splitmix64: one step of the generator.
fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The seed of a chaser started now: it only has to differ from one start to
/// the next, and be the same under the same virtual clock.
pub fn seed_for(id: FunctionId, now_us: u64, order: u64) -> u32 {
    let mut s = u64::from(id.0) ^ now_us.rotate_left(17) ^ order.rotate_left(41);
    u32::try_from(splitmix(&mut s) >> 32).unwrap_or(0)
}

/// The seed of the `n`th inner chaser of a playback with seed `seed`.
pub fn derive_seed(seed: u32, n: u32) -> u32 {
    let mut s = u64::from(seed) << 32 | u64::from(n);
    u32::try_from(splitmix(&mut s) >> 32).unwrap_or(0)
}

/// Fills `out` with a permutation of `0..n`: the order of pass `pass`. The
/// first one is never `avoid_first` (the last step of the pass before) when
/// there is more than one step. `out` keeps its allocation if it can hold
/// `n` steps.
pub fn shuffle_order(
    seed: u32,
    pass: u32,
    n: usize,
    avoid_first: Option<usize>,
    out: &mut Vec<usize>,
) {
    out.clear();
    out.extend(0..n);
    let mut state = u64::from(seed) ^ u64::from(pass).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    // Fisher–Yates.
    let mut i = n;
    while i > 1 {
        i -= 1;
        let bound = (i as u64).saturating_add(1);
        let j = usize::try_from(splitmix(&mut state) % bound).unwrap_or(0);
        if j < n {
            out.swap(i, j);
        }
    }
    if n > 1 && out.first().copied() == avoid_first {
        out.swap(0, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_a_permutation_and_repeatable() {
        let mut a = Vec::new();
        let mut b = Vec::new();
        for n in 0..12 {
            shuffle_order(7, 3, n, None, &mut a);
            shuffle_order(7, 3, n, None, &mut b);
            assert_eq!(a, b);
            let mut sorted = a.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, (0..n).collect::<Vec<_>>());
        }
    }

    #[test]
    fn never_starts_with_the_step_to_avoid() {
        let mut out = Vec::new();
        for seed in 0..200 {
            for pass in 0..5 {
                for n in 2..7 {
                    for avoid in 0..n {
                        shuffle_order(seed, pass, n, Some(avoid), &mut out);
                        assert_ne!(out.first().copied(), Some(avoid));
                    }
                }
            }
        }
    }

    #[test]
    fn a_single_step_cannot_avoid_itself() {
        let mut out = Vec::new();
        shuffle_order(1, 0, 1, Some(0), &mut out);
        assert_eq!(out, vec![0]);
    }

    #[test]
    fn passes_differ() {
        let mut first = Vec::new();
        let mut other = Vec::new();
        shuffle_order(9, 0, 6, None, &mut first);
        let different = (1..20).any(|pass| {
            shuffle_order(9, pass, 6, None, &mut other);
            other != first
        });
        assert!(different);
    }

    #[test]
    fn keeps_its_allocation() {
        let mut out = Vec::with_capacity(8);
        let ptr = out.as_ptr();
        shuffle_order(3, 1, 8, None, &mut out);
        shuffle_order(3, 2, 5, Some(2), &mut out);
        assert_eq!(out.as_ptr(), ptr);
    }
}
