//! Text-component fixes, which reach map data through banner names.
//!
//! Banner names are a `TEXT_COMPONENT` in every map-data schema. Before data
//! version 4290 a component is a JSON string; from then on it is NBT that DFU
//! types recursively, following only list elements, `extra`, `separator`, and
//! the components inside `show_text` and `show_entity` hover events. A fix
//! reaches exactly those nodes; components anywhere else (such as `with`
//! arguments) keep their old format, as they do in vanilla.
//!
//! DFU fuses the fixes of one schema version into a single bottom-up pass, so a
//! node's children are fixed before the node itself, and anything a fix creates
//! at a node is not revisited by that version's pass.

mod events;
mod json;
mod legacy;
mod stable_json;
mod uri;

use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::nbt::{nbt_collection_values, nbt_list_values};
use steel_utils::version::DATA_VERSION;

use super::{FixError, FixVersion, for_each_typed_banner};

/// `UnflattenTextComponentFix`, which turns JSON strings into NBT.
const UNFLATTEN_TEXT_COMPONENT_FIX: FixVersion = FixVersion::new(4290);
/// `LegacyHoverEventFix` and `TextComponentStringifiedFlagsFix`.
const LEGACY_HOVER_EVENT_FIX: FixVersion = FixVersion::new(4291);
/// `TextComponentHoverAndClickEventFix`.
const TEXT_COMPONENT_HOVER_AND_CLICK_EVENT_FIX: FixVersion = FixVersion::new(4292);

/// Container nesting of a banner name that vanilla's datafixer was checked to handle.
///
/// DFU recurses through the typed name and overflowed a default 1 MiB Java stack at
/// about 150 nested containers, which crashes the server rather than failing the
/// load. Deeper names are refused instead of guessing at vanilla's stack.
const MAX_VERIFIED_NAME_DEPTH: usize = 64;

/// Hover actions the 4290 schema types, with the field holding a nested component.
const TYPED_HOVER_ACTIONS: [(&str, Option<&str>); 3] = [
    ("show_text", Some("contents")),
    ("show_item", None),
    ("show_entity", Some("name")),
];

/// Runs the text-component fixes on every typed banner name.
pub(super) fn fix_banner_names(data: &mut NbtCompound, data_version: i32) -> Result<(), FixError> {
    for_each_typed_banner(data, |banner| fix_banner_name(banner, data_version))?;
    if data_version < DATA_VERSION {
        reject_names_vanilla_may_not_fix(data)?;
    }
    Ok(())
}

fn fix_banner_name(banner: &mut NbtCompound, data_version: i32) -> Result<(), FixError> {
    let Some(mut name) = take_typed_name(banner, data_version)? else {
        return Ok(());
    };
    if LEGACY_HOVER_EVENT_FIX.applies_to(data_version) {
        legacy::fix_component(&mut name)?;
    }
    if TEXT_COMPONENT_HOVER_AND_CLICK_EVENT_FIX.applies_to(data_version) {
        events::fix_component(&mut name)?;
    }
    banner.insert("name", name);
    Ok(())
}

/// Removes the banner name when DFU types it, unflattening it when it is still JSON.
///
/// A name that was not a string before 4290 stays untyped, so no text fix touches it.
fn take_typed_name(
    banner: &mut NbtCompound,
    data_version: i32,
) -> Result<Option<NbtTag>, FixError> {
    let typed = match banner.get("name") {
        Some(NbtTag::String(_)) => true,
        Some(name) => {
            !UNFLATTEN_TEXT_COMPONENT_FIX.applies_to(data_version) && reads_as_component(name)
        }
        None => false,
    };
    if !typed {
        return Ok(None);
    }
    let Some(name) = banner.remove("name") else {
        return Ok(None);
    };
    if !UNFLATTEN_TEXT_COMPONENT_FIX.applies_to(data_version) {
        return Ok(Some(name));
    }
    let NbtTag::String(json) = name else {
        return Ok(None);
    };
    read_unflattened_root(json::unflatten_json(&json.to_str())?).map(Some)
}

/// `Util.readTypedOrThrow(type, data, true)`: list elements that are not components
/// are dropped, and anything other than a string, list, or compound throws.
fn read_unflattened_root(tag: NbtTag) -> Result<NbtTag, FixError> {
    prune_to_component(tag).ok_or_else(|| {
        FixError::RejectedByVanilla(
            "a banner name's JSON is not a string, list, or object, so vanilla's \
             UnflattenTextComponentFix throws"
                .to_owned(),
        )
    })
}

fn prune_to_component(tag: NbtTag) -> Option<NbtTag> {
    match tag {
        NbtTag::String(_) | NbtTag::Compound(_) => Some(tag),
        NbtTag::List(list) => Some(NbtTag::List(NbtList::from(
            nbt_list_values(&list)
                .into_iter()
                .filter_map(prune_to_component)
                .collect::<Vec<_>>(),
        ))),
        _ => None,
    }
}

/// Whether a field reads as a whole `TEXT_COMPONENT`: a string, a compound, or a
/// list whose elements all do.
fn reads_as_component(tag: &NbtTag) -> bool {
    match tag {
        NbtTag::String(_) | NbtTag::Compound(_) => true,
        NbtTag::List(list) => is_component_list(list),
        _ => false,
    }
}

fn is_component_list(list: &NbtList) -> bool {
    nbt_list_values(list).iter().all(reads_as_component)
}

/// The action of a hover event DFU types, which needs a known string `action`.
fn typed_hover_action(hover: &NbtCompound) -> Option<(&'static str, Option<&'static str>)> {
    let Some(NbtTag::String(action)) = hover.get("action") else {
        return None;
    };
    let action = action.to_str();
    TYPED_HOVER_ACTIONS
        .into_iter()
        .find(|(typed, _)| *typed == action)
}

/// Runs `fix` on each typed child of a component node.
fn for_each_typed_child(
    node: &mut NbtTag,
    mut fix: impl FnMut(&mut NbtTag) -> Result<(), FixError>,
) -> Result<(), FixError> {
    match node {
        NbtTag::List(list) => fix_list(list, &mut fix),
        NbtTag::Compound(compound) => {
            if let Some(NbtTag::List(extra)) = compound.get_mut("extra")
                && is_component_list(extra)
            {
                fix_list(extra, &mut fix)?;
            }
            if let Some(separator) = compound.get_mut("separator")
                && reads_as_component(separator)
            {
                fix(separator)?;
            }
            let Some(NbtTag::Compound(hover)) = compound.get_mut("hoverEvent") else {
                return Ok(());
            };
            let Some((_, Some(field))) = typed_hover_action(hover) else {
                return Ok(());
            };
            if let Some(component) = hover.get_mut(field)
                && reads_as_component(component)
            {
                fix(component)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn fix_list(
    list: &mut NbtList,
    fix: &mut impl FnMut(&mut NbtTag) -> Result<(), FixError>,
) -> Result<(), FixError> {
    let mut elements = nbt_list_values(list);
    for element in &mut elements {
        fix(element)?;
    }
    *list = NbtList::from(elements);
    Ok(())
}

/// Refuses names whose fixed result Steel cannot vouch for when DFU ran on them.
///
/// Item stacks inside `show_item` hovers also get every item-stack fix up to 26.3,
/// which Steel does not port, and deep names may overflow vanilla's stack.
fn reject_names_vanilla_may_not_fix(data: &NbtCompound) -> Result<(), FixError> {
    let Some(banners) = data.get("banners").and_then(nbt_collection_values) else {
        return Ok(());
    };
    let names = banners.iter().filter_map(|banner| match banner {
        NbtTag::Compound(banner) => banner.get("name"),
        _ => None,
    });
    for name in names {
        if contains_item_hover(name) {
            return Err(FixError::Unsupported(
                "a banner name has a show_item hover event, whose item would need vanilla's \
                 item-stack datafixers, which Steel does not port"
                    .to_owned(),
            ));
        }
        if nesting_depth(name) > MAX_VERIFIED_NAME_DEPTH {
            return Err(FixError::Unsupported(format!(
                "a banner name nests deeper than the {MAX_VERIFIED_NAME_DEPTH} levels Steel \
                 checked vanilla's datafixer handles without overflowing its stack"
            )));
        }
    }
    Ok(())
}

/// How many lists and compounds are nested at the deepest point of `tag`.
fn nesting_depth(tag: &NbtTag) -> usize {
    match tag {
        NbtTag::List(list) => {
            1 + nbt_list_values(list)
                .iter()
                .map(nesting_depth)
                .max()
                .unwrap_or(0)
        }
        NbtTag::Compound(compound) => 1 + compound.values().map(nesting_depth).max().unwrap_or(0),
        _ => 0,
    }
}

fn contains_item_hover(tag: &NbtTag) -> bool {
    match tag {
        NbtTag::List(list) => nbt_list_values(list).iter().any(contains_item_hover),
        NbtTag::Compound(compound) => compound.iter().any(|(key, value)| {
            let key = key.to_str();
            ((key == "hoverEvent" || key == "hover_event") && is_item_hover(value))
                || contains_item_hover(value)
        }),
        _ => false,
    }
}

fn is_item_hover(hover: &NbtTag) -> bool {
    let NbtTag::Compound(hover) = hover else {
        return false;
    };
    matches!(hover.get("action"), Some(NbtTag::String(action)) if action.to_str() == "show_item")
}

#[cfg(test)]
mod tests;
