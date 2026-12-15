//! Bards remember only sounds broadcast to their own client. A score is bounded
//! to sixteen recent notes and two melody slots for the current session.
use super::{
    Arc, Cast, Class, DVec3, Entity, Heritage, Player, PowerBook, World, allies, effect, message,
    nearby, push,
    shared::{mark, report},
};
use crate::behavior::blocks::NoteBlock;
use std::collections::VecDeque;
use std::sync::Weak;
use steel_protocol::packets::game::SoundSource;
use steel_registry::entity_data::EntityPose;
use steel_registry::{
    blocks::{block_state_ext::BlockStateExt, properties::BlockStateProperties as Props},
    sound_event::{SoundEventHolder, SoundEventRef},
    sound_events as sounds, vanilla_blocks as b, vanilla_entities,
};
use steel_utils::BlockPos;

#[derive(Clone, Copy)]
struct Tone {
    sound: SoundEventRef,
    pitch: f32,
    pos: DVec3,
    time: u64,
}

struct Recording {
    sound: SoundEventHolder,
    source: SoundSource,
    pos: DVec3,
    pitch: f32,
    world: Weak<World>,
}

#[derive(Default)]
pub(super) struct Memory {
    last: Option<Arc<Recording>>,
    heard: VecDeque<Tone>,
    first: Vec<Tone>,
    second: Vec<Tone>,
    jukebox: Option<BlockPos>,
}

impl Heritage {
    pub(crate) fn heard(
        &self,
        p: &Player,
        sound: &SoundEventHolder,
        source: SoundSource,
        pos: DVec3,
        pitch: f32,
        now: u64,
    ) {
        if self.get(p.uuid()).is_none_or(|c| c.class != Class::Bard) {
            return;
        }
        let mut scores = self.powers.music.lock();
        let memory = scores.entry(p.uuid()).or_default();
        memory.last = Some(Arc::new(Recording {
            sound: sound.to_owned(),
            source,
            pos,
            pitch,
            world: Arc::downgrade(&p.get_world()),
        }));
        let SoundEventHolder::Registry(sound) = sound else {
            return;
        };
        let tone = Tone {
            sound,
            pitch,
            pos,
            time: now,
        };
        if source == SoundSource::Records && sound.key.path.starts_with("block.note_block.") {
            if memory
                .heard
                .back()
                .is_some_and(|last| now.saturating_sub(last.time) > 80)
            {
                memory.heard.clear();
            }
            if memory.heard.len() >= 16 {
                memory.heard.pop_front();
            }
            memory.heard.push_back(tone);
        }
    }
}

#[derive(Default)]
pub(super) struct Song {
    tracks: [Vec<Tone>; 2],
    echo: Option<Arc<Recording>>,
    anchor: Option<BlockPos>,
    started: Option<u64>,
    down: bool,
    instruments: usize,
    sleeping: Vec<Weak<dyn Entity>>,
    fall: f32,
    struck: Vec<i32>,
}

fn nearby_score(w: &World, origin: BlockPos) -> Vec<Tone> {
    let mut result = Vec::new();
    for x in -6..=6 {
        for z in -6..=6 {
            for y in -2..=2 {
                let pos = origin.offset(x, y, z);
                if !w.is_loaded(pos) {
                    continue;
                }
                let state = w.get_block_state(pos);
                if state.get_block() != &b::NOTE_BLOCK {
                    continue;
                }
                let instrument = state.get_value(&Props::NOTEBLOCK_INSTRUMENT);
                if let Some(sound) = NoteBlock::sound_event(instrument) {
                    let pitch = if instrument.is_tunable() {
                        NoteBlock::pitch_from_note(state.get_value(&Props::NOTE))
                    } else {
                        1.
                    };
                    result.push(Tone {
                        sound,
                        pitch,
                        pos: pos.get_center(),
                        time: result.len() as u64 * 5,
                    });
                    if result.len() == 16 {
                        return result;
                    }
                }
            }
        }
    }
    result
}
fn rhythm(notes: &[Tone], i: usize) -> u64 {
    notes
        .windows(2)
        .take(i)
        .map(|pair| pair[1].time.saturating_sub(pair[0].time).clamp(2, 12))
        .sum()
}
fn play(w: &World, tone: Tone, pos: DVec3, gain: f32) {
    w.play_sound_at(
        tone.sound,
        SoundSource::Players,
        pos,
        gain,
        tone.pitch,
        None,
    );
    let cue = format!(
        "tune {:.2} {:.2} {:.2} {:.3}",
        pos.x, pos.y, pos.z, tone.pitch
    );
    for a in allies(w, pos, 48.) {
        a.send_packet(message(&cue));
    }
}

impl Cast {
    pub(super) fn music(&mut self, p: &Arc<Player>, w: &Arc<World>, book: &PowerBook) {
        let here = p.position();
        let down = p.is_crouching();
        let pressed = down && !self.song.down;
        self.song.down = down;
        let song = &mut self.song;
        if self.age == 0 {
            let mut local = if self.id == 0 {
                Vec::new()
            } else {
                nearby_score(w, p.block_position())
            };
            let mut scores = book.music.lock();
            let memory = scores.entry(p.uuid()).or_default();
            let recent = memory.heard.iter().copied().collect::<Vec<_>>();
            if local.is_empty() {
                local = recent;
            }
            if local.is_empty() && !matches!(self.id, 0 | 6 | 13 | 19) {
                for (i, pitch) in [0.75, 1., 1.25, 1.5].into_iter().enumerate() {
                    local.push(Tone {
                        sound: &sounds::BLOCK_NOTE_BLOCK_HARP,
                        pitch,
                        pos: here,
                        time: 5 * i as u64,
                    });
                }
            }
            match self.id {
                0 => {
                    let Some(tone) = &memory.last else {
                        report(p, "Echo · listen to a world sound first");
                        self.duration = 0;
                        return;
                    };
                    if !tone.world.ptr_eq(&Arc::downgrade(w))
                        || tone.pos.distance_squared(here) > 64. * 64.
                    {
                        report(p, "Echo · source out of range");
                        self.duration = 0;
                        return;
                    }
                    song.echo = Some(Arc::clone(tone));
                    self.end = tone.pos;
                    report(p, "Echo · luring mobs toward the sound source");
                }
                6 => {
                    let pos = BlockPos::from(self.end + self.aim * 0.1);
                    if w.get_block_state(pos).get_block() != &b::JUKEBOX {
                        report(p, "Canon · aim at a jukebox");
                        self.duration = 0;
                        return;
                    }
                    if !memory.heard.is_empty() {
                        local = memory.heard.drain(..).collect();
                    }
                    if !local.is_empty() && (!down || memory.first.is_empty()) {
                        memory.first = local;
                        memory.jukebox = Some(pos);
                    }
                    if memory.first.is_empty() || memory.jukebox != Some(pos) {
                        report(p, "Canon · play notes or place note blocks nearby");
                        self.duration = 0;
                        return;
                    }
                    song.anchor = Some(pos);
                    song.tracks[0].clone_from(&memory.first);
                    report(
                        p,
                        &format!("Canon · {} notes · crouch to play", memory.first.len()),
                    );
                    if !down {
                        return;
                    }
                }
                13 | 19 => {
                    if local.is_empty() {
                        report(p, "Place note blocks within six blocks");
                        self.duration = 0;
                        return;
                    }
                    for note in &local {
                        mark(p, BlockPos::from(note.pos));
                    }
                    song.tracks[0] = local;
                }
                15 | 20 => {
                    if memory.first.is_empty() {
                        memory.first.clone_from(&local);
                    }
                    if !memory.heard.is_empty() {
                        memory.second = memory.heard.drain(..).collect();
                    }
                    if memory.second.is_empty() {
                        memory.second = local;
                    }
                    song.tracks[0].clone_from(&memory.first);
                    song.tracks[1].clone_from(&memory.second);
                    report(p, "Two melodies · nearby allies carry the chorus");
                }
                16 => {
                    song.tracks[0] = local;
                    drop(scores);
                    if allies(w, here, 12.).len() == 1 {
                        self.echoes
                            .body(w, here + DVec3::Y * 1.6, &vanilla_entities::ALLAY, true);
                        report(p, "Solo · spectral accompanist joined");
                    } else {
                        report(
                            p,
                            "Solo · move 12 blocks from other players for an accompanist",
                        );
                    }
                }
                _ => return,
            }
            song.started = Some(0);
        }
        if let Some(pos) = song.anchor {
            if w.get_block_state(pos).get_block() != &b::JUKEBOX {
                self.duration = self.age;
                return;
            }
            if self.age.is_multiple_of(10) {
                mark(p, pos);
            }
            if pressed {
                song.started = Some(self.age);
            }
        }
        let Some(start) = song.started else {
            return;
        };
        if self.age == start {
            let mut kinds = Vec::new();
            for tone in song.tracks.iter().flatten() {
                if !kinds.iter().any(|k| std::ptr::eq(*k, tone.sound)) {
                    kinds.push(tone.sound);
                }
            }
            song.instruments = kinds.len();
            if matches!(self.id, 13 | 19) {
                report(
                    p,
                    &format!(
                        "{} note blocks · {} instruments",
                        song.tracks[0].len(),
                        song.instruments
                    ),
                );
            }
        }
        if self.id == 0 {
            let Some(echo) = &song.echo else {
                return;
            };
            if self.age.is_multiple_of(30) {
                w.play_sound_holder_at(&echo.sound, echo.source, self.end, 1., echo.pitch, None);
                let cue = format!(
                    "tune {:.2} {:.2} {:.2} {:.3}",
                    self.end.x, self.end.y, self.end.z, echo.pitch
                );
                for a in allies(w, self.end, 48.) {
                    a.send_packet(message(&cue));
                }
            }
            if self.age.is_multiple_of(10) {
                lure(w, self.end, self.age);
            }
            return;
        }
        let first_range = (12. + 2. * song.instruments as f64).min(24.);
        let carriers = allies(w, here, first_range);
        let second_range = if self.id == 15 { 8. } else { first_range };
        let second = carriers
            .iter()
            .filter(|a| a.position().distance_squared(here) <= second_range * second_range)
            .collect::<Vec<_>>();
        for (part, notes) in song.tracks.iter().enumerate() {
            if notes.is_empty() {
                continue;
            }
            let period = rhythm(notes, notes.len()) + 8;
            let beat = (self.age - start) % period;
            for (i, tone) in notes.iter().enumerate() {
                if beat != rhythm(notes, i) {
                    continue;
                }
                let pos = match self.id {
                    6 => self.end,
                    13 | 19 => tone.pos,
                    15 | 20 if part == 1 && !second.is_empty() => {
                        second[i % second.len()].position() + DVec3::Y
                    }
                    _ => here + DVec3::Y,
                };
                let gain = if part == 1 {
                    second_range / 16.
                } else {
                    first_range / 16.
                };
                play(w, *tone, pos, gain as f32);
                if self.id == 16 && carriers.len() == 1 {
                    play(
                        w,
                        Tone {
                            sound: &sounds::BLOCK_NOTE_BLOCK_FLUTE,
                            pitch: tone.pitch * 0.75,
                            ..*tone
                        },
                        here + DVec3::Y * 2.,
                        0.65,
                    );
                }
            }
        }
        if self.age.is_multiple_of(10) {
            for a in carriers {
                effect(a.as_ref(), effect::SPEED, 30, 1);
                let carries_second = matches!(self.id, 15 | 20)
                    && a.position().distance_squared(here) <= second_range * second_range;
                if (song.instruments >= 2 && !matches!(self.id, 15 | 20))
                    || self.id == 16
                    || carries_second
                {
                    effect(a.as_ref(), effect::STRENGTH, 30, 0);
                }
                if song.instruments >= 3 || self.id == 19 {
                    effect(a.as_ref(), effect::REGENERATION, 40, 0);
                }
                if song.instruments >= 4 {
                    effect(a.as_ref(), effect::RESISTANCE, 30, 0);
                }
            }
        }
    }
}

pub(super) fn near_beat(age: u64) -> bool {
    matches!(age%10,0..=2|8..=9)
}

impl Cast {
    pub(super) fn beat(&mut self, p: &Arc<Player>, w: &Arc<World>) {
        let here = p.position();
        let start = self.age == 0;
        let pulse = self.age.is_multiple_of(10);
        let pressed = p.is_crouching() && !self.song.down;
        self.song.down = p.is_crouching();
        if pulse && self.age < self.duration {
            play(
                w,
                Tone {
                    sound: if self.id == 4 {
                        &sounds::BLOCK_NOTE_BLOCK_CHIME
                    } else if self.age.is_multiple_of(20) {
                        &sounds::BLOCK_NOTE_BLOCK_BASEDRUM
                    } else {
                        &sounds::BLOCK_NOTE_BLOCK_HAT
                    },
                    pitch: if self.id == 4 {
                        [1.25, 1., 0.75, 0.625][(self.age / 10 % 4) as usize]
                    } else {
                        1.
                    },
                    pos: here,
                    time: self.age,
                },
                here,
                0.8,
            );
        }
        if self.id == 4 {
            if start {
                self.song.sleeping = w
                    .get_entities_in_aabb_matching(&p.bounding_box().inflate(16.), |e| {
                        e.as_animal().is_some()
                            && e.is_alive()
                            && !e.is_passenger()
                            && !e.is_vehicle()
                            && e.pose() == EntityPose::Standing
                    })
                    .into_iter()
                    .take(super::MAX_TARGETS)
                    .map(|e| Arc::downgrade(&e))
                    .collect();
                report(
                    p,
                    &format!("Lullaby · {} sleeping animals", self.song.sleeping.len()),
                );
            }
            if self.age < self.duration {
                for animal in self
                    .song
                    .sleeping
                    .iter()
                    .filter_map(Weak::upgrade)
                    .filter(|e| e.is_alive())
                {
                    if pulse {
                        for viewer in allies(w, animal.position(), 32.) {
                            viewer.send_packet(message(&format!("sleeping {}", animal.id())));
                        }
                    }
                    animal.set_pose(EntityPose::Sleeping);
                    w.entity_manager().stasis.write().insert(animal.id());
                }
            }
            return;
        }
        if self.id == 2 {
            return;
        }
        if self.id == 5 {
            if start {
                report(p, "Bass Drop · jump and land on a beat");
            }
            if !p.on_ground() {
                self.song.fall = self.song.fall.max(p.fall_distance() as f32 + 1.);
            } else if self.song.fall > 0. {
                let power = std::mem::take(&mut self.song.fall);
                if !near_beat(self.age) {
                    report(p, "Missed beat · jump again");
                    return;
                }
                for e in nearby(w, here, 10.) {
                    if e.as_living_entity().is_some() {
                        super::hit(p, w, e.as_ref(), power.min(30.) + 6.);
                        push(
                            e.as_ref(),
                            (e.position() - here).with_y(0.).normalize_or_zero() * 1.7
                                + DVec3::Y * 0.65,
                        );
                    }
                }
                w.play_sound_at(
                    &sounds::BLOCK_NOTE_BLOCK_BASEDRUM,
                    SoundSource::Players,
                    here,
                    3.,
                    0.5,
                    None,
                );
                for v in allies(w, here, 48.) {
                    v.send_packet(message(&format!(
                        "bass {:.2} {:.2} {:.2}",
                        here.x, here.y, here.z
                    )));
                }
                report(p, "Bass Drop · on beat");
                self.duration = self.age;
            }
            return;
        }
        if start {
            let cap = if self.id == 22 { 3 } else { 8 };
            self.seen = nearby(w, here, 16.)
                .into_iter()
                .filter(|e| {
                    e.as_mob().is_some()
                        && e.as_living_entity()
                            .is_some_and(|l| l.get_max_health() <= 100.)
                })
                .take(cap)
                .map(|e| e.id())
                .collect();
            if self.seen.is_empty() {
                report(p, "No ordinary hostiles within 16 blocks");
                self.duration = 0;
                return;
            }
            if self.id != 22 {
                report(p, "March · crouch on a beat to send followers charging");
            }
        }
        if self.id == 22 {
            if self.age == self.duration {
                let mut called = Vec::new();
                for &id in &self.seen {
                    if let Some(member) = w.get_entity_by_id(id).filter(|e| e.is_alive())
                        && let Some(other) =
                            nearby(w, member.position(), 24.).into_iter().find(|e| {
                                !called.contains(&e.id())
                                    && !self.seen.contains(&e.id())
                                    && e.as_mob().is_some()
                            })
                    {
                        called.push(other.id());
                        if let Some(m) = other.as_mob() {
                            m.set_target(Some(&member));
                        }
                        push(
                            other.as_ref(),
                            (member.position() - other.position()).normalize_or_zero() * 0.8,
                        );
                        play(
                            w,
                            Tone {
                                sound: &sounds::BLOCK_NOTE_BLOCK_FLUTE,
                                pitch: 1.6,
                                pos: other.position(),
                                time: 0,
                            },
                            other.position(),
                            1.,
                        );
                    }
                }
                report(p, &format!("Earworm · {} new listeners", called.len()));
            } else if pulse {
                for &id in &self.seen {
                    if let Some(member) = w.get_entity_by_id(id)
                        && let Some(m) = member.as_mob()
                    {
                        m.set_target(None);
                        push(
                            member.as_ref(),
                            (here - member.position()).normalize_or_zero() * 0.25,
                        );
                    }
                }
            }
            return;
        }
        if self.song.started.is_none() && (pressed || self.age + 1 >= self.duration) {
            if !near_beat(self.age) {
                report(p, "Missed beat · try again");
                return;
            }
            self.song.started = Some(self.age);
            self.duration = self.age + 30;
            self.end = here + p.look_angle().with_y(0.).normalize_or_zero() * 14.;
            report(p, "Charge · follow the final chord");
        }
        if self.age == self.duration {
            return;
        }
        let mut lead = here;
        for &id in &self.seen {
            let Some(member) = w
                .get_entity_by_id(id)
                .filter(|e| e.is_alive() && e.position().distance_squared(here) < 48. * 48.)
            else {
                continue;
            };
            let at = member.position();
            if let Some(m) = member.as_mob() {
                m.set_target(None);
            }
            if self.song.started.is_some() {
                let delta = (self.end - at).with_y(0.);
                if self.age.is_multiple_of(3) && delta.length_squared() > 1. {
                    push(
                        member.as_ref(),
                        delta.normalize_or_zero() * 0.88 + DVec3::Y * 0.1,
                    );
                }
                if self.id == 21 {
                    for e in nearby(w, at, 2.5) {
                        if e.as_living_entity().is_some()
                            && !self.seen.contains(&e.id())
                            && !self.song.struck.contains(&e.id())
                        {
                            self.song.struck.push(e.id());
                            super::hit(p, w, e.as_ref(), 8.);
                            push(e.as_ref(), DVec3::Y * 0.78);
                        }
                    }
                }
            } else if self.age.is_multiple_of(4) && lead.distance_squared(at) > 2.25 {
                push(member.as_ref(), (lead - at).normalize_or_zero() * 0.5);
            }
            lead = at;
        }
    }
}

impl Drop for Song {
    fn drop(&mut self) {
        for animal in self.sleeping.iter().filter_map(Weak::upgrade) {
            if animal.is_alive() && animal.pose() == EntityPose::Sleeping {
                animal.set_pose(EntityPose::Standing);
            }
        }
    }
}

/// Repeat the sound at its source and let ground mobs path around obstacles.
/// Stagger requests to keep a crowded pen from monopolizing a server tick.
fn lure(w: &World, at: DVec3, age: u64) {
    const RADIUS: f64 = 14.;
    const BATCH: usize = 12;
    let width = RADIUS * 2.;
    let mut mobs =
        w.get_entities_in_aabb_matching(&super::WorldAabb::of_size(at, width, width, width), |e| {
            e.is_alive()
                && !e.is_passenger()
                && !e.is_vehicle()
                && e.as_pathfinder_mob().is_some_and(|mob| !mob.is_no_ai())
                && !e
                    .as_tamable_animal()
                    .is_some_and(|pet| pet.is_ordered_to_sit())
                && !e
                    .base()
                    .temporary_summon
                    .load(std::sync::atomic::Ordering::Relaxed)
                && e.position().distance_squared(at) <= RADIUS * RADIUS
        });
    mobs.sort_unstable_by_key(|e| e.id());
    if mobs.is_empty() {
        return;
    }
    let start = (age as usize / 10 * BATCH) % mobs.len();
    mobs.rotate_left(start);
    for e in mobs.into_iter().take(BATCH) {
        if let Some(mob) = e.as_pathfinder_mob() {
            mob.set_target(None);
            if e.position().distance_squared(at) > 2.25 {
                mob.move_to_pos_with_reach(at, 1, 1.2);
            } else {
                mob.stop_in_place();
            }
        }
    }
}

const MOCKERY_RECOVERY: i32 = 60;

/// Clear the actual windup and let the mob acquire a new target normally.
pub(super) fn interrupt_charge(e: &dyn Entity) -> bool {
    use crate::entity::entities::{BlazeEntity, CreeperEntity, GhastEntity, VexEntity};
    use steel_utils::Downcast as _;
    let Some(mob) = e.as_mob() else {
        return false;
    };
    let creeper = e.downcast_ref::<CreeperEntity>();
    if let Some(c) = creeper {
        if c.is_ignited() || c.swell_dir() <= 0 {
            return false;
        }
        c.set_swell_dir(-1);
    } else if !(mob.is_using_item()
        || mob.is_aggressive()
        || e.downcast_ref::<GhastEntity>()
            .is_some_and(GhastEntity::is_charging)
        || e.downcast_ref::<BlazeEntity>()
            .is_some_and(BlazeEntity::is_charged)
        || e.downcast_ref::<VexEntity>()
            .is_some_and(VexEntity::is_charging)
        || mob.target().is_some_and(|t| {
            let axis = (t.position() - e.position()).normalize_or_zero();
            e.velocity().dot(axis) > 0.12
        }))
    {
        return false;
    }
    if let Some(path) = e.as_pathfinder_mob() {
        mob.mob_base()
            .goal_selector()
            .lock()
            .interrupt_running(path, 0);
        mob.mob_base()
            .target_selector()
            .lock()
            .interrupt_running(path, MOCKERY_RECOVERY);
    }
    mob.stop_using_item();
    mob.set_target(None);
    mob.stop_in_place();
    if let Some(l) = e.as_living_entity() {
        effect(l, effect::SLOWNESS, 30, 4);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn beat_window_wraps_and_rejects_half_beats() {
        for t in [0, 2, 8, 9, 10, 12, 18, 20] {
            assert!(near_beat(t));
        }
        for t in [3, 5, 7, 15, 17] {
            assert!(!near_beat(t));
        }
    }
    #[test]
    fn overlapping_notes_and_pauses_stay_playable() {
        let notes = [60, 60, 68, 258].map(|time| Tone {
            sound: &sounds::BLOCK_NOTE_BLOCK_HARP,
            pitch: 1.,
            pos: DVec3::ZERO,
            time,
        });
        assert_eq!(rhythm(&notes, 0), 0);
        assert_eq!(rhythm(&notes, 1), 2);
        assert_eq!(rhythm(&notes, 2), 10);
        assert_eq!(rhythm(&notes, 3), 22);
    }

    #[test]
    fn mockery_cancels_a_live_fuse_and_echo_redirects_both_mobs() {
        use crate::{
            behavior::init_behaviors,
            entity::{
                Mob, SharedEntity,
                entities::{CowEntity, CreeperEntity},
                init_entities, next_entity_id,
            },
            test_support::{fresh_test_world, insert_ready_full_chunk},
        };
        use steel_registry::init_vanilla_registry;
        use steel_utils::{ChunkPos, types::UpdateFlags};
        init_vanilla_registry();
        init_behaviors();
        init_entities();
        let fixture = fresh_test_world("bard_interrupt");
        let w = &fixture.world;
        insert_ready_full_chunk(w, ChunkPos::new(0, 0));
        let at = DVec3::new(8.5, 64., 8.5);
        for x in 0..16 {
            for z in 0..16 {
                w.set_block(
                    BlockPos::new(x, 63, z),
                    b::STONE.default_state(),
                    UpdateFlags::UPDATE_NONE,
                );
            }
        }
        let creeper = Arc::new(CreeperEntity::new(
            &vanilla_entities::CREEPER,
            next_entity_id(),
            at,
            Arc::downgrade(w),
        ));
        let entity: SharedEntity = Arc::<CreeperEntity>::clone(&creeper);
        w.try_add_entity(Arc::clone(&entity)).unwrap();
        let cow: SharedEntity = Arc::new(CowEntity::new(
            &vanilla_entities::COW,
            next_entity_id(),
            at + 2. * DVec3::X,
            Arc::downgrade(w),
        ));
        w.try_add_entity(Arc::clone(&cow)).unwrap();
        assert!(!interrupt_charge(creeper.as_ref()));
        assert!(creeper.set_target(Some(&cow)));
        for _ in 0..5 {
            creeper
                .mob_base()
                .goal_selector()
                .lock()
                .tick(creeper.as_ref(), &entity);
            creeper.tick_swell();
        }
        assert_eq!(creeper.swell(), 5);
        assert!(interrupt_charge(creeper.as_ref()));
        creeper.tick_swell();
        assert_eq!(creeper.swell(), 4);
        assert!(creeper.target().is_none());
        assert_eq!(
            creeper
                .mob_base()
                .goal_selector()
                .lock()
                .running_goal_count(),
            0
        );
        for _ in 0..MOCKERY_RECOVERY - 1 {
            creeper.advance_tick_count();
            creeper
                .mob_base()
                .target_selector()
                .lock()
                .tick(creeper.as_ref(), &entity);
            creeper
                .mob_base()
                .goal_selector()
                .lock()
                .tick(creeper.as_ref(), &entity);
            creeper.tick_swell();
            assert!(creeper.target().is_none());
        }
        assert_eq!(creeper.swell(), 0);
        let source = at - 4. * DVec3::X;
        entity.set_on_ground(true);
        cow.set_on_ground(true);
        lure(w, source, 0);
        for e in [&entity, &cow] {
            let nav = e.as_mob().unwrap().mob_base().navigation().lock();
            assert_eq!(nav.target_pos(), Some(BlockPos::from(source)));
            assert!(!nav.is_done());
        }
    }
}
