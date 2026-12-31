//! A set of small numbers that keeps the order of insertion and clears in
//! constant time, for the states of the automaton during a search.

/// A sparse set of the numbers below its capacity.
#[derive(Clone, Debug, Default)]
pub(super) struct SparseSet {
    dense: Vec<u32>,
    sparse: Vec<u32>,
    len: usize,
}

impl SparseSet {
    /// A set for the numbers below `capacity`.
    pub(super) fn new(capacity: usize) -> Self {
        Self {
            dense: vec![0; capacity],
            sparse: vec![0; capacity],
            len: 0,
        }
    }

    /// The capacity.
    pub(super) const fn capacity(&self) -> usize {
        self.dense.len()
    }

    /// Removes every number.
    #[inline]
    pub(super) const fn clear(&mut self) {
        self.len = 0;
    }

    /// How many numbers the set holds.
    #[inline]
    pub(super) const fn len(&self) -> usize {
        self.len
    }

    /// Whether the set is empty.
    #[inline]
    pub(super) const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether the set holds `value`.
    #[inline]
    pub(super) fn contains(&self, value: u32) -> bool {
        let index = self.sparse[value as usize] as usize;
        index < self.len && self.dense[index] == value
    }

    /// Adds `value`; false when the set held it already.
    #[inline]
    pub(super) fn insert(&mut self, value: u32) -> bool {
        if self.contains(value) {
            return false;
        }
        self.dense[self.len] = value;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "no larger than the values, which are such numbers"
        )]
        let at = self.len as u32;
        self.sparse[value as usize] = at;
        self.len += 1;
        true
    }

    /// The number inserted `index`-th.
    #[inline]
    pub(super) fn get(&self, index: usize) -> u32 {
        self.dense[index]
    }
}
