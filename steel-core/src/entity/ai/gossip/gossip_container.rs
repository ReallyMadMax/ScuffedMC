//! Vanilla `GossipContainer`: a villager's gossip about each entity.
//!
//! Vanilla keeps the gossip in hash maps, so which gossip a transfer picks for a given
//! roll depends on Java's hash order. Steel orders the gossip by target and type
//! instead; the picks keep vanilla's weights.

use std::collections::BTreeMap;

use simdnbt::borrow::NbtList as BorrowedNbtList;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::UuidExt as _;
use steel_utils::nbt::NbtValueInput as _;
use steel_utils::random::Random;
use uuid::Uuid;

use super::GossipType;

/// Vanilla `DISCARD_THRESHOLD`: gossip below this fades away.
pub const DISCARD_THRESHOLD: i32 = 2;
const TARGET_TAG: &str = "Target";
const TYPE_TAG: &str = "Type";
const VALUE_TAG: &str = "Value";

/// One piece of gossip (vanilla `GossipEntry`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GossipEntry {
    target: Uuid,
    kind: GossipType,
    value: i32,
}

impl GossipEntry {
    const fn weighted_value(self) -> i32 {
        self.value * self.kind.weight()
    }
}

/// What a villager has heard about each entity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GossipContainer {
    gossips: BTreeMap<Uuid, BTreeMap<GossipType, i32>>,
}

impl GossipContainer {
    /// No gossip.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            gossips: BTreeMap::new(),
        }
    }

    /// Vanilla `decay`: a day passes and every gossip fades.
    pub fn decay(&mut self) {
        self.gossips.retain(|_, entries| {
            entries.retain(|kind, value| {
                *value -= kind.decay_per_day();
                *value >= DISCARD_THRESHOLD
            });
            !entries.is_empty()
        });
    }

    fn unpack(&self) -> Vec<GossipEntry> {
        self.gossips
            .iter()
            .flat_map(|(&target, entries)| {
                entries.iter().map(move |(&kind, &value)| GossipEntry {
                    target,
                    kind,
                    value,
                })
            })
            .collect()
    }

    /// Vanilla `selectGossipsForTransfer`: up to `max_count` distinct gossips, each
    /// pick weighted by its absolute weighted value.
    fn select_gossips_for_transfer(
        &self,
        random: &mut impl Random,
        max_count: i32,
    ) -> Vec<GossipEntry> {
        let entries = self.unpack();
        if entries.is_empty() {
            return Vec::new();
        }
        let mut ranges = Vec::with_capacity(entries.len());
        let mut ranges_end = 0;
        for entry in &entries {
            ranges_end += entry.weighted_value().abs();
            ranges.push(ranges_end - 1);
        }
        let mut results: Vec<usize> = Vec::new();
        for _ in 0..max_count {
            let choice = random.next_i32_bounded(ranges_end);
            let selected = ranges.partition_point(|&range| range < choice);
            if !results.contains(&selected) {
                results.push(selected);
            }
        }
        results.into_iter().map(|index| entries[index]).collect()
    }

    /// Vanilla `transferFrom`: hears up to `max_count` gossips from `source`, each
    /// weakened by its transfer decay, and returns how many were told.
    pub fn transfer_from(
        &mut self,
        source: &Self,
        random: &mut impl Random,
        max_count: i32,
    ) -> usize {
        let new_gossips = source.select_gossips_for_transfer(random, max_count);
        for gossip in &new_gossips {
            let decayed_value = gossip.value - gossip.kind.decay_per_transfer();
            if decayed_value >= DISCARD_THRESHOLD {
                let value = self
                    .gossips
                    .entry(gossip.target)
                    .or_default()
                    .entry(gossip.kind)
                    .or_insert(decayed_value);
                *value = (*value).max(decayed_value);
            }
        }
        new_gossips.len()
    }

    /// Vanilla `getReputation`: the weighted sum of `target`'s gossip of the matching
    /// types.
    #[must_use]
    pub fn get_reputation(&self, target: &Uuid, types: impl Fn(GossipType) -> bool) -> i32 {
        self.gossips.get(target).map_or(0, |entries| {
            entries
                .iter()
                .filter(|(kind, _)| types(**kind))
                .map(|(kind, value)| value * kind.weight())
                .sum()
        })
    }

    /// Vanilla `getCountForType`: how many targets' weighted `kind` gossip passes
    /// `value_test`.
    #[must_use]
    pub fn get_count_for_type(&self, kind: GossipType, value_test: impl Fn(f64) -> bool) -> usize {
        self.gossips
            .values()
            .filter(|entries| {
                value_test(f64::from(
                    entries.get(&kind).copied().unwrap_or(0) * kind.weight(),
                ))
            })
            .count()
    }

    /// Vanilla `add`: adds points, capping a sum past the maximum without losing points
    /// already held, and forgets gossip that falls below the discard threshold.
    pub fn add(&mut self, target: Uuid, kind: GossipType, amount_to_add: i32) {
        let entries = self.gossips.entry(target).or_default();
        let value = match entries.get(&kind) {
            Some(&old) => {
                let sum = old + amount_to_add;
                if sum > kind.max() {
                    kind.max().max(old)
                } else {
                    sum
                }
            }
            None => amount_to_add,
        };
        // Vanilla `makeSureValueIsntTooLowOrTooHigh`.
        let value = value.min(kind.max());
        if value < DISCARD_THRESHOLD {
            entries.remove(&kind);
        } else {
            entries.insert(kind, value);
        }
        if entries.is_empty() {
            self.gossips.remove(&target);
        }
    }

    /// Vanilla `remove(target, type, amount)`.
    pub fn remove(&mut self, target: Uuid, kind: GossipType, amount_to_remove: i32) {
        self.add(target, kind, -amount_to_remove);
    }

    /// Vanilla `remove(type)`: forgets all gossip of `kind`.
    pub fn remove_type(&mut self, kind: GossipType) {
        self.gossips.retain(|_, entries| {
            entries.remove(&kind);
            !entries.is_empty()
        });
    }

    /// Vanilla `clear`.
    pub fn clear(&mut self) {
        self.gossips.clear();
    }

    /// Vanilla `putAll`: takes on `other`'s gossip, overwriting matching entries.
    pub fn put_all(&mut self, other: &Self) {
        for (target, entries) in &other.gossips {
            self.gossips
                .entry(*target)
                .or_default()
                .extend(entries.iter().map(|(kind, value)| (*kind, *value)));
        }
    }

    /// Vanilla `GossipContainer.CODEC` encoding.
    #[must_use]
    pub fn to_nbt(&self) -> NbtList {
        NbtList::Compound(
            self.unpack()
                .into_iter()
                .map(|entry| {
                    let mut nbt = NbtCompound::new();
                    nbt.insert(
                        TARGET_TAG,
                        NbtTag::IntArray(entry.target.to_int_array().to_vec()),
                    );
                    nbt.insert(TYPE_TAG, entry.kind.id());
                    nbt.insert(VALUE_TAG, entry.value);
                    nbt
                })
                .collect(),
        )
    }

    /// Vanilla `GossipContainer.CODEC` decoding. Vanilla drops the whole list when one
    /// entry fails, so this does too.
    #[must_use]
    pub fn from_nbt(list: &BorrowedNbtList<'_, '_>) -> Option<Self> {
        let mut container = Self::new();
        let Some(entries) = list.compounds() else {
            return list.empty().then_some(container);
        };
        for entry in entries {
            let target = entry
                .int_array(TARGET_TAG)
                .and_then(|uuid| Uuid::from_int_array(&uuid))?;
            let kind = GossipType::from_id(&entry.string(TYPE_TAG)?.to_str())?;
            let value = entry.int_value(VALUE_TAG).filter(|value| *value > 0)?;
            container
                .gossips
                .entry(target)
                .or_default()
                .insert(kind, value);
        }
        Some(container)
    }
}

#[cfg(test)]
mod tests;
