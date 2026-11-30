use std::io::Cursor;

use simdnbt::borrow::read;
use simdnbt::owned::{BaseNbt, NbtCompound};
use uuid::Uuid;

use super::{GossipContainer, GossipType};
use crate::test_support::legacy_random;

const PLAYER: Uuid = Uuid::from_u128(1);
const OTHER: Uuid = Uuid::from_u128(2);
/// Plenty of transfer rolls.
const TRANSFERS: i32 = 10;

#[test]
fn reputation_weighs_each_kind() {
    let mut gossips = GossipContainer::new();
    gossips.add(PLAYER, GossipType::MajorNegative, 25);
    gossips.add(PLAYER, GossipType::Trading, 10);

    assert_eq!(gossips.get_reputation(&PLAYER, |_| true), -125 + 10);
    assert_eq!(
        gossips.get_reputation(&PLAYER, |kind| kind == GossipType::Trading),
        10
    );
    assert_eq!(gossips.get_reputation(&OTHER, |_| true), 0);
}

#[test]
fn adding_caps_at_the_maximum_without_losing_points() {
    let mut gossips = GossipContainer::new();
    gossips.add(PLAYER, GossipType::Trading, 24);
    gossips.add(PLAYER, GossipType::Trading, 5);
    assert_eq!(gossips.get_reputation(&PLAYER, |_| true), 25);

    gossips.add(PLAYER, GossipType::MajorPositive, 50);
    assert_eq!(
        gossips.get_reputation(&PLAYER, |kind| kind == GossipType::MajorPositive),
        20 * 5,
        "a first entry is capped too"
    );
}

#[test]
fn gossip_below_the_threshold_is_forgotten() {
    let mut gossips = GossipContainer::new();
    gossips.add(PLAYER, GossipType::MinorNegative, 25);
    gossips.remove(PLAYER, GossipType::MinorNegative, 24);
    assert_eq!(gossips, GossipContainer::new());
}

#[test]
fn a_day_fades_each_kind_by_its_rate() {
    let mut gossips = GossipContainer::new();
    gossips.add(PLAYER, GossipType::MinorNegative, 25);
    gossips.add(PLAYER, GossipType::MajorPositive, 20);
    gossips.add(PLAYER, GossipType::Trading, 3);
    gossips.decay();

    assert_eq!(
        gossips.get_reputation(&PLAYER, |kind| kind == GossipType::MinorNegative),
        -5
    );
    assert_eq!(
        gossips.get_reputation(&PLAYER, |kind| kind == GossipType::MajorPositive),
        100,
        "everlasting memories never fade"
    );
    assert_eq!(
        gossips.get_reputation(&PLAYER, |kind| kind == GossipType::Trading),
        0,
        "trading gossip of three fades below the threshold"
    );
}

#[test]
fn gossip_fading_exactly_to_the_threshold_is_kept() {
    let mut gossips = GossipContainer::new();
    gossips.add(PLAYER, GossipType::Trading, 4);
    gossips.decay();

    assert_eq!(
        gossips.get_reputation(&PLAYER, |kind| kind == GossipType::Trading),
        2
    );
}

#[test]
fn passed_on_gossip_weakens_by_its_transfer_decay() {
    let mut teller = GossipContainer::new();
    teller.add(PLAYER, GossipType::MajorNegative, 25);
    let mut listener = GossipContainer::new();
    let told = listener.transfer_from(&teller, &mut legacy_random(0), TRANSFERS);

    assert_eq!(
        told, 1,
        "one gossip is told once however often it is picked"
    );
    assert_eq!(listener.get_reputation(&PLAYER, |_| true), (25 - 10) * -5);

    // Hearing it again keeps the stronger version.
    listener.add(PLAYER, GossipType::MajorNegative, 5);
    let _ = listener.transfer_from(&teller, &mut legacy_random(1), TRANSFERS);
    assert_eq!(listener.get_reputation(&PLAYER, |_| true), 20 * -5);
}

#[test]
fn weak_gossip_dies_in_the_telling() {
    let mut teller = GossipContainer::new();
    teller.add(PLAYER, GossipType::Trading, 20);
    let mut listener = GossipContainer::new();
    let told = listener.transfer_from(&teller, &mut legacy_random(0), TRANSFERS);

    assert_eq!(told, 1);
    assert_eq!(listener, GossipContainer::new());
}

#[test]
fn counting_targets_by_weighted_value() {
    let mut gossips = GossipContainer::new();
    gossips.add(PLAYER, GossipType::MajorNegative, 25);
    gossips.add(OTHER, GossipType::MajorNegative, 2);
    assert_eq!(
        gossips.get_count_for_type(GossipType::MajorNegative, |value| value <= -100.0),
        1
    );
}

#[test]
fn gossip_survives_saving() {
    let mut gossips = GossipContainer::new();
    gossips.add(PLAYER, GossipType::MajorNegative, 25);
    gossips.add(OTHER, GossipType::Trading, 7);

    let mut nbt = NbtCompound::new();
    nbt.insert("Gossips", gossips.to_nbt());
    let mut bytes = Vec::new();
    BaseNbt::new("", nbt).write(&mut bytes);
    let saved = read(&mut Cursor::new(&bytes[..]))
        .expect("valid nbt")
        .unwrap();
    let list = saved.as_compound().list("Gossips").expect("a list");

    assert_eq!(GossipContainer::from_nbt(&list), Some(gossips));
}
