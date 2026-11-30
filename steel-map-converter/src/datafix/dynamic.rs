//! Field edits with the semantics of DFU's `Dynamic`, which ignores non-map values.

use std::convert::Infallible;

use simdnbt::owned::{NbtCompound, NbtTag};

/// `Dynamic.set`: replaces the field or adds it.
pub(super) fn set_field(compound: &mut NbtCompound, field: &str, value: NbtTag) {
    while compound.remove(field).is_some() {}
    compound.insert(field, value);
}

/// `Dynamic.renameAndFixField`: moves `old` to `new` through `fix`.
///
/// A fix returning `None` drops the field and leaves any existing `new` alone.
pub(super) fn rename_and_fix_field<E>(
    tag: &mut NbtTag,
    old: &str,
    new: &str,
    fix: impl FnOnce(NbtTag) -> Result<Option<NbtTag>, E>,
) -> Result<(), E> {
    let NbtTag::Compound(compound) = tag else {
        return Ok(());
    };
    let Some(value) = compound.remove(old) else {
        return Ok(());
    };
    if let Some(fixed) = fix(value)? {
        set_field(compound, new, fixed);
    }
    Ok(())
}

/// `Dynamic.renameField`.
pub(super) fn rename_field(tag: &mut NbtTag, old: &str, new: &str) {
    let Ok(()) = rename_and_fix_field(tag, old, new, |value| Ok::<_, Infallible>(Some(value)));
}

/// `Dynamic.update`: rewrites a field only when it is present.
pub(super) fn update_field(
    compound: &mut NbtCompound,
    field: &str,
    update: impl FnOnce(NbtTag) -> NbtTag,
) {
    if let Some(value) = compound.remove(field) {
        compound.insert(field, update(value));
    }
}
