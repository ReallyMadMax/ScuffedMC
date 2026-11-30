//! Vanilla `GsonHelper.toStableString` over an NBT value converted with `JsonOps`.

use std::fmt::{Display, Write as _};

use simdnbt::owned::NbtTag;
use steel_utils::java::{double_to_string, float_to_string};
use steel_utils::nbt::nbt_list_values;

/// A non-finite number, which Gson's `JsonWriter` refuses to write.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct NonFiniteNumber;

/// JSON text with keys in Java string order and Gson's compact formatting.
pub(super) fn to_stable_json(tag: &NbtTag) -> Result<String, NonFiniteNumber> {
    let mut output = String::new();
    write_value(tag, &mut output)?;
    Ok(output)
}

fn write_value(tag: &NbtTag, output: &mut String) -> Result<(), NonFiniteNumber> {
    match tag {
        NbtTag::Byte(value) => push_display(output, value),
        NbtTag::Short(value) => push_display(output, value),
        NbtTag::Int(value) => push_display(output, value),
        NbtTag::Long(value) => push_display(output, value),
        NbtTag::Float(value) => {
            if !value.is_finite() {
                return Err(NonFiniteNumber);
            }
            output.push_str(&float_to_string(*value));
        }
        NbtTag::Double(value) => {
            if !value.is_finite() {
                return Err(NonFiniteNumber);
            }
            output.push_str(&double_to_string(*value));
        }
        NbtTag::String(value) => write_string(&value.to_str(), output),
        NbtTag::ByteArray(values) => {
            write_array(
                values.iter().map(|value| NbtTag::Byte(*value as i8)),
                output,
            )?;
        }
        NbtTag::IntArray(values) => write_array(values.iter().copied().map(NbtTag::Int), output)?,
        NbtTag::LongArray(values) => {
            write_array(values.iter().copied().map(NbtTag::Long), output)?;
        }
        NbtTag::List(list) => write_array(nbt_list_values(list).into_iter(), output)?,
        NbtTag::Compound(compound) => {
            let mut entries = compound
                .iter()
                .map(|(key, value)| (key.to_str(), value))
                .collect::<Vec<_>>();
            entries.sort_by(|(left, _), (right, _)| left.encode_utf16().cmp(right.encode_utf16()));
            output.push('{');
            for (index, (key, value)) in entries.into_iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_string(&key, output);
                output.push(':');
                write_value(value, output)?;
            }
            output.push('}');
        }
    }
    Ok(())
}

fn push_display(output: &mut String, value: &impl Display) {
    let _ = write!(output, "{value}");
}

fn write_array(
    values: impl Iterator<Item = NbtTag>,
    output: &mut String,
) -> Result<(), NonFiniteNumber> {
    output.push('[');
    for (index, value) in values.enumerate() {
        if index > 0 {
            output.push(',');
        }
        write_value(&value, output)?;
    }
    output.push(']');
    Ok(())
}

/// Gson `JsonWriter.string` without HTML escaping.
fn write_string(value: &str, output: &mut String) {
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\t' => output.push_str("\\t"),
            '\u{8}' => output.push_str("\\b"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\u{c}' => output.push_str("\\f"),
            '\0'..='\u{1f}' | '\u{2028}' | '\u{2029}' => {
                let _ = write!(output, "\\u{:04x}", u32::from(character));
            }
            character => output.push(character),
        }
    }
    output.push('"');
}

#[cfg(test)]
mod tests {
    use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

    use super::{NonFiniteNumber, to_stable_json};

    #[test]
    fn keys_sort_in_java_order_and_strings_escape_like_gson() {
        let hover = NbtCompound::from_values(vec![
            (
                "value".into(),
                NbtTag::String(
                    "q\"b\\s\u{1}\n\t\u{2028}\u{7f}<>&=\u{e9}\u{1f600}\u{8}\u{c}\r".into(),
                ),
            ),
            ("\u{ffff}".into(), NbtTag::Byte(1)),
            ("\u{1f600}".into(), NbtTag::Byte(2)),
            ("action".into(), NbtTag::String("show_item".into())),
            ("B".into(), NbtTag::Byte(3)),
            ("a".into(), NbtTag::Byte(4)),
        ]);
        assert_eq!(
            to_stable_json(&NbtTag::Compound(hover)),
            Ok("{\"B\":3,\"a\":4,\"action\":\"show_item\",\"value\":\"q\\\"b\\\\s\\u0001\\n\\t\\u2028\u{7f}<>&=\u{e9}\u{1f600}\\b\\f\\r\",\"\u{1f600}\":2,\"\u{ffff}\":1}".to_owned())
        );
    }

    #[test]
    fn numbers_print_like_java() {
        let list = NbtList::from(vec![
            NbtTag::Double(1.0e-5),
            NbtTag::Double(0.1),
            NbtTag::Long(10_000_000_000),
            NbtTag::Float(3.402_823_5e38),
            NbtTag::Double(12_345_678.9),
            NbtTag::Short(-300),
        ]);
        assert_eq!(
            to_stable_json(&NbtTag::List(list)),
            Ok("[1.0E-5,0.1,10000000000,3.4028235E38,1.23456789E7,-300]".to_owned())
        );
        assert_eq!(
            to_stable_json(&NbtTag::Float(f32::INFINITY)),
            Err(NonFiniteNumber)
        );
    }
}
