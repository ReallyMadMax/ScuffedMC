use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use super::{TestBrainMob, detached_mob};
use crate::entity::ai::brain::memory::MemoryKey;
use crate::entity::ai::brain::sensing::{DEFAULT_SCAN_RATE, Sensor, SensorTicker};
use crate::test_support::fresh_test_world;
use crate::world::World;

struct CountingSensor(Arc<AtomicU32>);

impl Sensor<TestBrainMob> for CountingSensor {
    fn requires(&self) -> Vec<MemoryKey> {
        Vec::new()
    }

    fn do_tick(&mut self, _world: &Arc<World>, _body: &TestBrainMob) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn sensors_scan_after_their_start_delay_then_every_scan_rate_ticks() {
    const START_DELAY: i32 = 3;
    let fixture = fresh_test_world("brain_sensor_scan_rate");
    let body = detached_mob();
    let scans = Arc::new(AtomicU32::new(0));
    let mut ticker =
        SensorTicker::with_start_delay(Box::new(CountingSensor(Arc::clone(&scans))), START_DELAY);

    let mut scan_ticks = Vec::new();
    for tick in 1..=(START_DELAY + 2 * DEFAULT_SCAN_RATE) {
        let before = scans.load(Ordering::Relaxed);
        ticker.tick(&fixture.world, &body);
        if scans.load(Ordering::Relaxed) > before {
            scan_ticks.push(tick);
        }
    }

    assert_eq!(
        scan_ticks,
        vec![
            START_DELAY,
            START_DELAY + DEFAULT_SCAN_RATE,
            START_DELAY + 2 * DEFAULT_SCAN_RATE
        ]
    );
}

#[test]
fn an_undelayed_sensor_scans_on_its_first_tick() {
    let fixture = fresh_test_world("brain_sensor_undelayed");
    let body = detached_mob();
    let scans = Arc::new(AtomicU32::new(0));
    let mut ticker =
        SensorTicker::with_start_delay(Box::new(CountingSensor(Arc::clone(&scans))), 0);

    ticker.tick(&fixture.world, &body);

    assert_eq!(scans.load(Ordering::Relaxed), 1);
}

#[test]
fn random_start_delays_stay_below_the_scan_rate() {
    let fixture = fresh_test_world("brain_sensor_random_delay");
    let body = detached_mob();
    for _ in 0..64 {
        let scans = Arc::new(AtomicU32::new(0));
        let mut ticker =
            SensorTicker::randomly_delayed(Box::new(CountingSensor(Arc::clone(&scans))));
        let first_scan = (1..=DEFAULT_SCAN_RATE).find(|_| {
            ticker.tick(&fixture.world, &body);
            scans.load(Ordering::Relaxed) > 0
        });
        assert!(
            first_scan.is_some_and(|tick| tick < DEFAULT_SCAN_RATE),
            "vanilla delays by nextInt(scanRate): {first_scan:?}"
        );
    }
}
