//! Level keys: the names DH clients use for a level in every request.
//!
//! `<13-char lowercase base32hex of the world's hashed seed>@<world key>`, so a reset world with
//! a new seed does not reuse old client caches (DH's own server uses the same scheme).

use steel_core::world::World;
use steel_utils::Identifier;

/// Longest level key DH accepts.
pub const MAX_LEVEL_KEY_LENGTH: usize = 150;
/// Longest kept namespace or path, so the key always fits.
const MAX_KEY_PART_LENGTH: usize = 64;
/// Lowercase base32hex digits.
const BASE32HEX: &[u8; 32] = b"0123456789abcdefghijklmnopqrstuv";
/// Characters needed to write 64 bits in base32hex.
const SEED_DIGITS: u32 = 13;
/// Bits per base32hex digit.
const BITS_PER_DIGIT: u32 = 5;
/// Mask of one base32hex digit.
const DIGIT_MASK: u64 = 0b1_1111;
/// Namespace or path used when sanitizing leaves nothing.
const EMPTY_PART_REPLACEMENT: &str = "level";

/// The level key of `world`.
#[must_use]
pub fn level_key(world: &World) -> String {
    level_key_from(world.obfuscated_seed(), &world.key)
}

/// The level key for a hashed seed and world key.
#[must_use]
pub fn level_key_from(hashed_seed: i64, world_key: &Identifier) -> String {
    let seed = hashed_seed as u64;
    let mut key = String::with_capacity(MAX_LEVEL_KEY_LENGTH);
    for digit in (0..SEED_DIGITS).rev() {
        let value = (seed >> (digit * BITS_PER_DIGIT)) & DIGIT_MASK;
        key.push(char::from(BASE32HEX[value as usize]));
    }
    key.push('@');
    key.push_str(&sanitize(&world_key.namespace));
    key.push(':');
    key.push_str(&sanitize(&world_key.path));
    key
}

/// Keeps only the characters DH allows in a key part.
fn sanitize(part: &str) -> String {
    let kept: String = part
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
        .take(MAX_KEY_PART_LENGTH)
        .collect();
    if kept.is_empty() {
        EMPTY_PART_REPLACEMENT.to_owned()
    } else {
        kept
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::Identifier;

    use super::{MAX_LEVEL_KEY_LENGTH, level_key_from};

    fn is_key_part(part: &str) -> bool {
        !part.is_empty()
            && part.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
            })
    }

    /// DH's pattern: `^(?=.{1,150}$)([a-zA-Z0-9-_]+@)?[a-zA-Z0-9-_]+(:[a-zA-Z0-9-_]+)?$`.
    fn matches_dh_pattern(key: &str) -> bool {
        if key.is_empty() || key.len() > MAX_LEVEL_KEY_LENGTH {
            return false;
        }
        let (prefix, level) = key
            .split_once('@')
            .map_or((None, key), |(p, l)| (Some(p), l));
        if prefix.is_some_and(|prefix| !is_key_part(prefix)) {
            return false;
        }
        match level.split_once(':') {
            Some((namespace, path)) => is_key_part(namespace) && is_key_part(path),
            None => is_key_part(level),
        }
    }

    #[test]
    fn level_key_matches_dh_pattern() {
        let key = level_key_from(-42, &Identifier::vanilla_static("overworld"));

        assert!(matches_dh_pattern(&key), "{key}");
        assert!(key.ends_with("@minecraft:overworld"));
        assert_eq!(key.split_once('@').map(|(seed, _)| seed.len()), Some(13));
    }

    #[test]
    fn level_key_strips_disallowed_characters() {
        let key = level_key_from(7, &Identifier::new_static("my.domain", "nested/world"));

        assert!(matches_dh_pattern(&key), "{key}");
        assert!(key.ends_with("@mydomain:nestedworld"));
    }

    #[test]
    fn different_seeds_give_different_keys() {
        let world = Identifier::vanilla_static("overworld");

        assert_ne!(level_key_from(1, &world), level_key_from(2, &world));
    }
}
