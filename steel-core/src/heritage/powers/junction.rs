//! A named pair of signs directs a 3x3 bore along a branch of a rail fork.
use super::{Cast, Entity, Player, World, shared::report};
use crate::block_entity::entities::SignBlockEntity;
use steel_registry::{blocks::block_state_ext::BlockStateExt, vanilla_block_tags::BlockTag};
use steel_utils::{BlockPos, ChunkPos, Downcast as _, types::SignTextSlot};
use text_components::content::Content;

const RANGE: i32 = 96;
fn label(w: &World, pos: BlockPos) -> Option<String> {
    let be = w.get_block_entity(pos)?;
    let sign = be.downcast_ref::<SignBlockEntity>()?;
    for slot in [SignTextSlot::Front, SignTextSlot::Back] {
        let side = sign.get_text(slot);
        if let Content::Text { text } = &side.get_message(0)?.content {
            let text = text.trim();
            if !text.is_empty() {
                return Some(text.to_lowercase());
            }
        }
    }
    None
}
fn rail(w: &World, pos: BlockPos) -> bool {
    w.is_loaded(pos) && w.get_block_state(pos).get_block().has_tag(&BlockTag::RAILS)
}
fn branch(w: &World, pos: BlockPos) -> bool {
    rail(w, pos)
        && [pos.north(), pos.south(), pos.west(), pos.east()]
            .into_iter()
            .filter(|&p| rail(w, p))
            .count()
            >= 3
}
fn adjacent(pos: BlockPos) -> [BlockPos; 9] {
    [
        pos.north(),
        pos.east(),
        pos.south(),
        pos.west(),
        pos.below(),
        pos.north().east(),
        pos.north().west(),
        pos.south().east(),
        pos.south().west(),
    ]
}
fn station(
    w: &World,
    sign: BlockPos,
    start: BlockPos,
    name: &str,
) -> Result<BlockPos, &'static str> {
    let mut dest = None;
    for x in (start.x() - RANGE) >> 4..=(start.x() + RANGE) >> 4 {
        for z in (start.z() - RANGE) >> 4..=(start.z() + RANGE) >> 4 {
            let Some(entities) = w.block_entities_in_chunk(ChunkPos::new(x, z)) else {
                continue;
            };
            for be in entities {
                let at = be.get_block_pos();
                if at == sign
                    || at.closer_than(start, 3.)
                    || (at.y() - start.y()).abs() > 1
                    || be.downcast_ref::<SignBlockEntity>().is_none()
                    || label(w, at).as_deref() != Some(name)
                {
                    continue;
                }
                let Some(target) = adjacent(at)
                    .into_iter()
                    .find(|&p| p.y() == start.y() && rail(w, p))
                else {
                    continue;
                };
                let length = (target.x() - start.x()).abs() + (target.z() - start.z()).abs();
                if length > RANGE {
                    continue;
                }
                if dest.replace(target).is_some() {
                    return Err("Junction · multiple stations have this name");
                }
            }
        }
    }
    dest.ok_or("Junction · no matching loaded station within 96 blocks")
}
impl Cast {
    pub(super) fn junction(&mut self, p: &Player, w: &World, sign: BlockPos) -> bool {
        let Some(name) = label(w, sign) else {
            report(p, "Junction · write the station name on line one");
            return false;
        };
        let Some(start) = adjacent(sign).into_iter().find(|&pos| branch(w, pos)) else {
            report(p, "Junction · place the sign beside a three-way rail fork");
            return false;
        };
        let target = match station(w, sign, start, &name) {
            Ok(t) => t,
            Err(msg) => {
                report(p, msg);
                return false;
            }
        };
        let x = target.x() - start.x();
        let z = target.z() - start.z();
        let mut axes = [(x.signum(), 0, x.abs()), (0, z.signum(), z.abs())];
        if z.abs() > x.abs() {
            axes.swap(0, 1);
        }
        if !rail(w, start.offset(axes[0].0, 0, axes[0].1)) {
            axes.swap(0, 1);
        }
        let (dx, dz, n) = axes[0];
        if n == 0 || !rail(w, start.offset(dx, 0, dz)) {
            report(p, "Junction · no branch faces this station");
            return false;
        }
        let mut at = start;
        for (dx, dz, length) in axes {
            for _ in 0..length {
                at = at.offset(dx, 0, dz);
                if at == target {
                    break;
                }
                if !w.is_loaded(at) || !p.may_interact(w, at) {
                    report(p, "Junction · route leaves the accessible area");
                    return false;
                }
                if !rail(w, at) {
                    self.survey.route.push_back((at.above(), dx, dz));
                }
            }
        }
        if self.survey.route.is_empty() {
            report(p, "Junction · already connected");
            return false;
        }
        report(p, &format!("Junction · boring toward {name}"));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Arc, Mining, PowerBook};
    use super::*;
    use crate::{
        behavior::init_behaviors,
        block_entity::entities::SignText,
        entity::{init_entities, next_entity_id},
        player::ResetReason,
        test_support::{TestPlayerBuilder, fresh_test_world, insert_ready_full_chunk},
    };
    use steel_registry::{
        init_vanilla_registry, item_stack::ItemStack, vanilla_blocks as b, vanilla_items,
    };
    use steel_utils::{ChunkPos, types::UpdateFlags};
    use text_components::TextComponent;

    #[test]
    fn named_fork_turns_and_ambiguous_routes_do_not_start() {
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("mining_junction");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let p = TestPlayerBuilder::new(Arc::clone(w), "Conductor", next_entity_id()).build();
        assert!(w.add_player(Arc::clone(&p), ResetReason::InitialJoin));
        let _ = p.mark_joined_world();
        let at = BlockPos::new(4, 65, 10);
        p.teleport_to(at.south().south().get_center()).unwrap();
        p.set_crouching(true);
        p.inventory
            .lock()
            .set_selected_item(ItemStack::new(&vanilla_items::DIAMOND_PICKAXE));
        let place = |pos: BlockPos, block: steel_registry::blocks::BlockRef| {
            w.set_block(
                pos.below(),
                b::STONE.default_state(),
                UpdateFlags::UPDATE_NONE,
            );
            w.set_block(pos, block.default_state(), UpdateFlags::UPDATE_NONE);
        };
        let write = |pos: BlockPos, name: &str| {
            place(pos, &b::OAK_SIGN);
            let be = w.get_block_entity(pos).unwrap();
            let sign = be.downcast_ref::<SignBlockEntity>().unwrap();
            let mut lines = SignText::new();
            lines.set_message(0, TextComponent::plain(name.to_string()));
            sign.set_text(lines, SignTextSlot::Front);
        };
        let dest = at.offset(4, 0, -7);
        let other = at.offset(7, 0, -3);
        for pos in [at, at.west(), at.east(), at.north(), dest, other] {
            place(pos, &b::RAIL);
        }
        write(at.south(), "Dawn");
        write(dest.east(), "DAWN");
        write(other.east(), "Dawn");
        let mut cast = Cast::new(&p, w, Mining, 31, 400);
        assert!(!cast.junction(&p, w, at.south()));
        assert!(cast.survey.route.is_empty());
        write(other.east(), "Dusk");
        assert!(cast.junction(&p, w, at.south()));
        let first = at.offset(0, 0, -3);
        let last = dest.west();
        for pos in [first, last, at.offset(5, 0, 0)] {
            place(pos, &b::STONE);
        }
        let book = PowerBook::default();
        for age in (0..80).step_by(4) {
            cast.age = age;
            cast.shared(&p, w, &book, age);
            if cast.duration == age {
                break;
            }
        }
        assert!(w.get_block_state(first).is_air());
        assert!(w.get_block_state(last).is_air());
        assert!(rail(w, dest) && rail(w, at));
        assert_eq!(w.get_block_state(at.offset(5, 0, 0)).get_block(), &b::STONE);
    }
}
