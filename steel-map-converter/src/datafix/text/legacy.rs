//! Schema 4291's fused pass: `LegacyHoverEventFix` and `TextComponentStringifiedFlagsFix`.

use simdnbt::owned::{NbtCompound, NbtTag};
use steel_utils::nbt::nbt_list_values;

use super::stable_json::to_stable_json;
use super::{for_each_typed_child, typed_hover_action};
use crate::datafix::FixError;
use crate::datafix::dynamic::{rename_field, set_field, update_field};

/// Style flags that 1.21.5 snapshots briefly stored as strings.
const STYLE_FLAGS: [&str; 5] = [
    "bold",
    "italic",
    "underlined",
    "strikethrough",
    "obfuscated",
];
/// Prefix of the text vanilla shows instead of a pre-1.16 hover it cannot convert.
const LEGACY_HOVER_PLACEHOLDER_PREFIX: &str = "Legacy hoverEvent: ";

/// Fixes one component and its typed children, children first.
pub(super) fn fix_component(node: &mut NbtTag) -> Result<(), FixError> {
    let raw_hover = match node {
        NbtTag::Compound(compound) => compound.get("hoverEvent").cloned(),
        _ => None,
    };
    for_each_typed_child(node, fix_component)?;
    let NbtTag::Compound(compound) = node else {
        return Ok(());
    };
    if let Some(NbtTag::Compound(hover)) = raw_hover
        && hover.contains("value")
    {
        let fixed = fix_legacy_hover(hover)?;
        set_field(compound, "hoverEvent", fixed);
    }
    for flag in STYLE_FLAGS {
        update_field(compound, flag, |value| match value {
            NbtTag::String(text) => {
                NbtTag::Byte(i8::from(text.to_str().eq_ignore_ascii_case("true")))
            }
            value => value,
        });
    }
    Ok(())
}

/// `LegacyHoverEventFix.fixHoverEvent` on the hover as it was before this pass.
///
/// A pre-1.16 `show_text` keeps its component; any other legacy hover becomes text.
///
/// Schema 4292's pass then leaves click and hover events inside that kept component
/// half-converted, with old and new keys merged in ways Steel does not reproduce,
/// so a kept component holding such events is refused.
fn fix_legacy_hover(hover: NbtCompound) -> Result<NbtTag, FixError> {
    if typed_hover_action(&hover).is_some_and(|(action, _)| action == "show_text") {
        if hover.get("value").is_some_and(contains_old_event) {
            return Err(FixError::Unsupported(
                "a banner name has a pre-1.16 show_text hover whose text holds click or \
                 hover events, which vanilla's datafixer only half-converts"
                    .to_owned(),
            ));
        }
        let mut hover = NbtTag::Compound(hover);
        rename_field(&mut hover, "value", "contents");
        return Ok(hover);
    }
    let hover = NbtTag::Compound(hover);
    let json = to_stable_json(&hover).map_err(|_| {
        FixError::RejectedByVanilla(
            "a banner name's legacy hover event holds a non-finite number, which vanilla's \
             JSON writer throws on"
                .to_owned(),
        )
    })?;
    let mut contents = NbtCompound::new();
    contents.insert(
        "text",
        NbtTag::String(format!("{LEGACY_HOVER_PLACEHOLDER_PREFIX}{json}").into()),
    );
    let mut placeholder = NbtCompound::new();
    placeholder.insert("action", NbtTag::String("show_text".into()));
    placeholder.insert("contents", NbtTag::Compound(contents));
    Ok(NbtTag::Compound(placeholder))
}

/// Whether an event key that schema 4292 renames appears anywhere in `tag`.
fn contains_old_event(tag: &NbtTag) -> bool {
    match tag {
        NbtTag::List(list) => nbt_list_values(list).iter().any(contains_old_event),
        NbtTag::Compound(compound) => compound.iter().any(|(key, value)| {
            let key = key.to_str();
            key == "clickEvent" || key == "hoverEvent" || contains_old_event(value)
        }),
        _ => false,
    }
}
