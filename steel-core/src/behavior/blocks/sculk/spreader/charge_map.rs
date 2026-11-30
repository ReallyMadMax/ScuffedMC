//! The per-position charge totals behind the sculk charge particles.

use steel_utils::BlockPos;

/// Charge summed per cursor position, iterated in the order of vanilla's fastutil
/// `Object2IntOpenHashMap<BlockPos>`, which orders the charge particle level events.
///
/// Only the insertion and iteration fastutil performs here are mirrored: open
/// addressing with linear probing, no removals, iteration from the last slot down.
pub(super) struct ChargeMap {
    slots: Vec<Option<(BlockPos, i32)>>,
    len: usize,
}

impl ChargeMap {
    /// fastutil `arraySize(DEFAULT_INITIAL_SIZE, DEFAULT_LOAD_FACTOR)`.
    const DEFAULT_CAPACITY: usize = 32;
    /// fastutil `DEFAULT_LOAD_FACTOR`.
    const LOAD_FACTOR: f32 = 0.75;
    /// fastutil `HashCommon.INT_PHI`.
    const INT_PHI: u32 = 0x9E37_79B9;

    pub(super) fn new() -> Self {
        Self {
            slots: vec![None; Self::DEFAULT_CAPACITY],
            len: 0,
        }
    }

    /// Adds `charge` to the total at `pos`, as vanilla's `computeInt` sum.
    pub(super) fn add(&mut self, pos: BlockPos, charge: i32) {
        let mask = self.slots.len() - 1;
        let mut slot = Self::home_slot(pos, mask);
        while let Some((key, total)) = &mut self.slots[slot] {
            if *key == pos {
                *total = total.wrapping_add(charge);
                return;
            }
            slot = (slot + 1) & mask;
        }

        self.slots[slot] = Some((pos, charge));
        let filled_before = self.len;
        self.len += 1;
        if filled_before >= Self::max_fill(self.slots.len()) {
            self.rehash(Self::array_size(self.len + 1));
        }
    }

    /// The totals in fastutil iteration order.
    pub(super) fn iter(&self) -> impl Iterator<Item = (BlockPos, i32)> + '_ {
        self.slots.iter().rev().flatten().copied()
    }

    /// fastutil `HashCommon.mix(pos.hashCode()) & mask`.
    const fn home_slot(pos: BlockPos, mask: usize) -> usize {
        let hash = (pos.java_hash_code() as u32).wrapping_mul(Self::INT_PHI);
        (hash ^ (hash >> 16)) as usize & mask
    }

    /// fastutil `HashCommon.maxFill`.
    fn max_fill(capacity: usize) -> usize {
        ((capacity as f32 * Self::LOAD_FACTOR).ceil() as usize).min(capacity - 1)
    }

    /// fastutil `HashCommon.arraySize`.
    fn array_size(expected: usize) -> usize {
        ((expected as f32 / Self::LOAD_FACTOR).ceil() as usize)
            .next_power_of_two()
            .max(2)
    }

    /// fastutil `rehash`, which moves the entries over from the last slot down.
    fn rehash(&mut self, capacity: usize) {
        let mask = capacity - 1;
        let mut slots = vec![None; capacity];
        for (pos, total) in self.slots.iter().rev().flatten().copied() {
            let mut slot = Self::home_slot(pos, mask);
            while slots[slot].is_some() {
                slot = (slot + 1) & mask;
            }
            slots[slot] = Some((pos, total));
        }
        self.slots = slots;
    }
}
