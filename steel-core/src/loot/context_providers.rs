//! Vanilla `ResolvableInt` / `ResolvableFloat` lookups of context provider registry entries.
//!
//! The entries are compiled from vanilla data at build time, like loot tables.

use steel_utils::Identifier;

use super::LootContext;
use super::vanilla::{context_float_provider, context_int_provider};

/// Vanilla `ResolvableInt.Reference.get(context, defaultValue)`.
///
/// Every compiled provider is total, so vanilla's `ArithmeticException` fallback to zero
/// in `getInt` cannot occur yet.
#[must_use]
pub fn resolve_context_int(key: &Identifier, ctx: &mut LootContext<'_>, default: i32) -> i32 {
    context_int_provider(key).map_or(default, |provider| provider(ctx))
}

/// Vanilla `ResolvableFloat.Reference.get(context, defaultValue)`.
#[must_use]
pub fn resolve_context_float(key: &Identifier, ctx: &mut LootContext<'_>, default: f32) -> f32 {
    context_float_provider(key).map_or(default, |provider| provider(ctx))
}

#[cfg(test)]
mod tests {
    use steel_utils::Identifier;
    use steel_utils::random::{RandomSource, legacy_random::LegacyRandom};

    use super::*;

    const MISSING_DEFAULT_INT: i32 = -7;
    const MISSING_DEFAULT_FLOAT: f32 = -0.5;

    #[test]
    fn brewing_fuel_providers_resolve_to_their_vanilla_values() {
        let mut rng = RandomSource::Legacy(LegacyRandom::from_seed(0));
        let mut ctx = LootContext::new(&mut rng);

        assert_eq!(
            resolve_context_int(
                &Identifier::vanilla_static("brewing/uses_default"),
                &mut ctx,
                MISSING_DEFAULT_INT
            ),
            20
        );
        assert!(
            (resolve_context_float(
                &Identifier::vanilla_static("brewing/speed_default"),
                &mut ctx,
                MISSING_DEFAULT_FLOAT
            ) - 1.0)
                .abs()
                < f32::EPSILON
        );
    }

    #[test]
    fn unknown_providers_fall_back_to_the_default() {
        let mut rng = RandomSource::Legacy(LegacyRandom::from_seed(0));
        let mut ctx = LootContext::new(&mut rng);

        assert_eq!(
            resolve_context_int(
                &Identifier::vanilla_static("brewing/not_a_provider"),
                &mut ctx,
                MISSING_DEFAULT_INT
            ),
            MISSING_DEFAULT_INT
        );
    }
}
