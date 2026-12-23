//! The closure of a set of permissions: a bit set over the indices of the catalog (a check is one
//! look-up) and [`super::AccessCatalog::close`], which adds to a set everything its members imply.

/// A set of catalog indices, stored as a bit set (a check is one look-up).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct Bits(Vec<u64>);

impl Bits {
    /// An empty set over a catalog of `len` permissions.
    pub(crate) fn with_len(len: usize) -> Bits {
        Bits(vec![0; len.div_ceil(64)])
    }

    /// Every index below `len`.
    pub(crate) fn full(len: usize) -> Bits {
        let mut b = Bits::with_len(len);
        for i in 0..len {
            b.insert(i);
        }
        b
    }

    /// Adds `i`; `true` when it was not there.
    pub(crate) fn insert(&mut self, i: usize) -> bool {
        let (w, bit) = (i / 64, 1u64 << (i % 64));
        if self.0.len() <= w {
            self.0.resize(w + 1, 0);
        }
        let new = self.0[w] & bit == 0;
        self.0[w] |= bit;
        new
    }

    pub(crate) fn contains(&self, i: usize) -> bool {
        self.0
            .get(i / 64)
            .is_some_and(|w| w & (1u64 << (i % 64)) != 0)
    }

    pub(crate) fn ones(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().enumerate().flat_map(|(w, &word)| {
            (0..64).filter_map(move |b| (word & (1u64 << b) != 0).then_some(w * 64 + b))
        })
    }

    pub(crate) fn count(&self) -> usize {
        self.ones().count()
    }

    /// The words, for a hash.
    pub(crate) fn words(&self) -> &[u64] {
        &self.0
    }
}
