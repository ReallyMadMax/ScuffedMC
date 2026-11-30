//! Expected trees are what vanilla 26.3's `UnflattenTextComponentFix` produced for the
//! same banner names (Gson 2.14 parsing, DFU `JsonOps` conversion).

use simdnbt::owned::{NbtCompound, NbtTag};
use steel_utils::nbt::to_canonical_snbt;

use super::unflatten_json;
use crate::datafix::FixError;

fn unflattened(json: &str) -> String {
    let tag = unflatten_json(json).expect("vanilla unflattens this name");
    to_canonical_snbt(&tag).expect("tree prints")
}

fn is_unsupported(json: &str) -> bool {
    matches!(unflatten_json(json), Err(FixError::Unsupported(_)))
}

#[test]
fn json_becomes_nbt_with_the_narrowest_number_type() {
    assert_eq!(
        unflattened(r#"{"text":"a","bold":true,"extra":[1.5, 3, true, "b"]}"#),
        r#"{bold:1b,extra:[1.5f,3b,1b,"b"],text:"a"}"#
    );
    assert_eq!(
        unflattened(
            "[0.1,1e10,-2.5e-7,1.0,3.4028234663852886E38,12345678.9,0.001,1e7,300,70000,-0.0,1E2]"
        ),
        "[0.1d,10000000000L,-2.5E-7d,1b,3.4028235E38f,1.23456789E7d,0.001d,10000000,300s,70000,0b,100b]"
    );
    assert_eq!(
        unflattened("[1.00000000000000000001,1e400,9223372036854775807,9223372036854775808]"),
        "[1.0f,Infinityf,9223372036854775807L,9.223372E18f]"
    );
}

#[test]
fn long_integers_overflow_into_doubles_until_gson_reads_them_as_text() {
    let digits = |count: usize| format!("1{}", "0".repeat(count - 1));
    assert_eq!(
        unflattened(&format!("[{}]", digits(19))),
        "[1000000000000000000L]"
    );
    assert_eq!(unflattened(&format!("[{}]", digits(20))), "[1.0E19d]");
    assert_eq!(unflattened(&format!("[{}]", digits(50))), "[1.0E49d]");
    assert_eq!(
        unflattened(&format!("[{}]", digits(100))),
        format!("[\"{}\"]", digits(100)),
        "Gson's long accumulator wraps to zero after 64 zeros and gives up on the number"
    );
    let long_fraction = format!("1.{}", "5".repeat(1020));
    assert_eq!(
        unflattened(&format!("[{long_fraction}]")),
        "[1.5555555555555556d]"
    );
    let too_long = format!("1.{}", "5".repeat(1022));
    assert_eq!(
        unflattened(&format!("[{too_long}]")),
        format!("[\"{too_long}\"]"),
        "a number filling Gson's 1024-character buffer is read as an unquoted literal"
    );
}

#[test]
fn numbers_gson_refuses_turn_the_whole_name_into_text() {
    for json in [
        r#"{"text":"a","extra":[1e10000]}"#,
        r#"{"text":"a","extra":[1.5e-9999]}"#,
        r#"{"text":"a","extra":[1e99999999999999999999]}"#,
    ] {
        assert_eq!(
            unflatten_json(json),
            Ok(NbtTag::String(json.into())),
            "{json}"
        );
    }
    assert_eq!(unflattened("[1e9999,1.5e-9998]"), "[Infinityf,0.0f]");
}

#[test]
fn nulls_and_empty_documents_become_text() {
    for json in [
        "null",
        "",
        "  ",
        r#"{"text":"a","x":null}"#,
        r#"{"text":"a","extra":[null,"b"]}"#,
    ] {
        assert_eq!(
            unflatten_json(json),
            Ok(NbtTag::String(json.into())),
            "{json:?}"
        );
    }
}

#[test]
fn strings_keep_escapes_duplicates_and_raw_control_characters() {
    assert_eq!(unflattened(r#""hello""#), r#""hello""#);
    assert_eq!(unflattened("\t{\"text\":\"ws\"}\n"), r#"{text:"ws"}"#);
    assert_eq!(unflattened(r#"{"text":"a","text":"b"}"#), r#"{text:"b"}"#);
    assert_eq!(
        unflatten_json("{\"text\":\"\\u003c\\ud83d\\ude00\\/\\n\u{1}\"}"),
        Ok(NbtTag::Compound(NbtCompound::from_values(vec![(
            "text".into(),
            NbtTag::String("<\u{1f600}/\n\u{1}".into())
        )])))
    );
}

#[test]
fn nesting_past_gsons_limit_turns_the_name_into_text() {
    let nested = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
    assert!(matches!(unflatten_json(&nested(255)), Ok(NbtTag::List(_))));
    let too_deep = nested(256);
    assert_eq!(
        unflatten_json(&too_deep),
        Ok(NbtTag::String(too_deep.as_str().into()))
    );
}

#[test]
fn json_only_gsons_lenient_reader_accepts_is_refused() {
    assert!(is_unsupported("{text:hi}"));
    assert!(is_unsupported(r#"{"text":"#));
    assert!(is_unsupported(r#"{"text":"a"}{"text":"b"}"#));
    assert!(is_unsupported(r#"{"text":"a"} x"#));
    assert!(is_unsupported("[01]"));
    assert!(is_unsupported(r#"["a",]"#));
    assert!(is_unsupported(r#""\'""#));
    assert!(
        is_unsupported(r#""\ud83d""#),
        "a lone surrogate has no Rust string"
    );
}
