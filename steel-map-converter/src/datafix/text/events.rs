//! Schema 4292's pass: `TextComponentHoverAndClickEventFix`.

use simdnbt::owned::NbtTag;

use super::uri::is_web_uri;
use super::{for_each_typed_child, typed_hover_action};
use crate::datafix::FixError;
use crate::datafix::dynamic::{rename_and_fix_field, rename_field, set_field};
use crate::java::JavaNumber;

/// Fields a `show_item` hover moves out of its `contents`.
const SHOW_ITEM_FIELDS: [&str; 3] = ["id", "count", "components"];
/// Fields a `show_entity` hover moves out of its `contents`.
const SHOW_ENTITY_FIELDS: [&str; 3] = ["id", "type", "name"];
/// The first page a `change_page` click may open.
const FIRST_PAGE: i32 = 1;
/// The section sign, which chat commands may not contain.
const SECTION_SIGN: char = '\u{a7}';
/// The delete control character, which chat commands may not contain.
const DELETE: char = '\u{7f}';

/// Fixes one component and its typed children, children first.
pub(super) fn fix_component(node: &mut NbtTag) -> Result<(), FixError> {
    for_each_typed_child(node, fix_component)?;
    let NbtTag::Compound(compound) = node else {
        return Ok(());
    };
    let has_hover = matches!(
        compound.get("hoverEvent"),
        Some(NbtTag::Compound(hover)) if typed_hover_action(hover).is_some()
    );
    if !has_hover && !compound.contains("clickEvent") {
        return Ok(());
    }
    rename_and_fix_field(node, "hoverEvent", "hover_event", |hover| {
        Ok(Some(fix_hover_event(hover)))
    })?;
    rename_and_fix_field(node, "clickEvent", "click_event", fix_click_event)
}

/// `fixHoverEvent`: flattens `contents` into the event.
fn fix_hover_event(mut hover: NbtTag) -> NbtTag {
    match string_or_empty(&hover, "action").as_str() {
        "show_text" => rename_field(&mut hover, "contents", "value"),
        "show_item" => hover = flatten_contents(hover, &SHOW_ITEM_FIELDS),
        "show_entity" => {
            hover = flatten_contents(hover, &SHOW_ENTITY_FIELDS);
            rename_field(&mut hover, "id", "uuid");
            rename_field(&mut hover, "type", "id");
        }
        _ => {}
    }
    hover
}

/// Removes `contents` and copies `fields` from it onto the event.
fn flatten_contents(hover: NbtTag, fields: &[&str]) -> NbtTag {
    let NbtTag::Compound(mut hover) = hover else {
        return hover;
    };
    let contents = hover.remove("contents");
    if let Some(NbtTag::Compound(contents)) = contents {
        for field in fields {
            if let Some(value) = contents.get(field) {
                set_field(&mut hover, field, value.clone());
            }
        }
    }
    NbtTag::Compound(hover)
}

/// `fixClickEvent`: renames `value` per action, dropping events vanilla no longer allows.
fn fix_click_event(mut click: NbtTag) -> Result<Option<NbtTag>, FixError> {
    let value = string_or_empty(&click, "value");
    Ok(match string_or_empty(&click, "action").as_str() {
        "open_url" => {
            if !is_web_uri(&value)? {
                return Ok(None);
            }
            rename_field(&mut click, "value", "url");
            Some(click)
        }
        "open_file" => {
            rename_field(&mut click, "value", "path");
            Some(click)
        }
        "run_command" | "suggest_command" => {
            if !is_valid_chat(&value) {
                return Ok(None);
            }
            rename_field(&mut click, "value", "command");
            Some(click)
        }
        "change_page" => {
            let NbtTag::Compound(compound) = &mut click else {
                return Ok(None);
            };
            let Some(page) = compound
                .remove("value")
                .map(|value| parse_old_page(&value))
                .transpose()?
                .flatten()
            else {
                return Ok(None);
            };
            set_field(compound, "page", NbtTag::Int(page.max(FIRST_PAGE)));
            Some(click)
        }
        _ => Some(click),
    })
}

/// `Dynamic.get(field).asString("")`.
fn string_or_empty(tag: &NbtTag, field: &str) -> String {
    let NbtTag::Compound(compound) = tag else {
        return String::new();
    };
    match compound.get(field) {
        Some(NbtTag::String(value)) => value.to_str().into_owned(),
        _ => String::new(),
    }
}

/// `validateChat`: no section signs, control characters, or delete.
fn is_valid_chat(value: &str) -> bool {
    value
        .chars()
        .all(|character| character != SECTION_SIGN && character >= ' ' && character != DELETE)
}

/// `parseOldPage`: a number's `intValue`, or `Integer.parseInt` of a string.
fn parse_old_page(value: &NbtTag) -> Result<Option<i32>, FixError> {
    if let Some(number) = JavaNumber::from_tag(value) {
        return Ok(Some(number.int_value()));
    }
    let NbtTag::String(text) = value else {
        return Ok(None);
    };
    parse_int(&text.to_str())
}

/// Java `Integer.parseInt`, which also accepts non-ASCII Unicode digits.
///
/// Steel has no table of those digits, so a string that only they could make
/// valid is refused rather than guessed at.
fn parse_int(text: &str) -> Result<Option<i32>, FixError> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let could_be_unicode_digit = |character: char| !character.is_ascii() && character.is_numeric();
    if unsigned.chars().any(could_be_unicode_digit)
        && unsigned
            .chars()
            .all(|character| character.is_ascii_digit() || could_be_unicode_digit(character))
    {
        return Err(FixError::Unsupported(format!(
            "a banner name's change_page click uses the non-ASCII digits {text:?}, which \
             Java's Integer.parseInt accepts and Steel does not port"
        )));
    }
    Ok(text.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::{is_valid_chat, parse_int};

    #[test]
    fn page_numbers_parse_like_integer_parse_int() {
        assert_eq!(parse_int("+5"), Ok(Some(5)));
        assert_eq!(parse_int("-3"), Ok(Some(-3)));
        assert_eq!(parse_int(" 5"), Ok(None));
        assert_eq!(parse_int(""), Ok(None));
        assert_eq!(parse_int("2147483648"), Ok(None));
        assert_eq!(parse_int("x\u{e9}"), Ok(None));
        assert!(parse_int("\u{663}").is_err(), "Arabic-Indic three");
    }

    #[test]
    fn commands_reject_formatting_and_control_characters() {
        assert!(is_valid_chat("/say hi"));
        assert!(!is_valid_chat("/say \u{a7}a"));
        assert!(!is_valid_chat("/say\n"));
        assert!(!is_valid_chat("\u{7f}"));
    }
}
