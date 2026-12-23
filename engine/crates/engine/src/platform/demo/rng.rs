//! Deterministic random numbers of the volume layer.
//!
//! [`DemoRng`] is SplitMix64 with integer arithmetic only: the same seed gives the same numbers on
//! every machine and build. A part never makes one from a number it picks itself. It asks the
//! session for a **named sub-stream** (`demo.rng("trade.sales")`, [`super::Demo::rng`]), seeded
//! with the hash ([`DemoRng::from_key`], FNV-1a) of the template, the generator version, the name
//! and the running date. So a stream does not depend on how many numbers other generators drew, and
//! a new generator does not shift the others.

use kernel::{Amount, Decimal};

/// SplitMix64: a deterministic stream of 64-bit numbers and the draws built on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoRng {
    state: u64,
}

/// 64-bit FNV-1a: a hash that is the same on every platform and Rust version, unlike the hasher of
/// the standard library.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

impl DemoRng {
    pub fn new(seed: u64) -> DemoRng {
        DemoRng { state: seed }
    }

    /// The stream of a key: the parts are hashed with a separator, so `["ab", "c"]` and
    /// `["a", "bc"]` are different streams.
    pub fn from_key(parts: &[&str]) -> DemoRng {
        let mut bytes = Vec::new();
        for p in parts {
            bytes.extend_from_slice(p.as_bytes());
            bytes.push(0x1f);
        }
        DemoRng::new(fnv1a(&bytes))
    }

    /// A sub-stream of this stream named `name`; does not advance this stream.
    pub fn fork(&self, name: &str) -> DemoRng {
        let mut bytes = self.state.to_le_bytes().to_vec();
        bytes.extend_from_slice(name.as_bytes());
        DemoRng::new(fnv1a(&bytes))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number in `0..n`, every value equally likely (the biased tail is rejected); 0 for `n = 0`.
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            return 0;
        }
        let zone = u64::MAX - (u64::MAX % n);
        loop {
            let x = self.next_u64();
            if x < zone {
                return x % n;
            }
        }
    }

    /// `below` for indices.
    pub fn index(&mut self, n: usize) -> usize {
        // saturate: the demo: a number below n fits usize
        usize::try_from(self.below(count_u64(n))).unwrap_or(0)
    }

    /// A number in `lo..=hi` (`lo` when `hi < lo`).
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let span = hi.abs_diff(lo);
        if span == u64::MAX {
            return lo.wrapping_add_unsigned(self.next_u64());
        }
        lo.wrapping_add_unsigned(self.below(span + 1))
    }

    /// `range` for `u32`.
    pub fn range_u32(&mut self, lo: u32, hi: u32) -> u32 {
        // saturate: the demo: a number in lo..hi fits u32
        u32::try_from(self.range(i64::from(lo), i64::from(hi))).unwrap_or(lo)
    }

    /// An element of `items` (`None` for an empty slice).
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            None
        } else {
            items.get(self.index(items.len()))
        }
    }

    /// An index drawn with the integer weights (`None` when they are all zero).
    pub fn weighted(&mut self, weights: &[u32]) -> Option<usize> {
        let total: u64 = weights.iter().map(|w| u64::from(*w)).sum();
        if total == 0 {
            return None;
        }
        let mut x = self.below(total);
        for (i, w) in weights.iter().enumerate() {
            let w = u64::from(*w);
            if x < w {
                return Some(i);
            }
            x -= w;
        }
        None
    }

    /// `true` with the probability `per_mille / 1000`.
    pub fn chance(&mut self, per_mille: u32) -> bool {
        self.below(1000) < u64::from(per_mille)
    }

    /// An amount from `lo` to `hi` in steps of `step` from `lo` (`amount(100, 5000, 0.01)`);
    /// `lo` when `step` is not positive or `hi < lo`.
    pub fn amount(&mut self, lo: Amount, hi: Amount, step: Amount) -> Amount {
        let (lo, hi, step) = (lo.decimal(), hi.decimal(), step.decimal());
        if step <= Decimal::ZERO || hi <= lo {
            return Amount::new(lo);
        }
        let steps = ((hi - lo) / step).floor();
        // saturate: the demo: a count of steps of a positive range fits u64
        let n = rust_decimal::prelude::ToPrimitive::to_u64(&steps).unwrap_or(0);
        let k = self.below(n.saturating_add(1));
        Amount::new(lo + step * Decimal::from(k))
    }

    /// Shuffles `items` in place (Fisher–Yates).
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.index(i + 1);
            items.swap(i, j);
        }
    }

    /// A random order of `0..n`.
    pub fn permutation(&mut self, n: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..n).collect();
        self.shuffle(&mut v);
        v
    }
}

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// A count of items (a length, the size of a list of names) as `u64`.
#[expect(
    clippy::as_conversions,
    reason = "`usize` → `u64` is lossless: `usize` is at most 64 bits on every target of Rust; \
              `From` is missing only for a hypothetical wider target, and `TryFrom` is not `const`"
)]
pub const fn count_u64(n: usize) -> u64 {
    n as u64
}

/// The `i`-th element of a fixed permutation of `0..n` chosen by `key`: an affine map
/// `(a·i + c) mod n` with `a` coprime to `n`, so `i ↦ nth` is one-to-one on `0..n`. This is how the
/// generators draw **without replacement** from a large space (names, codes) without a list of what
/// is taken: the session keeps only the counter `i`, which survives `demo.extend`.
pub fn nth_of_permutation(i: u64, n: u64, key: &[&str]) -> u64 {
    if n <= 1 {
        return 0;
    }
    let mut rng = DemoRng::from_key(key);
    let mut a = 1 + rng.below(n - 1);
    while gcd(a, n) != 1 {
        a = if a + 1 >= n { 1 } else { a + 1 };
    }
    let c = rng.below(n);
    let v = (u128::from(a) * u128::from(i % n) + u128::from(c)) % u128::from(n);
    // saturate: the demo: a number below n fits u64
    u64::try_from(v).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::BTreeSet;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn the_stream_is_fixed() {
        // SplitMix64 reference values of seed 0 (Vigna, splitmix64.c)
        let mut r = DemoRng::new(0);
        assert_eq!(r.next_u64(), 0xe220_a839_7b1d_cdaf);
        assert_eq!(r.next_u64(), 0x6e78_9e6a_a1b9_65f4);
        // FNV-1a test vectors
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_ne!(
            DemoRng::from_key(&["ab", "c"]),
            DemoRng::from_key(&["a", "bc"])
        );
    }

    #[test]
    fn draws() {
        let mut r = DemoRng::from_key(&["test"]);
        assert_eq!(r.below(0), 0);
        assert_eq!(r.range(5, 5), 5);
        assert_eq!(r.range(5, 1), 5);
        assert_eq!(r.pick::<u8>(&[]), None);
        assert_eq!(r.weighted(&[0, 0]), None);
        assert_eq!(r.weighted(&[0, 7, 0]), Some(1));
        assert!(!r.chance(0));
        assert!(r.chance(1000));
        let x = r.amount(a("100"), a("200"), a("0.25"));
        assert!(x >= a("100") && x <= a("200"));
        assert_eq!((x.decimal() * Decimal::from(4)).fract(), Decimal::ZERO);
        assert_eq!(r.amount(a("7"), a("3"), a("1")), a("7"));
        let mut p = r.permutation(50);
        p.sort_unstable();
        assert_eq!(p, (0..50).collect::<Vec<_>>());
    }

    #[test]
    fn draws_cover_their_range() {
        let mut r = DemoRng::from_key(&["cover"]);
        let seen: BTreeSet<i64> = (0..500).map(|_| r.range(-3, 3)).collect();
        assert_eq!(seen, (-3..=3).collect());
        let mut counts = [0u32; 3];
        for _ in 0..3000 {
            counts[r.weighted(&[1, 2, 3]).unwrap()] += 1;
        }
        // 500 / 1000 / 1500 expected; a fixed stream, so the check is exact for this seed
        assert!(counts[0] < counts[1] && counts[1] < counts[2], "{counts:?}");
    }

    proptest! {
        #[test]
        fn same_key_same_numbers(key in "[a-z.]{1,12}", n in 1u64..1_000_000) {
            let mut a = DemoRng::from_key(&[&key]);
            let mut b = DemoRng::from_key(&[&key]);
            for _ in 0..20 {
                prop_assert_eq!(a.below(n), b.below(n));
            }
        }

        #[test]
        fn below_stays_below(seed: u64, n in 1u64..u64::MAX) {
            prop_assert!(DemoRng::new(seed).below(n) < n);
        }

        // The affine permutation never repeats inside its space.
        #[test]
        fn permutation_is_one_to_one(n in 1u64..3000, key in "[a-z]{1,8}") {
            let seen: BTreeSet<u64> = (0..n).map(|i| nth_of_permutation(i, n, &[&key])).collect();
            prop_assert_eq!(seen.len() as u64, n);
            prop_assert!(seen.iter().all(|v| *v < n));
        }
    }
}
