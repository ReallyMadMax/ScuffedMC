//! Store the last successful cast on the item. Switching, trading and saving
//! never transfer its remaining mana to another wand. Regenerate lazily in ticks.
use super::{Player, SECOND, message};
use steel_registry::{
    data_components::{CustomData, vanilla_components::CUSTOM_DATA},
    item_stack::ItemStack,
};
pub(super) const CAP: u32 = 100;
pub(super) const STAFF_CAP: u32 = 160;
const TICKS_PER_POINT: u64 = 2;
pub(super) const COST_KEY: &str = "ancestry_mana_cost";
pub(super) const BASE_RATE: u32 = (SECOND / TICKS_PER_POINT) as u32;
pub(super) const MAX_KEY: &str = "ancestry_mana_max";
pub(super) const RATE_KEY: &str = "ancestry_mana_rate";
const FRACTION: &str = "ancestry_mana_fraction";
const SESSION: &str = "ancestry_mana_session";
const REMAINING: &str = "ancestry_mana_left";
const LAST: &str = "ancestry_mana_tick";
const READY: &str = "ancestry_mana_ready";

// Tick numbers from a previous server run cannot be compared to the new clock.
pub(super) struct Clock(i64);

impl Default for Clock {
    fn default() -> Self {
        Self(rand::random())
    }
}

impl Clock {
    pub fn send(&self, p: &Player, now: u64) {
        p.send_packet(message(&format!(
            "mana {} {now} {TICKS_PER_POINT} {CAP} {STAFF_CAP}",
            self.0
        )));
    }

    fn load(&self, item: &ItemStack) -> Pool {
        // Never trust the client-facing max/rate tags when charging a cast.
        let binding = super::Spell::read(item);
        let cap = binding.as_ref().map_or(CAP, super::Spell::capacity);
        let rate = binding.as_ref().map_or(BASE_RATE, super::Spell::regen);
        let mut pool = Pool {
            rate,
            fraction: 0,
            cap,
            current: cap,
            last: 0,
            ready: 0,
        };
        if let Some(data) = item.get(CUSTOM_DATA) {
            let tag = data.as_compound();
            if tag.long(SESSION) == Some(self.0) {
                pool.current = tag.int(REMAINING).unwrap_or_default().clamp(0, cap as i32) as u32;
                pool.fraction = tag
                    .int(FRACTION)
                    .unwrap_or_default()
                    .clamp(0, SECOND as i32 - 1) as u64;
                pool.last = tag.long(LAST).unwrap_or_default().max(0) as u64;
                pool.ready = tag.long(READY).unwrap_or_default().max(0) as u64;
            }
        }
        pool
    }

    pub fn charge(
        &self,
        item: &mut ItemStack,
        now: u64,
        cost: u32,
        recovery: u64,
    ) -> Result<(), String> {
        let mut pool = self.load(item);
        if let Err(error) = pool.spend(now, cost, recovery) {
            return Err(explain(error, cost, pool.current));
        }
        let Some(data) = item.get(CUSTOM_DATA) else {
            return Err("Missing wand binding".into());
        };
        let mut tag = data.copy_tag();
        for key in [
            SESSION, REMAINING, LAST, READY, COST_KEY, MAX_KEY, RATE_KEY, FRACTION,
        ] {
            tag.remove(key);
        }
        tag.insert(SESSION, self.0);
        tag.insert(REMAINING, pool.current as i32);
        tag.insert(LAST, pool.last as i64);
        tag.insert(READY, pool.ready as i64);
        tag.insert(COST_KEY, cost as i32);
        tag.insert(MAX_KEY, pool.cap as i32);
        tag.insert(RATE_KEY, pool.rate as i32);
        tag.insert(FRACTION, pool.fraction as i32);
        let Some(updated) = CustomData::try_from_compound(tag) else {
            return Err("Invalid wand binding".into());
        };
        item.set(CUSTOM_DATA, updated);
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Failure {
    Recovery(u64),
    Insufficient,
}

pub(super) struct Pool {
    cap: u32,
    rate: u32,
    fraction: u64,
    current: u32,
    last: u64,
    ready: u64,
}

#[cfg(test)]
impl Default for Pool {
    fn default() -> Self {
        Self {
            cap: CAP,
            rate: BASE_RATE,
            fraction: 0,
            current: CAP,
            last: 0,
            ready: 0,
        }
    }
}

impl Pool {
    fn refresh(&mut self, now: u64) {
        let earned = now
            .saturating_sub(self.last)
            .saturating_mul(u64::from(self.rate))
            .saturating_add(self.fraction);
        self.current =
            (self.current + (earned / SECOND).min(u64::from(self.cap)) as u32).min(self.cap);
        self.fraction = if self.current == self.cap {
            0
        } else {
            earned % SECOND
        };
        self.last = now;
    }
    pub fn spend(&mut self, now: u64, cost: u32, recovery: u64) -> Result<(), Failure> {
        self.refresh(now);
        if self.ready > now {
            return Err(Failure::Recovery(self.ready - now));
        }
        self.current = self
            .current
            .checked_sub(cost)
            .ok_or(Failure::Insufficient)?;
        self.ready = now + recovery;
        Ok(())
    }
}

pub(super) fn explain(error: Failure, cost: u32, current: u32) -> String {
    match error {
        Failure::Recovery(ticks) => format!("Wand · {:.1}s", ticks as f64 / SECOND as f64),
        Failure::Insufficient => format!("Need {cost} mana · {current} available"),
    }
}

#[test]
fn rejection_preserves_mana_regeneration_and_recovery() {
    let mut pool = Pool::default();
    assert_eq!(pool.spend(10, 90, 3), Ok(()));
    assert_eq!(pool.spend(11, 1, 20), Err(Failure::Recovery(2)));
    assert_eq!(pool.spend(13, 12, 20), Err(Failure::Insufficient));
    assert_eq!(pool.spend(14, 12, 20), Ok(()));
    assert_eq!(pool.current, 0);
    pool.refresh(14 + u64::from(CAP) * TICKS_PER_POINT);
    assert_eq!(pool.current, CAP);
}

#[test]
fn identical_wands_and_staff_keep_charge_and_timers_when_swapped() {
    use steel_registry::{init_vanilla_registry, vanilla_items as i};
    init_vanilla_registry();
    let mut grid = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    grid[0] = ItemStack::new(&i::SNOWBALL);
    grid[3] = ItemStack::new(&i::OAK_PLANKS);
    grid[4] = ItemStack::new(&i::STICK);
    let mut first = super::craft(&grid).unwrap();
    let mut second = super::craft(&grid).unwrap();
    grid[3] = ItemStack::new(&i::MANGROVE_PLANKS);
    let mut staff = super::craft(&grid).unwrap();
    let clock = Clock::default();
    clock.charge(&mut first, 20, 70, 8).unwrap();
    clock.charge(&mut second, 21, 11, 22).unwrap();
    clock.charge(&mut staff, 22, 70, 8).unwrap();
    assert_eq!(clock.load(&staff).current, STAFF_CAP - 70);
    assert_eq!(clock.load(&second).current, CAP - 11);
    assert!(clock.charge(&mut first, 23, 70, 8).is_err());
    assert!(clock.charge(&mut first, 28, 70, 8).is_err());
    assert_eq!(clock.load(&first).ready, 28);
    clock.charge(&mut first, 30, 35, 8).unwrap();
    assert_eq!(clock.load(&first).current, 0);
    let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    bench[4] = first;
    assert!(super::unpack(&bench).is_some());
}

#[test]
fn capacity_and_regeneration_stack_without_losing_fractional_ticks() {
    use steel_registry::init_vanilla_registry;
    init_vanilla_registry();
    let wand:super::Spell=serde_json::from_str(r#"{"wood":"Birch","elements":["Fire"],"runes":["Reservoir","Wellspring"],"directed":true,"exponential":true}"#).unwrap();
    assert_eq!((wand.capacity(), wand.regen(), wand.mana()), (140, 15, 23));
    let staff:super::Spell=serde_json::from_str(r#"{"wood":"DarkOak","elements":["Ice"],"runes":["Reservoir","Wellspring"],"tiers":["Unique","Unique","Common","Common"],"directed":true,"exponential":true}"#).unwrap();
    assert_eq!((staff.capacity(), staff.regen()), (560, 60));
    let mut pool = Pool {
        rate: 15,
        ..Pool::default()
    };
    pool.spend(0, 100, 0).unwrap();
    for tick in 1..=20 {
        pool.refresh(tick);
    }
    assert_eq!(pool.current, 15);
}
