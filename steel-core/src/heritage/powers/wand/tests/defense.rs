use super::*;
use steel_registry::vanilla_game_rules::PVP;

fn ice(runes: &[Rune]) -> Arc<Spell> {
    let mut input = grid();
    for (slot, &rune) in runes.iter().enumerate() {
        input[5 + slot] = rune_sigil(rune);
    }
    Arc::new(Spell::read(&craft(&input).unwrap()).unwrap())
}

#[test]
fn wand_duel_respects_cover_pvp_and_interception() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_duel");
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
    let origin = DVec3::new(7.5, 64., 4.5);
    let caster = join("Caster", origin);
    let dir = caster.look_angle();
    let defender = join("Defender", origin + dir * 7.);
    let book = Wands::default();
    let fire = |now, runes: &[Rune]| {
        book.launch(&caster, ice(runes), now, false);
        for tick in now + 1..=now + 20 {
            book.tick(tick);
        }
        assert!(book.flight.lock().is_empty());
    };
    let eye = origin + DVec3::Y * caster.get_eye_height();
    let health = defender.get_health();
    for (now, rune, offset) in [(0, Rune::Wall, 4.), (300, Rune::Dome, 7.)] {
        book.resolve(
            &defender,
            &ice(&[rune]),
            origin + dir * offset,
            None,
            dir,
            now,
        );
        assert!(!visible(w, eye, eye + dir * 7.));
        fire(now, &[]);
        assert_eq!(defender.get_health(), health);
        book.tick(now + 12 * SECOND);
        assert!(visible(w, eye, eye + dir * 7.));
    }
    book.launch(&defender, ice(&[Rune::Interception]), 600, true);
    assert!(w.set_game_rule(&PVP, false));
    fire(600, &[]);
    assert!(w.set_game_rule(&PVP, true));
    fire(620, &[Rune::Mercy]);
    assert_eq!(
        book.intercept(
            w,
            std::slice::from_ref(&defender),
            &ice(&[]),
            eye,
            eye - dir,
            640
        ),
        None
    );
    fire(640, &[Rune::Swift, Rune::Echo, Rune::Split]);
    assert_eq!(defender.get_health(), health);
    assert_eq!(book.defend(&defender, 4., true, None, 660), 4.);
    book.launch(&defender, ice(&[Rune::Reflection]), 661, true);
    book.launch(&caster, ice(&[Rune::Reflection]), 661, true);
    assert!(opponents(&caster, &defender));
    let damage = ice(&[]).damage();
    fire(662, &[]);
    assert_eq!(defender.get_health(), health - damage);
    assert_eq!(caster.get_health(), health - damage * 0.25);
}

#[test]
fn counter_circle_and_signatures_are_balanced() {
    use Element::*;
    let mut seen = Vec::new();
    let mut modifiers = Vec::new();
    let mut e = Water;
    for _ in Element::ALL {
        assert!(!seen.contains(&e));
        seen.push(e);
        let mut counts = [0; 5];
        for &other in Element::ALL {
            let score = e.matchup(other);
            assert_eq!(score, -other.matchup(e));
            counts[match score {
                -30 => 0,
                -15 => 1,
                0 => 2,
                15 => 3,
                30 => 4,
                _ => panic!("invalid matchup"),
            }] += 1;
        }
        assert_eq!(e.matchup(Divine), 0);
        let expected = match e {
            Divine => [0, 0, 13, 0, 0],
            Cosmic => [1, 2, 8, 2, 0],
            Void => [0, 2, 8, 2, 1],
            Venom | Dark => [1, 2, 8, 1, 1],
            Light | Lightning => [1, 1, 8, 2, 1],
            _ => [1, 2, 7, 2, 1],
        };
        assert_eq!(counts, expected, "{e:?}");
        let (next, _, modifier) = e.affinities();
        assert!(!modifiers.contains(&modifier));
        modifiers.push(modifier);
        e = next;
    }
    assert_eq!(e, Water);
    assert_eq!(Water.matchup(Fire), 30);
    assert_eq!(Fire.matchup(Ice), 15);
    assert_eq!(Fire.matchup(Nature), 30);
    assert_eq!(Earth.matchup(Fire), 15);
}

fn wand(elements: &[Element], runes: &[Rune]) -> Arc<Spell> {
    Arc::new(serde_json::from_value(serde_json::json!({"wood":"Birch","elements":elements,"runes":runes,"directed":true,"exponential":true})).unwrap())
}

#[test]
fn signatures_apply_once_to_matching_modifiers_and_links() {
    use Element::*;
    use Rune::*;
    for &e in Element::ALL {
        let r = e.affinities().2;
        let other = e.affinities().0;
        let matching = wand(&[e, e, other], &[r]);
        let neutral = wand(&[other], &[r]);
        let value = |s: &Spell| {
            if r == Relay {
                s.relay_range()
            } else if r.stat().is_some() {
                s.stat(r)
            } else {
                s.bonus(r)
            }
        };
        assert!(
            (value(&matching) / value(&neutral) - 1.15).abs() < 1e-6,
            "{e:?}"
        );
        assert_eq!(matching.synergy(other.affinities().2), 1.15);
        assert_eq!(neutral.synergy(r), 1.);
    }
    let linked = wand(&[Water], &[Power, Barrier]);
    assert!((linked.stat(Barrier) - 6. * 1.35 * 1.15).abs() < 1e-6);
    assert!((wand(&[Earth], &[Power, Mend]).bonus(Mend) - 1.35 * 1.15).abs() < 1e-6);
    assert!((wand(&[Lightning], &[Relay]).relay_range() - 9.2).abs() < 1e-6);
    assert!((wand(&[Fire], &[Split]).bonus(Split) - 1.15).abs() < 1e-6);
}

#[test]
fn mixed_matchups_cancel_and_reverse() {
    use Element::*;
    assert_eq!(wand(&[Water, Dark], &[]).edge(&[Fire, Earth]), 0.0375);
    assert_eq!(wand(&[Water, Nature], &[]).edge(&[Fire]), 0.);
    for &a in Element::ALL {
        for &b in Element::ALL {
            let attack = wand(&[a, b, Fire], &[]);
            for &c in Element::ALL {
                let defense = wand(&[c, Water, Ice], &[]);
                let score = attack.edge(&defense.elements);
                assert_eq!(score, -defense.edge(&attack.elements));
                assert!(score.abs() <= 0.30);
                assert_eq!(score, attack.edge(&[Ice, c, Water]));
            }
        }
    }
}

#[test]
fn elemental_cover_and_interception_follow_the_same_matchup() {
    use Element::*;
    use Rune::*;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_affinity_cover");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let defender = TestPlayerBuilder::new(Arc::clone(w), "Keeper", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&defender), ResetReason::InitialJoin));
    let _ = defender.mark_joined_world();
    let origin = DVec3::new(7.5, 64., 9.5);
    defender.teleport_to(origin).unwrap();
    defender.set_client_loaded(true);
    let book = Wands::default();
    let center = defender.bounding_box().center();
    let start = center - DVec3::Z * 7.;
    for (attack, radius) in [(Water, 2.1), (Nature, 3.9), (Ice, 3.45), (Fire, 3.)] {
        book.launch(&defender, wand(&[Fire], &[Interception]), 0, true);
        let at = book
            .intercept(
                w,
                std::slice::from_ref(&defender),
                &wand(&[attack], &[]),
                start,
                center,
                1,
            )
            .unwrap();
        assert!((at.distance(center) - radius).abs() < 1e-6);
    }
    for (now, kind, element, lifetime) in [(20, Wall, Water, 168), (400, Dome, Nature, 312)] {
        let pos = if kind == Wall {
            origin - DVec3::Z * 4.
        } else {
            origin
        };
        book.resolve(&defender, &wand(&[Fire], &[kind]), pos, None, DVec3::Z, now);
        let wall = w.clip(start, center, ClipBlockShape::Collider, ClipFluid::None);
        assert!(!wall.miss);
        book.effects
            .terrain
            .strike(w, wall.block_pos, &wand(&[element], &[]), now + 1);
        book.tick(now + lifetime - 1);
        assert!(!visible(w, start, center));
        book.tick(now + lifetime);
        assert!(visible(w, start, center));
        book.tick(now + 320);
    }
}

fn familiar_wand(runes: &[Rune]) -> Arc<Spell> {
    Arc::new(
        serde_json::from_value(serde_json::json!({
            "wood":"Birch","elements":["Fire"],"runes":runes,"directed":true,"exponential":true
        }))
        .unwrap(),
    )
}

#[test]
fn escort_must_reach_each_lane_before_it_can_guard() {
    use Rune::*;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("guard_lanes");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let origin = DVec3::new(7.5, 64., 7.5);
    let join = |name, pos| {
        let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        p.teleport_to(pos).unwrap();
        p.set_client_loaded(true);
        p
    };
    let owner = join("Guarded", origin);
    let rival = join("Rival", origin + DVec3::Z * 7.);
    owner.set_rotation((0., 0.));
    let book = Wands::default();
    let cast = familiar_wand(&[Familiar, Barrier, Fortification, Interception]);
    book.launch(&owner, cast, 0, true);
    let body = w
        .get_entities_in_aabb_matching(
            &steel_utils::WorldAabb::of_size(origin, 12., 12., 12.),
            |e| e.base().familiar_owner.get().is_some(),
        )
        .pop()
        .unwrap();
    let shot = |dir, now| book.screen(owner.as_ref(), rival.as_ref(), dir, 10., true, None, now);
    assert_eq!(book.defend(&owner, 10., true, None, 0), 10.);
    assert_eq!(shot(DVec3::Z, 0), 10.);
    let mut last = body.position();
    for tick in 1..=38 {
        book.tick(tick);
        assert!(body.position().distance(last) <= 0.301);
        last = body.position();
    }
    assert_eq!(shot(DVec3::Z, 38), 0., "one interception");
    assert!(
        (shot(DVec3::Z, 38) - 2.5).abs() < 0.001,
        "finite barrier plus fortification"
    );
    assert!(
        (shot(DVec3::Z, 38) - 8.5).abs() < 0.001,
        "barrier was spent"
    );
    rival.teleport_to(origin - DVec3::X * 7.).unwrap();
    assert_eq!(shot(-DVec3::X, 39), 10., "flank must be exposed");
    for tick in 39..=72 {
        book.tick(tick);
    }
    assert!(
        (shot(-DVec3::X, 72) - 8.5).abs() < 0.001,
        "reposition to the actual attacker"
    );
    body.set_removed(crate::entity::RemovalReason::Discarded);
    assert_eq!(shot(-DVec3::X, 73), 10.);
}

#[test]
fn support_and_inherited_flight_are_bound_to_the_familiar() {
    use Rune::*;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("companion_roles");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let owner = TestPlayerBuilder::new(Arc::clone(w), "Caller", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&owner), ResetReason::InitialJoin));
    let _ = owner.mark_joined_world();
    let origin = DVec3::new(7., 64., 7.);
    owner.teleport_to(origin).unwrap();
    owner.set_rotation((0., 0.));
    let book = Wands::default();
    let allies = || {
        w.get_entities_in_aabb_matching(
            &steel_utils::WorldAabb::of_size(origin, 22., 22., 22.),
            |e| e.base().familiar_owner.get().is_some(),
        )
    };
    book.launch(
        &owner,
        familiar_wand(&[Familiar, Mercy, Mend, Ward]),
        0,
        true,
    );
    owner.set_health(10.);
    owner.set_absorption_amount(0.);
    for tick in 1..=50 {
        book.tick(tick);
    }
    assert!(owner.get_health() > 10.);
    assert!(allies()[0].position().z < origin.z);
    book.reset(owner.uuid());
    let z = Arc::new(ZombieEntity::new(
        &steel_registry::vanilla_entities::ZOMBIE,
        next_entity_id(),
        origin + DVec3::Z * 6.,
        Arc::downgrade(w),
    ));
    w.try_add_entity(Arc::<ZombieEntity>::clone(&z)).unwrap();
    let before = z.get_health();
    book.launch(
        &owner,
        familiar_wand(&[Familiar, Inheritance, Fork, Echo]),
        51,
        true,
    );
    let mut forked = false;
    for tick in 52..=120 {
        book.tick(tick);
        let bolts = book.flight.lock();
        forked |= bolts
            .iter()
            .filter(|b| matches!(b.stage, Stage::Primary) && b.inherited.is_some())
            .count()
            >= 2;
        assert_eq!(allies().len(), 1);
    }
    assert!(forked, "missing inherited fork");
    assert!(z.get_health() < before, "inherited volley missed");
    allies()[0].set_removed(crate::entity::RemovalReason::Discarded);
    book.tick(121);
    assert!(book.flight.lock().is_empty());
}

#[test]
fn familiar_cover_waits_for_position_and_leaves_rear_open() {
    use Rune::*;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    for (name, cover) in [("escort_wall", Wall), ("escort_dome", Dome)] {
        let fixture = fresh_test_world(name);
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let origin = DVec3::new(7.5, 64., 7.5);
        let join = |name, pos| {
            let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
            assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
            let _ = p.mark_joined_world();
            p.teleport_to(pos).unwrap();
            p.set_client_loaded(true);
            p
        };
        let owner = join("Guarded", origin);
        let rival = join("Rival", origin + DVec3::Z * 7.);
        owner.set_rotation((0., 0.));
        let book = Wands::default();
        book.launch(&owner, familiar_wand(&[Familiar, cover]), 0, true);
        book.screen(owner.as_ref(), rival.as_ref(), DVec3::Z, 10., true, None, 0);
        let clear = |dir: DVec3| visible(w, origin + DVec3::Y, origin + DVec3::Y + dir * 7.);
        book.tick(1);
        assert!(clear(DVec3::Z));
        for tick in 2..=35 {
            book.tick(tick);
        }
        assert!(!clear(DVec3::Z), "{cover:?} missing");
        assert!(clear(-DVec3::Z));
    }
}

#[test]
fn lasting_extends_only_the_linked_summon() {
    use Rune::*;
    init_vanilla_registry();
    for (kind, seconds) in [
        (Familiar, 30),
        (Swarm, 20),
        (Sentinel, 20),
        (Resurrection, 20),
    ] {
        let mut input = grid();
        input[5] = ItemStack::new(&i::LAPIS_LAZULI);
        input[6] = rune_sigil(kind);
        let boosted = Spell::read(&craft(&input).unwrap()).unwrap();
        assert_eq!(boosted.summon_ticks(kind), seconds * SECOND * 3 / 2);
        input.swap(5, 6);
        let normal = Spell::read(&craft(&input).unwrap()).unwrap();
        assert_eq!(normal.summon_ticks(kind), seconds * SECOND);
        if kind == Familiar {
            assert_eq!(boosted.recovery(), 60 * SECOND);
            assert_eq!(normal.recovery(), 45 * SECOND);
            assert_eq!(normal.familiar_health(), boosted.familiar_health());
        }
    }
    let capped = familiar_wand(&[Lasting, Familiar, Lasting, Familiar]);
    assert_eq!(capped.summon_ticks(Familiar), 60 * SECOND);
    assert_eq!(capped.familiar_count(), 1);
}

#[test]
fn twin_familiars_share_a_cast_and_recovery_across_wands() {
    use Rune::*;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("twin_lifetime");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Twins", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    let origin = DVec3::new(7., 64., 7.);
    p.teleport_to(origin).unwrap();
    let book = Wands::default();
    let pair =
        |tier| {
            Arc::new(serde_json::from_value::<Spell>(serde_json::json!({
        "wood":"Oak","elements":["Fire"],"runes":["Lasting","Familiar","Familiar","Fork"],
        "tiers":["Common","Unique",tier,"Common"],"directed":true,"exponential":true
    })).unwrap())
        };
    assert_eq!(pair("Mythic").familiar_count(), 1);
    let cast = pair("Divine");
    assert_eq!(cast.familiar_count(), 2);
    let mut input = grid();
    input[5] = rune_sigil(Familiar);
    let mut first = craft(&input).unwrap();
    let mut second = craft(&input).unwrap();
    let basic = Spell::read(&first).unwrap();
    book.pay(p.uuid(), &mut first, &basic, 0).unwrap();
    assert!(
        book.pay(p.uuid(), &mut second, &basic, 45 * SECOND - 1)
            .is_err()
    );
    book.pay(p.uuid(), &mut second, &basic, 45 * SECOND)
        .unwrap();
    let count = || {
        w.get_entities_in_aabb_matching(
            &steel_utils::WorldAabb::of_size(origin, 24., 24., 24.),
            |e| !e.is_removed() && e.base().familiar_owner.get().is_some(),
        )
        .len()
    };
    book.launch(&p, Arc::clone(&cast), 45 * SECOND, true);
    book.launch(&p, cast, 45 * SECOND + 1, true);
    assert_eq!(count(), 2);
    for now in 45 * SECOND + 1..90 * SECOND {
        book.tick(now);
    }
    assert_eq!(count(), 2);
    book.tick(90 * SECOND);
    assert_eq!(count(), 0);
}
