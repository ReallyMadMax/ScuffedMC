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
    defender.set_rotation((180., 0.));
    book.launch(&defender, ice(&[Rune::Reflection]), 661, true);
    book.launch(&caster, ice(&[Rune::Reflection]), 661, true);
    assert!(opponents(&caster, &defender));
    let damage = ice(&[]).damage();
    fire(662, &[]);
    assert_eq!(defender.get_health(), health);
    assert_eq!(caster.get_health(), health - damage * 0.25);
    fire(684, &[]);
    assert_eq!(defender.get_health(), health - damage);
    assert_eq!(caster.get_health(), health - damage * 0.25);
    let side = dir.cross(DVec3::Y).normalize();
    let middle = defender.position() + DVec3::Y;
    let players = std::slice::from_ref(&defender);
    let crosses = |offset: f64, now| {
        book.mirror_hit(
            players,
            middle + side * offset - dir * 3.,
            middle + side * offset,
            now,
            None,
        )
        .is_some()
    };
    book.launch(
        &defender,
        wand(&[Element::Ice], &[Rune::Reflection]),
        710,
        true,
    );
    assert!(!crosses(1.25, 710));
    assert!(crosses(0., 710));
    for runes in [
        [Rune::Reflection, Rune::Size],
        [Rune::Size, Rune::Reflection],
    ] {
        book.launch(&defender, wand(&[Element::Ice], &runes), 720, true);
        assert!(crosses(1.25, 720));
        assert!(!crosses(1.55, 720));
        assert!(
            book.mirror_hit(players, middle, middle - dir * 3., 720, None)
                .is_none()
        );
    }
    defender.set_rotation((0., 0.));
    assert!(!crosses(0., 720));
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
            if [other, e].contains(&Void) {
                let bonus = if e == other || [other, e].contains(&Divine) {
                    0
                } else {
                    30
                };
                assert_eq!(score, bonus);
            } else {
                assert_eq!(score, -other.matchup(e));
            }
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
            Cosmic => [1, 2, 8, 1, 1],
            Void => [0, 0, 2, 0, 11],
            Earth => [1, 2, 7, 1, 2],
            Light => [0, 1, 8, 2, 2],
            Lightning => [1, 0, 8, 2, 2],
            Air => [1, 1, 7, 2, 2],
            Venom | Dark => [1, 2, 7, 1, 2],
            _ => [1, 2, 6, 2, 2],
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
fn repeated_elements_double_matchups_once_in_either_direction() {
    use Element::*;
    let fire = wand(&[Fire, Fire], &[]);
    assert_eq!(fire.edge(&[Nature]), 0.60);
    assert_eq!(fire.edge(&[Water]), -0.60);
    assert_eq!(fire.edge(&[Ice]), 0.30);
    assert_eq!(fire.edge(&[Earth]), -0.30);
    assert_eq!(fire.edge(&[Divine]), 0.);
    assert_eq!(fire.edge(&[Nature, Water]), 0.);
    assert_eq!(fire.edge(&[Nature, Nature]), 0.60);
    assert_eq!(wand(&[Water], &[]).edge(&fire.elements), 0.60);
    assert_eq!(wand(&[Water, Fire], &[]).edge(&[Nature]), 0.075);
    assert_eq!(wand(&[Water, Fire], &[]).edge(&[Nature, Nature]), 0.15);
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
                let amplified = attack
                    .elements
                    .iter()
                    .flat_map(|x| defense.elements.iter().map(move |y| (*x, *y)))
                    .filter(|&(x, y)| x != y && [x, y].contains(&Void) && ![x, y].contains(&Divine))
                    .count();
                let sum = score + defense.edge(&attack.elements);
                assert!((sum - 0.60 * amplified as f64 / 9.).abs() < 1e-10);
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
    for (attack, radius) in [
        (&[Water][..], 2.1),
        (&[Nature], 3.9),
        (&[Ice], 3.45),
        (&[Fire], 3.),
        (&[Water, Water], 1.2),
        (&[Nature, Nature], 4.8),
    ] {
        book.launch(&defender, wand(&[Fire], &[Interception]), 0, true);
        let at = book
            .intercept(
                w,
                std::slice::from_ref(&defender),
                &wand(attack, &[]),
                start,
                center,
                1,
            )
            .unwrap();
        assert!((at.distance(center) - radius).abs() < 1e-6);
    }
    for (now, kind, elements, lifetime) in [
        (20, Wall, &[Water][..], 168),
        (400, Dome, &[Nature], 312),
        (800, Wall, &[Water, Water], 96),
        (1200, Dome, &[Nature, Nature], 384),
    ] {
        let pos = if kind == Wall {
            origin - DVec3::Z * 4.
        } else {
            origin
        };
        book.resolve(&defender, &wand(&[Fire], &[kind]), pos, None, DVec3::Z, now);
        let wall = w.clip(start, center, ClipBlockShape::Collider, ClipFluid::None);
        assert!(!wall.miss);
        book.effects.terrain.strike(
            &defender,
            w,
            (wall.block_pos, wall.location),
            &wand(elements, &[]),
            // Keep the 60% boosted hit below the glass breaking threshold.
            0.5,
            now + 1,
        );
        assert!(
            !visible(w, start, center),
            "panel shattered on impact {elements:?}"
        );
        book.tick(now + lifetime - 1);
        assert!(!visible(w, start, center));
        book.tick(now + lifetime);
        assert!(visible(w, start, center));
        book.tick(now + 390);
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
    let shot = |dir, now| {
        book.screen(owner.as_ref(), rival.as_ref(), dir, 10., true, None, now)
            .0
    };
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

#[test]
fn panel_stays_put_and_thorns_respects_pvp() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("fixed_panel");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let join = |name, pos| {
        let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        p.teleport_to(pos).unwrap();
        p.set_client_loaded(true);
        p
    };
    let origin = DVec3::new(7., 64., 7.);
    let defender = join("Guard", origin);
    let dir = defender.look_angle();
    let attacker = join("Bolt", origin + dir * 6.);
    let book = Wands::default();
    book.launch(&defender, ice(&[Rune::Barrier]), 0, true);
    let start = attacker.bounding_box().center();
    let end = defender.bounding_box().center();
    let offset = dir.cross(DVec3::Y).normalize();
    let intersects = |x: f64| {
        book.panel_hit(&attacker, w, start + offset * x, end + offset * x, 1)
            .is_some()
    };
    defender.abilities.lock().invulnerable = true;
    assert!(opponents(&attacker, &defender));
    assert!(
        spell_targets(w, &attacker, end, 4.)
            .iter()
            .any(|e| e.id() == defender.id())
    );
    let hp = defender.get_health();
    book.bolt_damage(&attacker, &defender, &ice(&[]), 1., 1);
    assert_eq!(defender.get_health(), hp);
    assert!(intersects(0.));
    assert!(book.panel_hit(&defender, w, start, end, 1).is_none());
    assert!(w.set_game_rule(&PVP, false));
    assert!(!intersects(0.));
    assert!(w.set_game_rule(&PVP, true));
    defender.abilities.lock().invulnerable = false;
    assert!(intersects(0.99));
    assert!(!intersects(1.25));
    for runes in [[Rune::Size, Rune::Barrier], [Rune::Barrier, Rune::Size]] {
        let spell = wand(&[Element::Ice], &runes);
        for phase in ["panel", "aura"] {
            let cue = spell.visual_cue(phase, end, dir, 1.);
            assert_eq!(cue.split_whitespace().nth(9), Some("1.50"));
        }
        assert_eq!(spell.stat(Rune::Barrier), 6.);
        book.launch(&defender, spell, 0, true);
        assert!(intersects(1.49));
        assert!(!intersects(1.51));
    }
    let stacked = wand(
        &[Element::Ice],
        &[Rune::Size, Rune::Size, Rune::Power, Rune::Barrier],
    );
    assert_eq!(stacked.barrier_radius(), 1.75);
    assert!((stacked.stat(Rune::Barrier) - 8.1).abs() < 1e-6);
    book.launch(&defender, ice(&[Rune::Barrier]), 0, true);
    let before = book.panel_hit(&attacker, w, start, end, 1).unwrap();
    assert_eq!(
        book.screen_panel(&defender, attacker.as_ref(), -dir, 3., 1),
        3.
    );
    assert_eq!(
        book.screen_panel(&defender, attacker.as_ref(), dir, 3., 1),
        0.
    );
    book.launch(&defender, ice(&[Rune::Barrier]), 1, true);
    defender.teleport_to(origin + DVec3::X * 4.).unwrap();
    assert_eq!(book.panel_hit(&attacker, w, start, end, 2), Some(before));
    assert_eq!(book.defend(&defender, 4., false, None, 2), 4.);
    assert_eq!(
        book.absorb_panel(before.0, before.1, Some(&ice(&[])), 4., 2),
        0.
    );
    assert_eq!(
        book.absorb_panel(before.0, before.1, Some(&ice(&[])), 4., 3),
        0.5
    );
    assert!(book.panel_hit(&attacker, w, start, end, 4).is_none());
    // Center is open. A neighbor has lost 25% of the six points absorbed.
    let adjacent = book
        .panel_hit(&attacker, w, start + offset * 0.57, end + offset * 0.57, 4)
        .unwrap();
    assert_eq!(book.absorb_panel(adjacent.0, adjacent.1, None, 6., 4), 0.25);
    assert!(!intersects(0.57));
    assert!(intersects(-0.57));
    book.launch(&defender, ice(&[Rune::Thorns]), 5, true);
    let hp = attacker.get_health();
    for (now, pvp) in [(6, false), (8, true)] {
        assert!(w.set_game_rule(&PVP, pvp));
        book.defend(&defender, 5., false, Some(attacker.id()), now);
        book.tick(now + 1);
        assert_eq!(attacker.get_health(), if pvp { hp - 1. } else { hp });
    }
}

#[test]
fn self_cast_wall_clears_the_caster_and_dome_stays_centered() {
    use steel_registry::vanilla_blocks as b;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_self_cover");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Caster", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    p.teleport_to(DVec3::new(7.5, 64.75, 7.5)).unwrap();
    p.set_client_loaded(true);
    let feet = p.block_position();
    let book = Wands::default();
    let glass = b::LIGHT_BLUE_STAINED_GLASS.default_state();
    for (yaw, dx, dz) in [(0., 0, 1), (90., -1, 0), (180., 0, -1), (-90., 1, 0)] {
        p.set_rotation((yaw, 65.));
        book.launch(&p, ice(&[Rune::Wall]), 0, true);
        for y in 0..3 {
            for side in -2..=2 {
                let pos = feet.offset(dx + side * dz, y, dz - side * dx);
                assert_eq!(
                    w.get_block_state(pos),
                    glass,
                    "wall at {pos:?} for yaw {yaw}"
                );
            }
            assert_eq!(
                w.get_block_state(feet.offset(0, y, 0)),
                b::AIR.default_state()
            );
        }
        book.clear_tiles();
    }
    book.launch(&p, ice(&[Rune::Dome]), 1, true);
    for (x, y, z) in [(0, 3, 0), (3, 0, 0), (-3, 0, 0), (0, 0, 3), (0, 0, -3)] {
        assert_eq!(w.get_block_state(feet.offset(x, y, z)), glass);
    }
}

#[test]
fn glass_cracks_repair_and_ice_cover_resists_fire() {
    use steel_registry::blocks::block_state_ext::BlockStateExt;
    use steel_registry::vanilla_blocks as b;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_glass");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let p = TestPlayerBuilder::new(Arc::clone(w), "Caster", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
    let _ = p.mark_joined_world();
    let origin = DVec3::new(7.5, 64., 4.5);
    p.teleport_to(origin).unwrap();
    p.set_client_loaded(true);
    let book = Wands::default();
    let fire = wand(&[Element::Fire], &[]);
    let strike = |pos: BlockPos, now| {
        book.effects.terrain.strike(
            &p,
            w,
            (pos, pos.get_center()),
            &fire,
            4.5 / fire.damage(),
            now,
        )
    };
    let pos = BlockPos::from(origin + DVec3::Z * 4.);
    for glass in [&b::GLASS, &b::TINTED_GLASS, &b::RED_STAINED_GLASS_PANE] {
        assert!(w.set_block(
            pos,
            glass.default_state(),
            steel_utils::types::UpdateFlags::UPDATE_ALL
        ));
        strike(pos, 0);
        book.tick(220);
        strike(pos, 221);
        assert_eq!(w.get_block_state(pos).get_block(), glass);
        strike(pos, 222);
        assert!(w.get_block_state(pos).is_air());
    }
    book.resolve(
        &p,
        &ice(&[Rune::Wall]),
        pos.get_center(),
        None,
        DVec3::Z,
        300,
    );
    assert_eq!(
        w.get_block_state(pos).get_block(),
        &b::LIGHT_BLUE_STAINED_GLASS
    );
    strike(pos, 301);
    strike(pos, 302);
    assert!(!w.get_block_state(pos).is_air());
    strike(pos, 303);
    assert!(w.get_block_state(pos).is_air());
    book.clear_tiles();
    let mixed = wand(&[Element::Ice, Element::Fire], &[Rune::Wall]);
    book.resolve(&p, &mixed, pos.get_center(), None, DVec3::Z, 310);
    let column = [pos, pos.above(), pos.above().above()].map(|p| w.get_block_state(p).get_block());
    assert!(column.contains(&&b::LIGHT_BLUE_STAINED_GLASS));
    assert!(column.contains(&&b::ORANGE_STAINED_GLASS));
    assert_eq!(column[0], column[2]);
}

#[test]
fn off_center_hits_accumulate_across_connected_glass() {
    use steel_registry::{blocks::block_state_ext::BlockStateExt, vanilla_blocks as b};
    use steel_utils::types::UpdateFlags;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_glass_spread");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let caster = TestPlayerBuilder::new(Arc::clone(w), "Caster", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&caster), ResetReason::InitialJoin));
    let _ = caster.mark_joined_world();
    let book = Wands::default();
    let center = BlockPos::new(7, 64, 7);
    let left = center.west();
    let right = center.east();
    let outer = right.east();
    let separate = center.north().north();
    for pos in [left, center, right, outer, separate] {
        assert!(w.set_block(pos, b::GLASS.default_state(), UpdateFlags::UPDATE_ALL));
    }
    let bolt = wand(&[Element::Ice], &[]);
    // Keep these impacts at half the 9 HP break threshold across balance changes.
    let shoot = |pos: BlockPos, tick| {
        book.effects.terrain.strike(
            &caster,
            w,
            (pos, pos.get_center() - DVec3::Z * 0.5),
            &bolt,
            4.5 / bolt.damage(),
            tick,
        );
    };
    shoot(left, 1);
    shoot(right, 2);
    assert!(!w.get_block_state(center).is_air());
    shoot(center, 3);
    assert!(w.get_block_state(center).is_air());
    assert!(!w.get_block_state(left).is_air());
    assert!(!w.get_block_state(outer).is_air());
    // Inside the radius but disconnected. Even a nearly lethal hit should
    // leave this window intact if no damage jumped across the gap.
    book.effects.terrain.strike(
        &caster,
        w,
        (separate, separate.get_center()),
        &bolt,
        8.95 / bolt.damage(),
        4,
    );
    assert!(!w.get_block_state(separate).is_air());
    // Right already took a direct hit and splash from center. A hit on
    // the outer block shatters right, while outer itself is still intact.
    assert!(!w.get_block_state(right).is_air());
    shoot(outer, 5);
    assert!(w.get_block_state(right).is_air());
    assert!(!w.get_block_state(outer).is_air());
}
#[test]
fn mirror_returns_modified_bolts_and_only_one_continuous_channel() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_reflection");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let join = |name, pos, yaw| {
        let p = TestPlayerBuilder::new(Arc::clone(w), name, next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        p.teleport_to(pos).unwrap();
        p.set_rotation((yaw, 0.));
        p.set_client_loaded(true);
        p
    };
    let caster = join("Shooter", DVec3::new(7.5, 64., 3.5), 0.);
    let defender = join("Mirror", DVec3::new(7.5, 64., 12.5), 180.);
    let book = Wands::default();
    let health = caster.get_health();
    book.launch(&defender, ice(&[Rune::Reflection]), 0, true);
    let swift = ice(&[Rune::Swift, Rune::Echo]);
    book.launch(&caster, Arc::clone(&swift), 1, false);
    for tick in 2..=10 {
        book.tick(tick);
        let flight = book.flight.lock();
        if let Some(bolt) = flight.first()
            && matches!(bolt.reflection, Flight::Returning(_))
        {
            assert_eq!(caster.get_health(), health);
            assert!(Arc::ptr_eq(&bolt.spell, &swift));
            let at = bolt.pos;
            drop(flight);
            book.tick(tick + 1);
            assert!((book.flight.lock()[0].pos.distance(at) - swift.speed()).abs() < 1e-6);
            break;
        }
    }
    for tick in 12..=20 {
        book.tick(tick);
    }
    assert_eq!(caster.get_health(), health - swift.damage() * 0.25);
    assert!(
        book.flight
            .lock()
            .iter()
            .any(|b| matches!(b.stage, Stage::Aftershock(..)))
    );
    for tick in 21..40 {
        book.tick(tick);
    }
    let mut input = grid();
    input[5] = ItemStack::new(&i::END_ROD);
    caster
        .inventory
        .lock()
        .set_selected_item(craft(&input).unwrap());
    book.launch(&defender, ice(&[Rune::Reflection]), 40, true);
    for tick in (42..=82).step_by(4) {
        caster.set_damage_cooldown_time(0);
        let before = caster.get_health();
        book.cast_input(&caster, tick, tick != 42);
        book.tick(tick);
        assert!(caster.get_health() < before, "pulse {tick}");
        assert_eq!(defender.get_health(), health);
    }
    let before = caster.get_health();
    book.cast_input(&caster, 86, false);
    book.tick(86);
    assert_eq!(caster.get_health(), before);
    assert!(defender.get_health() < health);
}

#[test]
fn impact_spheres_include_touching_bodies_and_exclude_box_corners() {
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_spheres");
    let w = &fixture.world;
    insert_ready_full_chunk(w, ChunkPos::new(0, 0));
    let caster = TestPlayerBuilder::new(Arc::clone(w), "Weaver", next_entity_id()).build();
    assert!(w.add_player(Arc::clone(&caster), ResetReason::InitialJoin));
    let _ = caster.mark_joined_world();
    caster.teleport_to(DVec3::new(8., 64., 8.)).unwrap();
    let spell = ice(&[]);
    let radius = spell.radius();
    let at = caster.position() + DVec3::Y * (radius + 2.);
    // Only the top of the caster overlaps the larger support sphere.
    spell.impact(&caster, w, at, 1., DVec3::Y.into(), None);
    assert!(caster.has_mob_effect(effects::SPEED));

    let spawn = |pos| {
        let mob = Arc::new(ZombieEntity::new(
            &steel_registry::vanilla_entities::ZOMBIE,
            next_entity_id(),
            pos,
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::<ZombieEntity>::clone(&mob)).unwrap();
        mob
    };
    let touching = spawn(at + DVec3::Y * radius);
    let corner = spawn(at + (DVec3::X + DVec3::Z) * radius);
    let below = spawn(at - DVec3::Y * (radius + 1.));
    let health = corner.get_health();
    assert!(spell.damage_area(&caster, w, at, 1., None, impact::ImpactMode::DamageOnly));
    assert!(touching.get_health() < health);
    assert!(below.get_health() < health);
    assert_eq!(corner.get_health(), health);
}

#[test]
fn bolt_contact_is_the_entry_point_even_when_the_segment_ends_inside() {
    let bounds = steel_utils::WorldAabb::of_size(DVec3::ZERO, 2., 2., 2.);
    let start = DVec3::X * -3.;
    assert_eq!(
        barrage::first_contact(bounds, start, DVec3::ZERO),
        Some(-DVec3::X)
    );
    assert_eq!(
        barrage::first_contact(bounds, start, -start),
        Some(-DVec3::X)
    );
}

#[test]
fn wall_splash_reaches_exposed_player_but_stops_at_cover() {
    use steel_utils::types::UpdateFlags;
    init_vanilla_registry();
    init_behaviors();
    init_entities();
    let fixture = fresh_test_world("wand_wall_splash");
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
    let caster = join("Caster", DVec3::new(2.5, 64., 1.5));
    let exposed = join("Exposed", DVec3::new(5.2, 64., 13.5));
    let covered = join("Covered", DVec3::new(2.5, 64., 15.5));
    for x in 2..=5 {
        for y in 64..=65 {
            assert!(w.set_block(
                BlockPos::new(x, y, 14),
                steel_registry::vanilla_blocks::STONE.default_state(),
                UpdateFlags::UPDATE_NONE
            ));
        }
    }
    let at = DVec3::new(2.5, 65.62, 14.);
    assert!(visible(w, at, exposed.bounding_box().center()));
    assert!(!visible(w, at, covered.bounding_box().center()));
    assert!(
        spell_targets(w, &caster, at, ice(&[]).radius())
            .iter()
            .any(|e| e.id() == exposed.id())
    );
    let health = exposed.get_health();
    let book = Wands::default();
    book.launch(&caster, ice(&[]), 0, false);
    for tick in 1..=20 {
        book.tick(tick);
    }
    assert_eq!(covered.get_health(), health);
    assert!(exposed.get_health() < health);
}
