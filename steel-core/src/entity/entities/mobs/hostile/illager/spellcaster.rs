//! Vanilla `SpellcasterIllager`: an illager that stands still to cast spells, evokers and
//! illusioners. Each spell goal warms up, casts, then waits out its interval.

use glam::DVec3;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompoundView;
use simdnbt::owned::NbtCompound;
use steel_registry::sound_event::SoundEventRef;
use steel_utils::locks::SyncMutex;
use steel_utils::nbt::NbtValueInput as _;

use crate::entity::ai::goal::{Goal, GoalControls, reduced_tick_delay};
use crate::entity::{LivingEntity, PathfinderMob, Raider, SharedEntity};

/// Vanilla `SpellTicks`.
const TAG_SPELL_TICKS: &str = "SpellTicks";
/// Vanilla `getCastWarmupTime`'s default.
pub(crate) const DEFAULT_CAST_WARMUP_TIME: i32 = 20;

/// Vanilla `SpellcasterIllager.IllagerSpell`, by network id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IllagerSpell {
    None = 0,
    SummonVex = 1,
    Fangs = 2,
    Wololo = 3,
    Disappear = 4,
    Blindness = 5,
}

/// Vanilla `spellCastingTickCount`. Vanilla's server-side `currentSpell` is never read,
/// so only the synced spell id is kept.
#[derive(Debug)]
pub(crate) struct SpellcasterState {
    spell_casting_tick_count: i32,
    // Transient Ancestry state. A vanilla casting animation can continue well
    // past the actual release and must not count as a successful interrupt.
    winding_up: Option<IllagerSpell>,
    silence_ticks: i32,
}

impl SpellcasterState {
    pub(crate) const fn new() -> Self {
        Self {
            spell_casting_tick_count: 0,
            winding_up: None,
            silence_ticks: 0,
        }
    }
}

/// Vanilla `SpellcasterIllager`.
pub(crate) trait SpellcasterIllager: Raider {
    /// The casting state.
    fn spellcaster_state(&self) -> &SyncMutex<SpellcasterState>;

    /// Sets the synced `DATA_SPELL_CASTING_ID`.
    fn set_synced_spell(&self, spell: i8);

    /// Vanilla `getCastingSoundEvent`.
    fn casting_sound(&self) -> SoundEventRef;

    /// Vanilla `isCastingSpell` on the server.
    fn is_casting_spell(&self) -> bool {
        self.spellcaster_state().lock().spell_casting_tick_count > 0
    }

    /// Vanilla `setIsCastingSpell`.
    fn set_is_casting_spell(&self, spell: IllagerSpell) {
        self.set_synced_spell(spell as i8);
    }

    /// Only spells with a combat target are eligible for Censure.
    fn preparing_attack(&self) -> bool {
        matches!(
            self.spellcaster_state().lock().winding_up,
            Some(IllagerSpell::SummonVex | IllagerSpell::Fangs | IllagerSpell::Blindness)
        )
    }

    /// Stop a pending spell and prevent new spell goals without suspending
    /// navigation, normal attacks or the vanilla per-spell cooldown.
    fn silence_spells(&self, ticks: i32) -> bool {
        let mut state = self.spellcaster_state().lock();
        let cancelled = state.winding_up.take().is_some();
        state.silence_ticks = state.silence_ticks.max(ticks);
        state.spell_casting_tick_count = 0;
        drop(state);
        self.set_is_casting_spell(IllagerSpell::None);
        cancelled
    }

    /// Vanilla `getSpellCastingTime`.
    fn spell_casting_time(&self) -> i32 {
        self.spellcaster_state().lock().spell_casting_tick_count
    }

    /// Sets vanilla `spellCastingTickCount`.
    fn set_spell_casting_time(&self, ticks: i32) {
        self.spellcaster_state().lock().spell_casting_tick_count = ticks;
    }

    /// Vanilla `SpellcasterIllager.customServerAiStep`: the cast winds down.
    fn tick_spell_casting(&self) {
        let mut state = self.spellcaster_state().lock();
        if state.silence_ticks > 0 {
            state.silence_ticks -= 1;
        }
        if state.spell_casting_tick_count > 0 {
            state.spell_casting_tick_count -= 1;
        }
    }

    /// Vanilla `addAdditionalSaveData`'s `SpellTicks`.
    fn save_spellcaster(&self, nbt: &mut NbtCompound) {
        nbt.insert(TAG_SPELL_TICKS, self.spell_casting_time());
    }

    /// Vanilla `readAdditionalSaveData`'s `SpellTicks`.
    fn load_spellcaster(&self, nbt: BorrowedNbtCompoundView<'_, '_>) {
        self.set_spell_casting_time(nbt.int_value(TAG_SPELL_TICKS).unwrap_or(0));
    }
}

/// Finds the spellcaster behind a goal's mob.
pub(crate) type CasterLookup = fn(&dyn PathfinderMob) -> Option<&dyn SpellcasterIllager>;

/// Vanilla `setLookAt(entity, getMaxHeadYRot(), getMaxHeadXRot())`.
pub(crate) fn look_at_entity(mob: &dyn PathfinderMob, target: &SharedEntity) {
    let position = target.position();
    let y = if target.as_living_entity().is_some() {
        target.get_eye_y()
    } else {
        let bounding_box = target.bounding_box();
        f64::midpoint(bounding_box.min_y(), bounding_box.max_y())
    };
    mob.mob_base().controls().lock().look_control.set_look_at(
        DVec3::new(position.x, y, position.z),
        mob.max_head_y_rot(),
        mob.max_head_x_rot(),
    );
}

/// Vanilla `SpellcasterCastingSpellGoal`: the caster stands and watches while a spell is
/// cast. `look_target` is what it watches (the evoker also watches its wololo sheep).
pub(crate) struct SpellcasterCastingSpellGoal {
    caster_of: CasterLookup,
    look_target: fn(&dyn PathfinderMob) -> Option<SharedEntity>,
}

impl SpellcasterCastingSpellGoal {
    pub(crate) const fn new(
        caster_of: CasterLookup,
        look_target: fn(&dyn PathfinderMob) -> Option<SharedEntity>,
    ) -> Self {
        Self {
            caster_of,
            look_target,
        }
    }
}

impl Goal for SpellcasterCastingSpellGoal {
    fn controls(&self) -> GoalControls {
        GoalControls::MOVE | GoalControls::LOOK
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        (self.caster_of)(mob).is_some_and(|caster| caster.spell_casting_time() > 0)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        mob.mob_base().navigation().lock().stop();
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(caster) = (self.caster_of)(mob) {
            caster.set_is_casting_spell(IllagerSpell::None);
        }
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, _entity: &SharedEntity) {
        if let Some(target) = (self.look_target)(mob) {
            look_at_entity(mob, &target);
        }
    }
}

/// The spell timing a [`UseSpellGoal`] keeps: vanilla `attackWarmupDelay` and
/// `nextAttackTickCount`.
#[derive(Debug, Default)]
pub(crate) struct SpellTiming {
    pub(crate) attack_warmup_delay: i32,
    pub(crate) next_attack_tick_count: i32,
}

/// The per-spell parts of vanilla `SpellcasterUseSpellGoal`.
pub(crate) trait SpellKind: Send + Sync + 'static {
    /// Vanilla `getSpell`.
    fn spell(&self) -> IllagerSpell;

    /// Vanilla `getCastWarmupTime`.
    fn cast_warmup_time(&self) -> i32 {
        DEFAULT_CAST_WARMUP_TIME
    }

    /// Vanilla `getCastingTime`.
    fn casting_time(&self) -> i32;

    /// Vanilla `getCastingInterval`.
    fn casting_interval(&self) -> i32;

    /// Vanilla `getSpellPrepareSound`.
    fn prepare_sound(&self) -> Option<SoundEventRef>;

    /// Vanilla `canUse`.
    fn can_use(
        &mut self,
        mob: &dyn PathfinderMob,
        caster: &dyn SpellcasterIllager,
        timing: &SpellTiming,
    ) -> bool {
        default_spell_can_use(mob, caster, timing)
    }

    /// Vanilla `canContinueToUse`.
    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob, timing: &SpellTiming) -> bool {
        live_target(mob) && timing.attack_warmup_delay > 0
    }

    /// Vanilla `performSpellCasting`.
    fn perform(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity);

    /// Runs at the end of vanilla `start`.
    fn on_start(&mut self, _mob: &dyn PathfinderMob) {}

    /// Vanilla `stop`.
    fn stop(&mut self, _mob: &dyn PathfinderMob) {}
}

fn live_target(mob: &dyn PathfinderMob) -> bool {
    mob.target().is_some_and(|target| {
        target
            .as_living_entity()
            .is_some_and(LivingEntity::is_alive)
    })
}

/// Vanilla `SpellcasterUseSpellGoal.canUse`: a living target, no spell under way, and
/// the interval over.
pub(crate) fn default_spell_can_use(
    mob: &dyn PathfinderMob,
    caster: &dyn SpellcasterIllager,
    timing: &SpellTiming,
) -> bool {
    live_target(mob)
        && !caster.is_casting_spell()
        && mob.tick_count() >= timing.next_attack_tick_count
}

/// Vanilla `SpellcasterUseSpellGoal`.
pub(crate) struct UseSpellGoal<K: SpellKind> {
    kind: K,
    caster_of: CasterLookup,
    timing: SpellTiming,
}

impl<K: SpellKind> UseSpellGoal<K> {
    pub(crate) fn new(kind: K, caster_of: CasterLookup) -> Self {
        Self {
            kind,
            caster_of,
            timing: SpellTiming::default(),
        }
    }
}

impl<K: SpellKind> Goal for UseSpellGoal<K> {
    fn controls(&self) -> GoalControls {
        GoalControls::EMPTY
    }

    fn can_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        let Some(caster) = (self.caster_of)(mob) else {
            return false;
        };
        if caster.spellcaster_state().lock().silence_ticks > 0 {
            return false;
        }
        self.kind.can_use(mob, caster, &self.timing)
    }

    fn can_continue_to_use(&mut self, mob: &dyn PathfinderMob) -> bool {
        (self.caster_of)(mob).is_some_and(|caster| {
            caster.spellcaster_state().lock().winding_up == Some(self.kind.spell())
        }) && self.kind.can_continue_to_use(mob, &self.timing)
    }

    fn start(&mut self, mob: &dyn PathfinderMob) {
        let Some(caster) = (self.caster_of)(mob) else {
            return;
        };
        // Vanilla `adjustedTickDelay`: the goal is not ticked every tick.
        self.timing.attack_warmup_delay = reduced_tick_delay(self.kind.cast_warmup_time());
        caster.spellcaster_state().lock().winding_up = Some(self.kind.spell());
        caster.set_spell_casting_time(self.kind.casting_time());
        self.timing.next_attack_tick_count = mob.tick_count() + self.kind.casting_interval();
        if let Some(sound) = self.kind.prepare_sound() {
            mob.play_sound(sound, 1.0, 1.0);
        }
        caster.set_is_casting_spell(self.kind.spell());
        self.kind.on_start(mob);
    }

    fn stop(&mut self, mob: &dyn PathfinderMob) {
        if let Some(caster) = (self.caster_of)(mob) {
            let mut state = caster.spellcaster_state().lock();
            if state.winding_up == Some(self.kind.spell()) {
                state.winding_up = None;
            }
        }
        self.kind.stop(mob);
    }

    fn tick(&mut self, mob: &dyn PathfinderMob, entity: &SharedEntity) {
        self.timing.attack_warmup_delay -= 1;
        if self.timing.attack_warmup_delay == 0 {
            let Some(caster) = (self.caster_of)(mob) else {
                return;
            };
            {
                let mut state = caster.spellcaster_state().lock();
                if state.winding_up != Some(self.kind.spell()) {
                    return;
                }
                state.winding_up = None;
            }
            self.kind.perform(mob, entity);
            if let Some(caster) = (self.caster_of)(mob) {
                mob.play_sound(caster.casting_sound(), 1.0, 1.0);
            }
        }
    }
}
