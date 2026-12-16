use super::*;
use crate::{
    behavior::init_behaviors,
    entity::{LivingEntity, entities::ZombieEntity, init_entities, next_entity_id},
    inventory::{
        container::{Container, CraftingContainer},
        recipe_manager,
    },
    player::ResetReason,
    test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
};
use steel_registry::{
    init_vanilla_registry, item_stack::ItemStack, vanilla_items as i,
    vanilla_mob_effects as effects,
};
use steel_utils::ChunkPos;

fn grid() -> [ItemStack; 9] {
    let mut grid = std::array::from_fn(|_| ItemStack::empty());
    grid[1] = ItemStack::new(&i::SNOWBALL);
    grid[3] = ItemStack::new(&i::OAK_PLANKS);
    grid[4] = ItemStack::new(&i::STICK);
    grid
}

#[test]
fn cosmetic_cut_survives_casting_without_changing_the_binding() {
    init_vanilla_registry();
    let mut wand = craft(&grid()).unwrap();
    let damage = Spell::read(&wand).unwrap().damage();
    seed_gem(&mut wand, || -81);
    mana::Clock::default().charge(&mut wand, 1, 1, 0).unwrap();
    assert_eq!(gem_seed(&wand), Some(-81));
    assert_eq!(Spell::read(&wand).unwrap().damage(), damage);
    let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    bench[4] = wand;
    assert!(unpack(&bench).unwrap().iter().all(|s| gem_seed(s).is_none()));
}

#[test]
fn rebind_replaces_the_spell_and_rejects_invalid_slots() {
    init_vanilla_registry();
    let original = craft(&grid()).unwrap();
    let ice = Spell::read(&original).unwrap();
    let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    bench[4] = original;
    let mut input = unpack(&bench).unwrap();
    input[1] = ItemStack::new(&i::BLAZE_POWDER);
    input[3] = ItemStack::new(&i::CRIMSON_PLANKS);
    input[5] = ItemStack::new(&i::SLIME_BALL);
    input[6] = ItemStack::new(&i::SLIME_BALL);
    let fire = Spell::read(&craft(&input).unwrap()).unwrap();
    assert_eq!(fire.rank(Rune::Bounce), 2);
    assert!(fire.damage() > ice.damage());
    assert!(!fire.contains(Element::Ice));
    input[8] = ItemStack::new(&i::SNOWBALL);
    let pair = Spell::read(&craft(&input).unwrap()).unwrap();
    assert_eq!(pair.elements, [Element::Fire, Element::Ice]);
    input[8] = ItemStack::new(&i::DIRT);
    assert!(craft(&input).is_none());
    input[8] = ItemStack::empty();
    input[1] = ItemStack::empty();
    let unbound = Spell::read(&craft(&input).unwrap()).unwrap();
    assert!(unbound.elements.is_empty());
    assert_eq!(unbound.rank(Rune::Bounce), 2);
}

#[test]
fn cleanse_has_a_vanilla_remainder_outside_wand_storage() {
    init_vanilla_registry();
    let mut input = grid();
    input[7] = ItemStack::new(&i::MILK_BUCKET);
    assert!(craft(&input).is_some());
    let mut table = CraftingContainer::new(3, 3);
    for (slot, stack) in input.into_iter().enumerate() {
        table.set_item(slot, stack);
    }
    let positioned = table.as_positioned_input();
    let leftovers = recipe_manager::default_remainders(&positioned.input);
    assert_eq!(leftovers.iter().filter(|s| !s.is_empty()).count(), 1);
    assert!(leftovers.last().unwrap().is(&i::BUCKET));
}

#[test]
fn swept_ice_bolt_hits_hostile_and_mercy_only_blesses_players() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("ancestry_wand");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Weaver", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8., 64., 8.)).unwrap();
    let at = p.position() + p.look_angle() * 4.;
    let z = Arc::new(ZombieEntity::new(
        &steel_registry::vanilla_entities::ZOMBIE,
        next_entity_id(),
        at,
        Arc::downgrade(w),
    ));
    w.try_add_entity(Arc::<ZombieEntity>::clone(&z)).unwrap();
    let mut input = grid();
    input[5] = ItemStack::new(&i::HONEYCOMB);
    Spell::read(&craft(&input).unwrap()).unwrap().impact(
        &p,
        w,
        p.position() + DVec3::Y + p.look_angle() * 2.,
        1.,
        DVec3::ZERO.into(),
        None,
    );
    assert!(p.has_mob_effect(effects::SPEED));
    assert!(!z.has_mob_effect(effects::SLOWNESS));
    p.inventory
        .lock()
        .set_selected_item(craft(&grid()).unwrap());
    let wands = Wands::default();
    wands.cast(&p, 1);
    wands.cast(&p, 2);
    assert_eq!(wands.flight.lock().len(), 1);
    for tick in 2..=7 {
        wands.tick(tick);
    }
    assert!(wands.flight.lock().is_empty());
    assert!(z.has_mob_effect(effects::SLOWNESS));
}

#[test]
fn mercy_seeks_an_off_axis_player_and_bamboo_reflects_once() {
    use steel_utils::types::UpdateFlags;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_seek");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let join = |name, at| {
        let player = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&player), ResetReason::InitialJoin));
        let _ = player.mark_joined_world();
        player.teleport_to(at).unwrap();
        player
    };
    let p = join("Weaver", DVec3::new(5.5, 64., 5.5));
    let friend = join(
        "Friend",
        p.position() + p.look_angle() * 6. + DVec3::X * 1.5,
    );
    let mut input = grid();
    input[5] = ItemStack::new(&i::HONEYCOMB);
    input[6] = ItemStack::new(&i::TARGET);
    input[7] = ItemStack::new(&i::TARGET);
    p.inventory.lock().set_selected_item(craft(&input).unwrap());
    let wands = Wands::default();
    wands.cast(&p, 1);
    for tick in 2..=9 {
        wands.tick(tick);
    }
    assert!(friend.has_mob_effect(effects::SPEED));
    assert!(!p.has_mob_effect(effects::SPEED));

    let mut input = grid();
    input[3] = ItemStack::new(&i::BAMBOO_PLANKS);
    p.inventory.lock().set_selected_item(craft(&input).unwrap());
    let wall = p.position() + p.look_angle() * 3. + DVec3::Y;
    assert!(w.set_block(
        BlockPos::containing(wall.x, wall.y, wall.z),
        steel_registry::vanilla_blocks::STONE.default_state(),
        UpdateFlags::UPDATE_NONE
    ));
    wands.cast(&p, 100);
    for tick in 101..=103 {
        wands.tick(tick);
    }
    let flights = wands.flight.lock();
    assert_eq!(flights.len(), 1);
    assert!(flights[0].dir.dot(p.look_angle()) < -0.99);
    assert_eq!(flights[0].bounces, 0);
}

fn graded(source: ItemStack, catalyst: ItemStack) -> ItemStack {
    let mut input = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    input[1] = catalyst;
    input[3] = ItemStack::new(&i::AMETHYST_SHARD);
    input[4] = source;
    input[5] = ItemStack::new(&i::AMETHYST_SHARD);
    craft(&input).unwrap()
}

#[test]
fn high_rank_catalysts_match_across_bound_ingredients() {
    use steel_registry::data_components::vanilla_components::CUSTOM_DATA;
    init_vanilla_registry();
    for (item, name, steps) in [
        (&i::GOLD_BLOCK, "Legendary", 4),
        (&i::NETHERITE_INGOT, "Mythic", 5),
        (&i::NETHER_STAR, "Divine", 6),
        (&i::NETHERITE_BLOCK, "Unique", 7),
    ] {
        let mut input = grid();
        for (slot, source) in [(1, &i::SNOWBALL), (3, &i::OAK_PLANKS), (5, &i::ARROW)] {
            input[slot] = graded(ItemStack::new(source), ItemStack::new(item));
        }
        let wand = craft(&input).unwrap();
        let data = wand.get(CUSTOM_DATA).unwrap();
        let raw = data
            .as_compound()
            .string("ancestry_wand_v1")
            .unwrap()
            .to_string();
        let recipe: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(recipe["wood_tier"], name);
        assert_eq!(recipe["tiers"][0], name);
        assert_eq!(recipe["element_tiers"][0], name);
        assert_eq!(
            Spell::read(&wand).unwrap().mana(),
            Spell::read(&craft(&grid()).unwrap()).unwrap().mana() + 6 + 3 * steps
        );
        let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
        bench[4] = wand;
        let restored = unpack(&bench).unwrap();
        let rune = restored[1].get(CUSTOM_DATA).unwrap();
        assert_eq!(
            rune.as_compound()
                .string("ancestry_element_rank_v1")
                .unwrap()
                .to_string(),
            name
        );
    }
}

#[test]
fn tiers_improve_the_bonus_without_erasing_the_penalty() {
    init_vanilla_registry();
    let mut input = grid();
    let baseline = Spell::read(&craft(&input).unwrap()).unwrap();
    input[8] = ItemStack::new(&i::BLAZE_ROD);
    let common = Spell::read(&craft(&input).unwrap()).unwrap();
    assert!((common.damage() - baseline.damage() * 1.5).abs() < 0.001);
    assert!(common.mana() > baseline.mana());
    let mut previous = common;
    for catalyst in [
        &i::EMERALD,
        &i::DIAMOND,
        &i::ECHO_SHARD,
        &i::GOLD_BLOCK,
        &i::NETHERITE_INGOT,
        &i::NETHER_STAR,
        &i::NETHERITE_BLOCK,
    ] {
        input[8] = graded(ItemStack::new(&i::BLAZE_ROD), ItemStack::new(catalyst));
        let next = Spell::read(&craft(&input).unwrap()).unwrap();
        assert!(next.damage() > previous.damage());
        assert_eq!(next.range(), baseline.range() * 0.75);
        assert_eq!(next.mana(), previous.mana() + 1);
        previous = next;
    }
    input[3] = graded(ItemStack::new(&i::OAK_PLANKS), ItemStack::new(&i::DIAMOND));
    assert!(Spell::read(&craft(&input).unwrap()).unwrap().damage() > previous.damage());
    input.swap(3, 8);
    assert!(craft(&input).is_none());
}

#[test]
fn highest_cost_volley_fits_one_pool_and_children_are_terminal() {
    init_vanilla_registry();
    let mut input = grid();
    input[0] = ItemStack::new(&i::BLAZE_POWDER);
    for (slot, source) in [
        (3, &i::OAK_PLANKS),
        (5, &i::BREEZE_ROD),
        (6, &i::FIREWORK_STAR),
        (7, &i::REPEATER),
        (8, &i::FIRE_CHARGE),
    ] {
        input[slot] = graded(ItemStack::new(source), ItemStack::new(&i::NETHERITE_BLOCK));
    }
    for slot in &mut input[..2] {
        *slot = graded(std::mem::take(slot), ItemStack::new(&i::ECHO_SHARD));
    }
    let spell = Arc::new(Spell::read(&craft(&input).unwrap()).unwrap());
    assert_eq!(spell.mana(), mana::CAP);
    let mut pool = mana::Pool::default();
    assert!(pool.spend(1, spell.mana(), spell.recovery()).is_ok());
    assert_eq!(
        pool.spend(1 + spell.recovery(), spell.mana(), spell.recovery()),
        Err(mana::Failure::Insufficient)
    );
    let primary = Bolt {
        channel: None,
        reflection: Flight::Outbound,
        transmission: 1.,
        inherited: None,
        stage: Stage::Primary,
        spell,
        caster: Weak::new(),
        world: Weak::new(),
        pos: DVec3::ZERO,
        dir: DVec3::Z,
        left: 0.,
        bounces: 0,
        born: 1,
        visited: vec![5],
        pierces: 0,
        relay: false,
    };
    let mut children = Vec::new();
    primary.finish(2, &mut children, Some(Direction::North));
    assert_eq!(
        children
            .iter()
            .filter(|b| matches!(b.stage, Stage::Spark))
            .count(),
        3
    );
    assert_eq!(
        children
            .iter()
            .filter(|b| matches!(b.stage, Stage::Aftershock(_, Some(Direction::North))))
            .count(),
        1
    );
    assert!(
        children
            .iter()
            .all(|b| b.visited.contains(&5) && !b.relay && b.pierces == 0)
    );
}

#[test]
fn element_runes_reserve_space_and_rebind_without_losing_divine() {
    use crate::player::player_inventory::PlayerInventory;
    init_vanilla_registry();
    let mut recipe = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    recipe[3] = ItemStack::new(&i::AMETHYST_SHARD);
    recipe[5] = ItemStack::new(&i::AMETHYST_SHARD);
    recipe[4] = ItemStack::new(&i::OBSIDIAN);
    let common = craft(&recipe).unwrap();
    recipe[1] = ItemStack::new(&i::GOLD_BLOCK);
    let wings = craft(&recipe).unwrap();
    recipe[1] = ItemStack::new(&i::NETHERITE_BLOCK);
    let unique = craft(&recipe).unwrap();

    let mut bag = PlayerInventory::new();
    assert!(!bag.can_place_item(8, &wings));
    assert!(!bag.can_place_item(0, &unique));
    assert!(!bag.can_place_item(27, &unique));
    assert!(bag.can_place_item(25, &unique));
    bag.set_item(26, common);
    assert!(!bag.can_place_item(25, &unique));
    bag.set_item(26, ItemStack::empty());
    bag.set_item(0, wings);
    assert_eq!(bag.get_free_slot(), Some(2));
    let mut item = unique;
    assert!(bag.add(&mut item));
    for index in [1, 10, 18, 19] {
        assert!(!bag.can_place_item(index, &ItemStack::new(&i::STONE)));
    }
    let mut wand = grid();
    wand[1] = ItemStack::empty();
    wand[0] = bag.get_item(9).copy_with_count(1);
    wand[2] = ItemStack::new(&i::GLOWSTONE_DUST);
    let spell = Spell::read(&craft(&wand).unwrap()).unwrap();
    assert!(spell.contains(Element::Void) && spell.contains(Element::Light));
    wand[0] = ItemStack::new(&i::OBSIDIAN);
    let raw = Spell::read(&craft(&wand).unwrap()).unwrap();
    assert_eq!(spell.mana(), raw.mana() + 7);
    assert!(spell.damage() > raw.damage());
    bag.set_item(9, ItemStack::empty());
    assert!(bag.can_place_item(19, &ItemStack::new(&i::STONE)));
}

#[test]
fn wand_visuals_keep_flight_compact_and_describe_modified_impacts() {
    init_vanilla_registry();
    let mut input = grid();
    input[5] = ItemStack::new(&i::LAPIS_LAZULI);
    input[6] = ItemStack::new(&i::GUNPOWDER);
    let spell = Spell::read(&craft(&input).unwrap()).unwrap();
    let path = spell.visual_cue("trail", DVec3::ZERO, DVec3::X, 1.);
    assert_eq!(path.split_whitespace().count(), 10);
    let burst = spell.visual_cue("burst", DVec3::ZERO, DVec3::ZERO, 0.3);
    let fields = burst.split_whitespace().collect::<Vec<_>>();
    assert_eq!(fields[9], format!("{:.2}", spell.radius()));
    assert_eq!(fields[12], spell.duration(SECOND as i32).to_string());
    assert_eq!(fields[13..], ["0.300", "Lasting,Size"]);
    input[5] = ItemStack::new(&i::ARROW);
    input[6] = ItemStack::new(&i::TARGET);
    input[7] = ItemStack::new(&i::CLOCK);
    let wand = craft(&input).unwrap();
    let guided = Spell::read(&wand).unwrap();
    let path = guided.visual_cue("trail", DVec3::ZERO, DVec3::X, 2.75);
    assert!(path.ends_with(" 2.750 RH"));
    let hit = guided.visual_cue("burst", DVec3::ZERO, DVec3::Y, 1.);
    assert_eq!(hit.split_whitespace().nth(7), Some("1.00"));
}

#[test]
fn center_wood_rebinds_without_a_stick_or_extra_wood() {
    init_vanilla_registry();
    for wood in [
        ItemStack::new(&i::DARK_OAK_PLANKS),
        graded(
            ItemStack::new(&i::DARK_OAK_PLANKS),
            ItemStack::new(&i::GOLD_BLOCK),
        ),
    ] {
        let mut input = grid();
        input[4] = wood;
        assert!(craft(&input).is_none());
        input[3] = ItemStack::empty();
        let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
        bench[4] = craft(&input).unwrap();
        assert!(is_staff(&bench[4]));
        let restored = unpack(&bench).unwrap();
        assert!(restored[3].is_empty());
        assert!(ItemStack::matches(&input[4], &restored[4]));
        assert!(ItemStack::matches(&craft(&restored).unwrap(), &bench[4]));
    }
}

#[test]
fn optional_handle_preserves_the_real_ingredients_and_four_modifiers() {
    init_vanilla_registry();
    let mut input = grid();
    input[1] = graded(
        ItemStack::new(&i::BLAZE_POWDER),
        ItemStack::new(&i::NETHERITE_BLOCK),
    );
    for slot in &mut input[5..] {
        *slot = ItemStack::new(&i::SLIME_BALL);
    }
    for wood in [
        ItemStack::empty(),
        ItemStack::new(&i::OAK_PLANKS),
        ItemStack::new(&i::DARK_OAK_PLANKS),
    ] {
        input[3] = wood;
        let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
        bench[4] = craft(&input).unwrap();
        let spell = Spell::read(&bench[4]).unwrap();
        assert_eq!(spell.rank(Rune::Bounce), 4);
        assert_eq!(
            spell.power(),
            if input[3].is(&i::OAK_PLANKS) {
                1.15
            } else {
                1.
            }
        );
        assert_eq!(is_staff(&bench[4]), input[3].is(&i::DARK_OAK_PLANKS));
        let restored = unpack(&bench).unwrap();
        assert_eq!(restored[3].is_empty(), input[3].is_empty());
        assert_eq!(Spell::read(&craft(&restored).unwrap()).unwrap(), spell);
    }
    input[3] = ItemStack::new(&i::DIAMOND);
    assert!(craft(&input).is_none());
}

#[test]
fn wand_capacity_charges_footprints_on_craft_and_rebind() {
    init_vanilla_registry();
    let mut input = grid();
    input[0] = graded(
        ItemStack::new(&i::BLAZE_POWDER),
        ItemStack::new(&i::NETHERITE_BLOCK),
    );
    input[1] = graded(ItemStack::new(&i::FEATHER), ItemStack::new(&i::GOLD_BLOCK));
    input[5] = ItemStack::new(&i::DIAMOND);
    // Unique + Legendary + Power + Fork fills the wand. Wood is free.
    input[8] = ItemStack::new(&i::QUARTZ);
    let wand = craft(&input).unwrap();
    assert_eq!(Spell::read(&wand).unwrap().element_slots, [4, 2, 0]);
    input[6] = ItemStack::new(&i::SLIME_BALL);
    assert!(craft(&input).is_none());
    let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    bench[4] = wand;
    let mut input = unpack(&bench).unwrap();
    input[6] = ItemStack::new(&i::SLIME_BALL);
    assert!(craft(&input).is_none());
    input[6] = ItemStack::empty();
    assert!(craft(&input).is_some());
    input[5] = ItemStack::empty();
    input[2] = graded(
        ItemStack::new(&i::OBSIDIAN),
        ItemStack::new(&i::NETHER_STAR),
    );
    assert!(craft(&input).is_none());
    input[2] = ItemStack::new(&i::OBSIDIAN);
    assert!(craft(&input).is_none());
    input[2] = ItemStack::empty();
    input[1] = graded(
        ItemStack::new(&i::FEATHER),
        ItemStack::new(&i::NETHERITE_BLOCK),
    );
    assert!(craft(&input).is_none());
    input[8] = ItemStack::empty();
    assert!(craft(&input).is_some());
}

#[test]
fn bottom_link_boosts_the_phoenix_only_and_scales_with_its_damage() {
    init_vanilla_registry();
    let mut input = grid();
    input[2] = graded(
        ItemStack::new(&i::BLAZE_POWDER),
        ItemStack::new(&i::NETHERITE_BLOCK),
    );
    input[3] = ItemStack::new(&i::CRIMSON_PLANKS);
    let original = Spell::read(&craft(&input).unwrap()).unwrap();
    input[8] = ItemStack::new(&i::DIAMOND);
    let boosted = Spell::read(&craft(&input).unwrap()).unwrap();
    assert_eq!(boosted.left_target(), 1);
    assert_eq!(boosted.element_damage(0), original.element_damage(0));
    assert!((boosted.element_damage(1) - original.element_damage(1) * 1.35).abs() < 0.001);
    assert_eq!(boosted.power(), original.power());
    input[8] = graded(
        ItemStack::new(&i::ARROW),
        ItemStack::new(&i::NETHERITE_BLOCK),
    );
    let extended = Spell::read(&craft(&input).unwrap()).unwrap();
    assert_eq!(extended.element_radius(0), original.radius());
    assert_eq!(extended.element_radius(1), original.radius() * 6.);
    assert_eq!(extended.range(), original.range());
    assert_eq!(extended.damage(), original.damage());
}

#[test]
fn link_order_skips_holes_but_never_skips_an_incompatible_rune() {
    init_vanilla_registry();
    let mut input = grid();
    input[3] = ItemStack::new(&i::SPRUCE_PLANKS);
    input[5] = ItemStack::new(&i::ARROW);
    input[8] = ItemStack::new(&i::SUGAR);
    let flight = Spell::read(&craft(&input).unwrap()).unwrap();
    assert_eq!(flight.range(), 54.);
    assert_eq!(flight.radius(), 2.5);
    input.swap(5, 8);
    let burst = Spell::read(&craft(&input).unwrap()).unwrap();
    assert_eq!(burst.range(), 36.);
    assert_eq!(burst.radius(), 3.75);
    input.swap(5, 8);
    input[7] = ItemStack::new(&i::SLIME_BALL);
    let blocked = Spell::read(&craft(&input).unwrap()).unwrap();
    assert_eq!(blocked.range(), 36.);
    assert_eq!(blocked.radius(), 2.5);
    input[7] = ItemStack::new(&i::TARGET);
    let seek = Spell::read(&craft(&input).unwrap()).unwrap();
    assert_eq!(seek.range(), 36.);
    assert_eq!(seek.factor(Rune::Homing, Rune::Reach), 1.5);
}

#[test]
fn sigil_bonuses_follow_equal_exponential_steps_in_cast_and_preview() {
    use steel_registry::data_components::vanilla_components::CUSTOM_DATA;
    init_vanilla_registry();
    let mut input = grid();
    let common = Spell::read(&craft(&input).unwrap()).unwrap();
    for (index, catalyst) in [
        None,
        Some(&i::EMERALD),
        Some(&i::DIAMOND),
        Some(&i::ECHO_SHARD),
        Some(&i::GOLD_BLOCK),
        Some(&i::NETHERITE_INGOT),
        Some(&i::NETHER_STAR),
        Some(&i::NETHERITE_BLOCK),
    ]
    .into_iter()
    .enumerate()
    {
        let upgrade = |stack: ItemStack| match catalyst {
            None => stack,
            Some(item) => graded(stack, ItemStack::new(item)),
        };
        let multiplier = 10_f64.powf(index as f64 / 7.);
        input[8] = upgrade(ItemStack::new(&i::ARROW));
        let wand = craft(&input).unwrap();
        let reach = Spell::read(&wand).unwrap();
        let expected = common.radius() * (1. + 0.5 * multiplier);
        assert!((reach.radius() - expected).abs() < 1e-8);
        let data = wand.get(CUSTOM_DATA).unwrap();
        let raw = data
            .as_compound()
            .string("ancestry_links_v1")
            .unwrap()
            .to_string();
        let links: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(links[0]["after"], format!("{expected:.2}"));
        input[8] = upgrade(ItemStack::new(&i::DIAMOND));
        let power = Spell::read(&craft(&input).unwrap()).unwrap();
        assert!((power.damage() / common.damage() - 1. - 0.35 * multiplier as f32).abs() < 1e-5);
        input[8] = ItemStack::empty();
        input[3] = upgrade(ItemStack::new(&i::SPRUCE_PLANKS));
        let wood = Spell::read(&craft(&input).unwrap()).unwrap();
        assert!((wood.range() - 24. - 12. * multiplier).abs() < 1e-8);
        input[3] = ItemStack::new(&i::OAK_PLANKS);
    }
    input[8] = graded(
        ItemStack::new(&i::RABBIT_FOOT),
        ItemStack::new(&i::NETHERITE_BLOCK),
    );
    assert_eq!(Spell::read(&craft(&input).unwrap()).unwrap().mana(), 1);
}

#[test]
fn bench_restores_exact_sockets_and_only_binds_one_per_input() {
    init_vanilla_registry();
    let mut input = grid();
    input[0] = ItemStack::new(&i::FEATHER);
    input[3] = graded(ItemStack::new(&i::OAK_PLANKS), ItemStack::new(&i::DIAMOND));
    input[4] = input[4].copy_with_count(12);
    input[5] = ItemStack::new(&i::ARROW).copy_with_count(32);
    input[7] = graded(ItemStack::new(&i::ARROW), ItemStack::new(&i::DIAMOND));
    input[8] = ItemStack::new(&i::MILK_BUCKET);
    let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    bench[4] = steel_registry::ItemStackTemplate::from_stack(&craft(&input).unwrap())
        .unwrap()
        .create();
    let mut edited = unpack(&bench).unwrap();
    for (actual, expected) in edited.iter().zip(&input) {
        assert!(ItemStack::matches(actual, &expected.copy_with_count(1)));
    }
    edited[5] = ItemStack::empty();
    edited[6] = ItemStack::new(&i::SLIME_BALL);
    edited.swap(6, 7);
    bench[4] = craft(&edited).unwrap();
    let spell = Spell::read(&bench[4]).unwrap();
    assert_eq!(spell.runes, [Rune::Reach, Rune::Bounce, Rune::Cleanse]);
    for (actual, expected) in unpack(&bench).unwrap().iter().zip(&edited) {
        assert!(ItemStack::matches(actual, expected));
    }
}

#[test]
fn bench_requires_a_lone_centered_wand_with_matching_contents() {
    use steel_registry::data_components::vanilla_components::CONTAINER;
    init_vanilla_registry();
    let mut bench = grid();
    bench[4] = craft(&bench).unwrap();
    assert!(unpack(&bench).is_none());
    assert!(craft(&bench).is_none());
    bench[1] = ItemStack::empty();
    bench[3] = ItemStack::empty();
    bench.swap(0, 4);
    assert!(unpack(&bench).is_none());
    bench.swap(0, 4);
    assert!(unpack(&bench[..5]).is_none());
    let mut other = grid();
    other[5] = ItemStack::new(&i::DIAMOND);
    let other = craft(&other).unwrap();
    bench[4].set(CONTAINER, other.get(CONTAINER).unwrap().to_owned());
    assert!(unpack(&bench).is_none());
    bench[4].remove(CONTAINER);
    assert!(unpack(&bench).is_none());
}

fn rune_sigil(r: Rune) -> ItemStack {
    use steel_registry::data_components::{CustomData, vanilla_components::CUSTOM_DATA};
    let mut tag = simdnbt::owned::NbtCompound::new();
    tag.insert(
        "ancestry_sigil_v1",
        format!(r#"[{{"Rune":"{r:?}"}},"Common"]"#),
    );
    let mut stack = ItemStack::new(&i::PAPER);
    stack.set(CUSTOM_DATA, CustomData::try_from_compound(tag).unwrap());
    stack
}

#[test]
fn all_ordered_modifier_pairs_bind_unpack_and_resolve() {
    init_vanilla_registry();
    assert_eq!(Rune::ALL.len(), 81);
    assert_eq!(Wood::ALL.len(), 12);
    assert_eq!(Element::ALL.len(), 13);
    let mut input = grid();
    let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    for &a in Rune::ALL {
        input[5] = rune_sigil(a);
        for &b in Rune::ALL {
            input[8] = rune_sigil(b);
            bench[4] = craft(&input).unwrap_or_else(|| panic!("rejected {a:?} + {b:?}"));
            let s = Spell::read(&bench[4]).unwrap();
            assert_eq!(s.runes, [a, b]);
            assert!(s.range().is_finite() && s.radius().is_finite() && s.damage().is_finite());
            assert!((1..=mana::CAP).contains(&s.mana()));
            assert!(unpack(&bench).is_some());
            for &e in Element::ALL {
                let mut mixed = Spell::read(&bench[4]).unwrap();
                mixed.elements[0] = e;
                assert!(mixed.damage().is_finite() && mixed.speed() > 0.);
            }
        }
    }
}

#[test]
fn barrier_protects_before_flight_and_does_not_refill_on_arrival() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_raise");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Shield", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8., 64., 8.)).unwrap();
    let book = Wands::default();
    let mut input = grid();
    input[5] = ItemStack::new(&i::GLASS);
    let s = Arc::new(Spell::read(&craft(&input).unwrap()).unwrap());
    book.launch(&p, Arc::clone(&s), 0, false);
    assert_eq!(book.defend(&p, 8., false, None, 0), 2.);
    book.resolve(&p, &s, p.position(), None, DVec3::Z, 1);
    assert_eq!(book.defend(&p, 8., false, None, 1), 8.);
    book.reset(p.uuid());
}

#[test]
fn delayed_periodic_cast_is_finite_and_interception_and_barrier_stack() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_conditions");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Gates", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8., 64., 8.)).unwrap();
    let book = Wands::default();
    let mut input = grid();
    for (slot, r) in [
        Rune::DelayedCast,
        Rune::Periodic,
        Rune::Barrier,
        Rune::Interception,
    ]
    .into_iter()
    .enumerate()
    {
        input[slot + 5] = rune_sigil(r);
    }
    let s = Arc::new(Spell::read(&craft(&input).unwrap()).unwrap());
    book.begin(&p, s, 0, true, 0);
    for tick in 1..=300 {
        book.tick(tick);
        if [100, 160, 220].contains(&tick) {
            assert_eq!(book.defend(&p, 12., true, None, tick), 0.);
            assert_eq!(book.defend(&p, 12., true, None, tick), 6.);
        } else if tick % 10 == 0 {
            assert_eq!(book.defend(&p, 12., true, None, tick), 12.);
        }
    }
    book.reset(p.uuid());
}

#[test]
fn structures_expire_without_erasing_replacements_and_smelting_uses_registry() {
    use steel_registry::vanilla_blocks as b;
    use steel_utils::types::UpdateFlags;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_build");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Builder", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8., 64., 8.)).unwrap();
    let book = Wands::default();
    let mut input = grid();
    input[5] = ItemStack::new(&i::SCAFFOLDING);
    input[6] = ItemStack::new(&i::LANTERN);
    let s = Arc::new(Spell::read(&craft(&input).unwrap()).unwrap());
    let at = BlockPos::new(4, 70, 4);
    book.resolve(&p, &s, at.get_center(), None, DVec3::Z, 0);
    assert_eq!(w.get_block_state(at), b::LIGHT.default_state());
    assert_eq!(
        w.get_block_state(at.below()),
        b::LIGHT_BLUE_STAINED_GLASS.default_state()
    );
    w.set_block(
        at.below(),
        b::STONE.default_state(),
        UpdateFlags::UPDATE_ALL,
    );
    book.tick(12 * SECOND);
    assert_eq!(w.get_block_state(at.below()), b::STONE.default_state());
    assert_eq!(
        w.get_block_state(at.below().south()),
        b::AIR.default_state()
    );
    book.tick(30 * SECOND);
    assert_eq!(w.get_block_state(at), b::AIR.default_state());
    let mut stack = ItemStack::new(&i::RAW_IRON).copy_with_count(4);
    terrain::smelt(&mut stack);
    assert!(stack.is(&i::IRON_INGOT) && stack.count() == 4);
}

#[test]
fn raw_and_upgraded_modifier_items_agree() {
    init_vanilla_registry();
    for (item, rune) in [
        (&i::TARGET, Rune::Homing),
        (&i::ENDER_PEARL, Rune::Blink),
        (&i::ELYTRA, Rune::Glide),
        (&i::TOTEM_OF_UNDYING, Rune::Resurrection),
    ] {
        let mut input = grid();
        input[5] = ItemStack::new(item);
        assert_eq!(Spell::read(&craft(&input).unwrap()).unwrap().runes, [rune]);
        input[5] = graded(ItemStack::new(item), ItemStack::new(&i::DIAMOND));
        assert_eq!(Spell::read(&craft(&input).unwrap()).unwrap().runes, [rune]);
    }
}

#[test]
fn previous_bindings_return_the_original_raw_ingredients() {
    use steel_registry::data_components::vanilla_components::CONTAINER;
    init_vanilla_registry();
    let mut input = grid();
    input[5] = rune_sigil(Rune::Homing);
    input[8] = rune_sigil(Rune::Totem);
    let mut old = craft(&input).unwrap();
    input[5] = ItemStack::new(&i::ENDER_PEARL);
    input[8] = ItemStack::new(&i::TOTEM_OF_UNDYING);
    let raw = craft(&input).unwrap();
    old.set(CONTAINER, raw.get(CONTAINER).unwrap().to_owned());
    let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
    bench[4] = old;
    let recovered = unpack(&bench).unwrap();
    assert!(recovered[5].is(&i::ENDER_PEARL));
    assert!(recovered[8].is(&i::TOTEM_OF_UNDYING));
}

#[test]
fn custom_modifier_sigils_can_be_inscribed_and_upgraded() {
    use steel_registry::data_components::vanilla_components::CUSTOM_NAME;
    use text_components::TextComponent;
    init_vanilla_registry();
    for name in [
        "Recoil",
        "Cultivation",
        "Weathercall",
        "Familiar",
        "Possession",
        "Totem",
        "Reflection",
        "Second Wind",
        "Periodic",
        "Mana Reservoir",
        "Mana Wellspring",
    ] {
        let mut paper = ItemStack::new(&i::PAPER);
        paper.set(CUSTOM_NAME, TextComponent::plain(name));
        let mut input = grid();
        input[5] = graded(paper.copy_with_count(1), ItemStack::empty());
        let base = Spell::read(&craft(&input).unwrap()).unwrap();
        input[5] = graded(paper, ItemStack::new(&i::NETHERITE_BLOCK));
        let upgraded = Spell::read(&craft(&input).unwrap()).unwrap();
        assert_eq!(base.runes, upgraded.runes);
        let factor = if name == "Reflection" { 8. } else { 10. };
        assert!((upgraded.stat_at(0) - base.stat_at(0) * factor).abs() < 1e-5);
    }
}

#[test]
fn every_modifier_has_a_live_world_cast_path() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_paths");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Paths", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8., 64., 8.)).unwrap();
    let book = Wands::default();
    for &r in Rune::ALL {
        let mut input = grid();
        input[5] = rune_sigil(r);
        let spell = Arc::new(Spell::read(&craft(&input).unwrap()).unwrap());
        book.resolve(&p, &spell, DVec3::new(8., 66., 9.), None, DVec3::Z, 1);
        book.tick(2);
        book.reset(p.uuid());
    }
}

#[test]
fn bound_wands_and_staves_stay_in_the_main_hand() {
    use crate::player::player_inventory::PlayerInventory;
    init_vanilla_registry();
    let mut input = grid();
    for handle in [
        ItemStack::empty(),
        ItemStack::new(&i::OAK_PLANKS),
        ItemStack::new(&i::DARK_OAK_PLANKS),
    ] {
        input[3] = handle;
        let wand = craft(&input).unwrap();
        let mut bag = PlayerInventory::new();
        assert!(!bag.can_place_item(PlayerInventory::SLOT_OFFHAND, &wand));
        bag.set_item(0, wand.clone());
        bag.set_offhand_item(ItemStack::new(&i::SHIELD));
        assert!(!bag.swap_hands());
        assert_eq!(bag.get_selected_item(), &wand);
        assert!(bag.get_offhand_item().is(&i::SHIELD));
        // Existing saves can still move a legacy offhand binding back out.
        bag.set_item(0, ItemStack::new(&i::STICK));
        bag.set_offhand_item(wand.clone());
        assert!(bag.swap_hands());
        assert_eq!(bag.get_selected_item(), &wand);
        assert!(bag.get_offhand_item().is(&i::STICK));
    }
}

#[test]
fn staff_owns_two_cells_but_only_one_stack_and_rebinds() {
    use crate::player::player_inventory::PlayerInventory;
    init_vanilla_registry();
    let mut inputs = grid();
    let mut bag = PlayerInventory::new();
    for wood in [
        &i::DARK_OAK_PLANKS,
        &i::MANGROVE_PLANKS,
        &i::CRIMSON_PLANKS,
        &i::WARPED_PLANKS,
    ] {
        inputs[3] = ItemStack::new(wood);
        let staff = craft(&inputs).unwrap();
        for edge in [8, 17, 26, 35, PlayerInventory::SLOT_OFFHAND] {
            assert!(!bag.can_place_item(edge, &staff));
        }
        bag.set_item(3, ItemStack::new(&i::STONE));
        assert!(!bag.can_place_item(2, &staff));
        bag.set_item(3, ItemStack::empty());
        assert!(bag.can_place_item(2, &staff));
        bag.set_item(2, staff);
        assert!(bag.get_item(3).is_empty());
        assert!(!bag.can_place_item(3, &ItemStack::new(&i::STONE)));
        for key in [2, 3] {
            bag.set_selected_slot(0);
            bag.try_set_selected_slot_from_packet(key).unwrap();
            assert_eq!(bag.get_selected_slot(), 2);
        }
        let mut bench = std::array::from_fn::<_, 9, _>(|_| ItemStack::empty());
        bench[4] = bag.remove_item(2, 1);
        assert!(bag.can_place_item(3, &ItemStack::new(&i::STONE)));
        let mut reopened = unpack(&bench).unwrap();
        reopened[3] = ItemStack::new(&i::OAK_PLANKS);
        assert!(bag.can_place_item(8, &craft(&reopened).unwrap()));
    }
}

mod defense;
mod stress;

#[test]
fn gunpowder_expands_all_elements_in_any_socket_and_keeps_links() {
    init_vanilla_registry();
    let mut input = grid();
    input[0] = ItemStack::new(&i::BLAZE_POWDER);
    let plain = Spell::read(&craft(&input).unwrap()).unwrap();
    assert_eq!(plain.radius(), 2.5);
    for socket in 5..9 {
        for slot in &mut input[5..] {
            *slot = ItemStack::new(&i::SLIME_BALL);
        }
        input[socket] = ItemStack::new(&i::GUNPOWDER);
        let spell = Spell::read(&craft(&input).unwrap()).unwrap();
        assert_eq!(spell.element_radius(0), 3.75);
        assert_eq!(spell.element_radius(1), 3.75);
        assert_eq!(spell.damage(), plain.damage());
        assert_eq!(spell.range(), plain.range());
        let cue = spell.visual_cue("burst", DVec3::ZERO, DVec3::ZERO, 1.);
        assert_eq!(cue.split_whitespace().nth(9), Some("3.75"));
    }
    input[8] = ItemStack::new(&i::IRON_PICKAXE);
    input[7] = ItemStack::new(&i::GUNPOWDER);
    let mining = Spell::read(&craft(&input).unwrap()).unwrap();
    assert_eq!(mining.radius(), 3.75);
    assert_eq!(mining.stat(Rune::Excavation), 2.25);
    input[8] = ItemStack::new(&i::GUNPOWDER);
    assert_eq!(
        Spell::read(&craft(&input).unwrap()).unwrap().radius(),
        4.375
    );
    input[7] = graded(
        ItemStack::new(&i::GUNPOWDER),
        ItemStack::new(&i::NETHERITE_BLOCK),
    );
    input[8] = ItemStack::new(&i::SLIME_BALL);
    assert_eq!(Spell::read(&craft(&input).unwrap()).unwrap().radius(), 15.);
}

#[test]
fn gunpowder_hits_a_mob_outside_the_original_blast() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_size_radius");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Weaver", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8., 64., 8.)).unwrap();
    let target = |distance| {
        let mob = Arc::new(ZombieEntity::new(
            &steel_registry::vanilla_entities::ZOMBIE,
            next_entity_id(),
            p.position() + DVec3::X * distance,
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::<ZombieEntity>::clone(&mob)).unwrap();
        mob
    };
    let near = target(3.5);
    let far = target(4.5);
    let mut input = grid();
    input[6] = ItemStack::new(&i::SLIME_BALL);
    let burst = |grid: &[ItemStack]| {
        Spell::read(&craft(grid).unwrap()).unwrap().impact(
            &p,
            w,
            p.position() + DVec3::Y,
            1.,
            DVec3::ZERO.into(),
            None,
        );
    };
    let hp = near.get_health();
    burst(&input);
    assert_eq!(near.get_health(), hp);
    input[5] = ItemStack::new(&i::GUNPOWDER);
    burst(&input);
    assert!(near.get_health() < hp);
    assert!(near.has_mob_effect(effects::SLOWNESS));
    assert_eq!(far.get_health(), hp);
}

#[test]
fn size_scales_every_area_stat_in_each_order_without_double_counting() {
    init_vanilla_registry();
    for &r in Rune::ALL {
        if !matches!(r.stat(), Some((Rune::Size, _, _))) && r != Rune::Magnet {
            continue;
        }
        let read = |runes: &[Rune]| {
            let mut input = grid();
            for (slot, &kind) in input[5..].iter_mut().zip(runes) {
                *slot = rune_sigil(kind);
            }
            let spell = Spell::read(&craft(&input).unwrap()).unwrap();
            if r == Rune::Magnet {
                spell.bonus(r)
            } else {
                spell.stat(r)
            }
        };
        let base = read(&[r]);
        for order in [
            [Rune::Size, r, Rune::Haste],
            [r, Rune::Size, Rune::Haste],
            [Rune::Size, Rune::Haste, r],
            [r, Rune::Haste, Rune::Size],
        ] {
            assert!((read(&order) - base * 1.5).abs() < 1e-6, "{order:?}");
        }
        assert!((read(&[Rune::Size, r, Rune::Size]) - base * 2.).abs() < 1e-6);
        assert!((read(&[r, Rune::Size, Rune::Size]) - base * 1.75).abs() < 1e-6);
    }
}

#[test]
fn sponge_hits_liquid_and_drains_the_expanded_radius_with_size_last() {
    use steel_registry::blocks::block_state_ext::BlockStateExt;
    use steel_registry::vanilla_blocks as b;
    use steel_utils::types::UpdateFlags;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_sponge_size");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Drain", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8.5, 64., 8.5)).unwrap();
    let eye = p.position() + DVec3::Y * p.get_eye_height();
    let center = BlockPos::from(eye + p.look_angle() * 3.);
    let side = p.look_angle().cross(DVec3::Y);
    let edge = BlockPos::from(center.get_center() + side * 4.);
    let outside = BlockPos::from(center.get_center() + side * 5.);
    let book = Wands::default();
    let mut input = grid();
    input[5] = ItemStack::new(&i::SPONGE);
    for (now, boosted) in [(0, false), (100, true)] {
        for pos in [center, edge, outside] {
            w.set_block(pos, b::WATER.default_state(), UpdateFlags::UPDATE_ALL);
        }
        if boosted {
            input[7] = ItemStack::new(&i::GUNPOWDER);
        }
        let spell = Arc::new(Spell::read(&craft(&input).unwrap()).unwrap());
        assert_eq!(spell.stat(Rune::Absorption), if boosted { 4.5 } else { 3. });
        book.launch(&p, spell, now, false);
        for tick in now + 1..=now + 5 {
            book.tick(tick);
        }
        assert!(w.get_block_state(center).is_air(), "shot missed the liquid");
        assert_eq!(w.get_block_state(edge).is_air(), boosted);
        assert_eq!(w.get_block_state(outside).get_block(), &b::WATER);
    }
    book.reset(p.uuid());
}

#[test]
fn offensive_splash_and_storm_recheck_pvp_and_mercy_each_pulse() {
    use steel_registry::vanilla_game_rules::PVP;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_storm_players");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let join = |name, pos| {
        let player = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&player), ResetReason::InitialJoin));
        let _ = player.mark_joined_world();
        player.teleport_to(pos).unwrap();
        player.set_client_loaded(true);
        player
    };
    let p = join("Rain", DVec3::new(8., 64., 3.));
    let at = DVec3::new(8., 65., 9.);
    let q = join("Rival", at + DVec3::X * 1.5 - DVec3::Y);
    let mut grid = grid();
    grid[5] = rune_sigil(Rune::Weathercall);
    let s = Arc::new(Spell::read(&craft(&grid).unwrap()).unwrap());
    let book = Wands::default();
    let health = q.get_health();
    assert!(w.set_game_rule(&PVP, true));
    assert_eq!(
        spell_targets(w, &p, at, 10.)
            .iter()
            .map(|e| e.id())
            .collect::<Vec<_>>(),
        [q.id()]
    );
    book.resolve(&p, &s, at, None, DVec3::ZERO, 0);
    assert_eq!(q.get_health(), health - s.damage());
    assert!(q.has_mob_effect(effects::SLOWNESS));
    assert!(!q.has_mob_effect(effects::SPEED));
    let before = q.get_health();
    book.tick(1);
    assert_eq!(q.get_health(), before);
    for n in 1..=2 {
        q.set_damage_cooldown_time(15);
        let previous = q.get_health();
        book.tick(n * SECOND);
        assert_eq!(q.get_health(), previous - s.damage() * 0.25);
        assert!(q.damage_cooldown_time() >= 15);
    }
    let remaining = q.get_health();
    assert!(w.set_game_rule(&PVP, false));
    q.set_damage_cooldown_time(0);
    book.tick(3 * SECOND);
    assert_eq!(q.get_health(), remaining);
    assert!(spell_targets(w, &p, at, 10.).is_empty());
    book.reset(p.uuid());
    assert!(w.set_game_rule(&PVP, true));
    grid[6] = ItemStack::new(&i::HONEYCOMB);
    let mercy = Arc::new(Spell::read(&craft(&grid).unwrap()).unwrap());
    book.resolve(&p, &mercy, at, None, DVec3::ZERO, 100);
    book.tick(100 + SECOND);
    assert_eq!(q.get_health(), remaining);
    assert!(q.has_mob_effect(effects::SPEED));
    assert_eq!(p.get_health(), p.get_max_health());
    book.reset(p.uuid());
}

#[test]
fn staircase_faces_uphill_in_every_direction_and_expires() {
    use steel_registry::{
        blocks::{
            block_state_ext::BlockStateExt,
            properties::{BlockStateProperties, Half},
        },
        vanilla_blocks as b,
    };
    use steel_utils::Direction;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_stairs");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Steps", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8.5, 64., 8.5)).unwrap();
    let book = Wands::default();
    let mut input = grid();
    input[5] = ItemStack::new(&i::STONE_STAIRS);
    let spell = Arc::new(Spell::read(&craft(&input).unwrap()).unwrap());
    let origin = BlockPos::new(8, 70, 8);
    for (n, dir) in [
        Direction::East,
        Direction::South,
        Direction::West,
        Direction::North,
    ]
    .into_iter()
    .enumerate()
    {
        let now = n as u64 * 20 * SECOND;
        let (x, z) = dir.offset_xz();
        book.resolve(
            &p,
            &spell,
            origin.get_center(),
            None,
            dir.offset_vec().as_dvec3(),
            now,
        );
        for i in 0..5 {
            let state = w.get_block_state(origin.offset(i * x, i, i * z));
            assert_eq!(state.get_block(), &b::STONE_STAIRS);
            assert_eq!(state.get_value(&BlockStateProperties::HALF), Half::Bottom);
            assert_eq!(
                state.get_value(&BlockStateProperties::HORIZONTAL_FACING),
                dir
            );
        }
        book.tick(now + 12 * SECOND);
        for i in 0..5 {
            assert!(w.get_block_state(origin.offset(i * x, i, i * z)).is_air());
        }
    }
    book.launch(&p, spell, 100 * SECOND, true);
    let first = p.direction_yaw().relative(p.block_position());
    assert_eq!(w.get_block_state(first).get_block(), &b::STONE_STAIRS);
    book.reset(p.uuid());
}

#[test]
fn channel_requires_binding_pays_each_pulse_and_stops_on_release() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("ancestry_channel");
    let w = &fixture.world;
    for z in -2..=2 {
        for x in -2..=2 {
            insert_ready_full_chunk(w, ChunkPos::new(x, z));
        }
    }
    let p = TestPlayerBuilder::new(Arc::clone(w), "Channel", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8., 64., 8.)).unwrap();
    let mob = Arc::new(ZombieEntity::new(
        &steel_registry::vanilla_entities::ZOMBIE,
        next_entity_id(),
        p.position() + p.look_angle() * 9.,
        Arc::downgrade(w),
    ));
    w.try_add_entity(Arc::<ZombieEntity>::clone(&mob)).unwrap();
    let book = Wands::default();
    let mut input = grid();
    p.inventory.lock().set_selected_item(craft(&input).unwrap());
    book.cast_input(&p, 1, true);
    assert!(book.flight.lock().is_empty());
    input[5] = ItemStack::new(&i::END_ROD);
    let wand = craft(&input).unwrap();
    let spell = Spell::read(&wand).unwrap();
    assert!(spell.channels());
    assert_eq!((spell.recovery(), spell.mana()), (4, 4));
    p.inventory.lock().set_selected_item(wand);
    book.cast(&p, 2);
    book.cast_input(&p, 3, true);
    assert_eq!(book.flight.lock().len(), 1);
    book.tick(3);
    assert!(mob.has_mob_effect(effects::SLOWNESS));
    assert!(book.flight.lock().is_empty());
    book.cast_input(&p, 6, true);
    assert_eq!(book.flight.lock().len(), 1);
    book.tick(7);
    for tick in 8..20 {
        book.tick(tick);
        assert!(book.flight.lock().is_empty());
    }
}

#[test]
fn channel_mines_each_contact_and_spends_one_range_budget() {
    use steel_registry::{blocks::block_state_ext::BlockStateExt, vanilla_blocks as b};
    use steel_utils::types::UpdateFlags;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("channel_mining");
    let w = &fixture.world;
    for z in -1..=2 {
        insert_ready_full_chunk(w, ChunkPos::new(0, z));
    }
    let p = TestPlayerBuilder::new(Arc::clone(w), "Miner", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8.5, 64., 8.5)).unwrap();
    let eye = p.position() + DVec3::Y * p.get_eye_height();
    let at = |d: f64| BlockPos::from(eye + p.look_angle() * d);
    let place = |d| w.set_block(at(d), b::STONE.default_state(), UpdateFlags::UPDATE_ALL);
    let gone = |d| w.get_block_state(at(d)).is_air();
    let book = Wands::default();
    let mut input = grid();
    input[5] = ItemStack::new(&i::END_ROD);
    input[6] = ItemStack::new(&i::IRON_PICKAXE);
    let shoot = |input: &[ItemStack; 9], now| {
        p.inventory.lock().set_selected_item(craft(input).unwrap());
        book.cast_input(&p, now, true);
        assert_eq!(book.flight.lock().len(), 1);
        book.tick(now);
        assert!(book.flight.lock().is_empty());
    };
    for d in [4., 9., 28., 36., 37.] {
        place(d);
    }
    shoot(&input, 1);
    assert!(gone(4.) && !gone(9.));
    shoot(&input, 5);
    assert!(gone(9.) && !gone(28.));
    shoot(&input, 9);
    assert!(!gone(28.));
    input[7] = ItemStack::new(&i::ARROW);
    shoot(&input, 13);
    assert!(gone(28.));
    shoot(&input, 17);
    assert!(gone(36.) && !gone(37.));
    input[7] = ItemStack::new(&i::SLIME_BALL);
    place(5.);
    place(-6.);
    shoot(&input, 21);
    assert!(gone(5.) && gone(-6.));
    place(10.);
    place(-9.);
    shoot(&input, 25);
    assert!(gone(10.) && !gone(-9.));
    input[7] = ItemStack::new(&i::ARROW);
    input[8] = ItemStack::new(&i::ARROW);
    place(6.);
    shoot(&input, 29);
    assert!(gone(6.), "a missing far chunk must not hide nearby walls");
}

#[test]
fn channel_reach_and_width_are_independent_of_socket_order() {
    init_vanilla_registry();
    for items in [
        [&i::END_ROD, &i::GUNPOWDER, &i::ARROW],
        [&i::ARROW, &i::END_ROD, &i::GUNPOWDER],
        [&i::GUNPOWDER, &i::ARROW, &i::END_ROD],
    ] {
        let mut input = grid();
        for (slot, item) in input[5..].iter_mut().zip(items) {
            *slot = ItemStack::new(item);
        }
        let s = Spell::read(&craft(&input).unwrap()).unwrap();
        assert_eq!((s.range(), s.radius()), (36., 3.75));
        let cue = s.visual_cue("beam", DVec3::ZERO, DVec3::Z, 0.);
        assert!(cue.ends_with(" 3.75"));
        assert!(
            s.visual_cue("beam", DVec3::ZERO, DVec3::Z, 4.)
                .ends_with(" 0 continuation")
        );
    }
}

#[test]
fn solar_channel_advances_until_contact_or_range() {
    use steel_registry::{blocks::block_state_ext::BlockStateExt, vanilla_blocks as b};
    use steel_utils::types::UpdateFlags;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("solar_channel");
    let w = &fixture.world;
    for z in 0..=2 {
        insert_ready_full_chunk(w, ChunkPos::new(0, z));
    }
    let p = TestPlayerBuilder::new(Arc::clone(w), "Solar", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(8.5, 64., 8.5)).unwrap();
    let eye = p.position() + DVec3::Y * p.get_eye_height();
    let pos = BlockPos::from(eye + p.look_angle() * 6.);
    w.set_block(pos, b::STONE.default_state(), UpdateFlags::UPDATE_ALL);
    let mut input = grid();
    input[1] = ItemStack::new(&i::BLAZE_POWDER);
    input[2] = ItemStack::new(&i::GLOWSTONE_DUST);
    input[5] = ItemStack::new(&i::END_ROD);
    input[6] = ItemStack::new(&i::IRON_PICKAXE);
    p.inventory.lock().set_selected_item(craft(&input).unwrap());
    let book = Wands::default();
    book.cast_input(&p, 1, true);
    for tick in 1..=6 {
        book.tick(tick);
        assert_eq!(book.flight.lock().len(), 1);
        assert!(!w.get_block_state(pos).is_air());
    }
    book.tick(7);
    assert!(w.get_block_state(pos).is_air());
    assert!(book.flight.lock().is_empty());
    book.cast_input(&p, 10, true);
    for tick in 10..39 {
        book.tick(tick);
        assert_eq!(book.flight.lock().len(), 1);
    }
    book.tick(39);
    assert!(book.flight.lock().is_empty());
}

#[test]
fn lingering_checks_occupants_and_expires_with_lasting() {
    use steel_registry::vanilla_game_rules::PVP;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_lingering");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    assert!(w.set_game_rule(&PVP, true));
    let outside = DVec3::new(8., 64., 3.);
    let at = DVec3::new(8., 64., 9.);
    let join = |name| {
        let player = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&player), ResetReason::InitialJoin));
        let _ = player.mark_joined_world();
        player.teleport_to(outside).unwrap();
        player.set_client_loaded(true);
        player
    };
    let p = join("Mage");
    let q = join("Visitor");
    let mut input = grid();
    input[6] = ItemStack::new(&i::DRAGON_BREATH);
    for (start, duration) in [(0, 80), (200, 120)] {
        let wand = craft(&input).unwrap();
        let s = Arc::new(Spell::read(&wand).unwrap());
        assert_eq!(s.stat(Rune::Lingering) * 20., duration as f64);
        let book = Wands::default();
        book.resolve(&p, &s, at, None, DVec3::Z, start);
        let hp = q.get_health();
        q.teleport_to(at).unwrap();
        q.set_damage_cooldown_time(0);
        book.tick(start + 9);
        assert_eq!(q.get_health(), hp);
        book.tick(start + 10);
        assert_eq!(q.get_health(), hp - s.damage() * 0.25);
        assert!(!q.has_mob_effect(effects::SLOWNESS));
        q.teleport_to(outside).unwrap();
        q.set_damage_cooldown_time(0);
        book.tick(start + 20);
        assert_eq!(q.get_health(), hp - s.damage() * 0.25);
        q.teleport_to(at).unwrap();
        book.tick(start + duration - 10);
        assert_eq!(q.get_health(), hp - s.damage() * 0.25 - s.damage() * 0.25);
        q.set_damage_cooldown_time(0);
        book.tick(start + duration);
        assert_eq!(q.get_health(), hp - s.damage() * 0.25 - s.damage() * 0.25);
        q.teleport_to(outside).unwrap();
        input[5] = ItemStack::new(&i::LAPIS_LAZULI);
    }
}
