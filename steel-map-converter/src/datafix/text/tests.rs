//! Each expected name is the banner name vanilla 26.3's datafixer produced for the
//! same input, printed with `Tag.toString`.

use simdnbt::owned::{NbtCompound, NbtList, NbtTag};
use steel_utils::nbt::{parse_snbt, to_canonical_snbt};
use steel_utils::version::DATA_VERSION;

use crate::datafix::{FixError, fix_map_data};

/// Banner names from before 1.21.5 were JSON strings.
const JSON_ERA: i32 = 2600;

fn fix_name(data_version: i32, name: NbtTag) -> Result<String, FixError> {
    let banner = NbtCompound::from_values(vec![
        ("pos".into(), NbtTag::IntArray(vec![1, 2, 3])),
        ("name".into(), name),
    ]);
    let data = NbtCompound::from_values(vec![(
        "banners".into(),
        NbtTag::List(NbtList::Compound(vec![banner])),
    )]);
    let root = NbtCompound::from_values(vec![("data".into(), NbtTag::Compound(data))]);
    let fixed = fix_map_data(root, data_version)?;
    let Some(NbtTag::Compound(data)) = fixed.get("data") else {
        panic!("data survives fixing");
    };
    let Some(NbtTag::List(NbtList::Compound(banners))) = data.get("banners") else {
        panic!("banners survive fixing");
    };
    let name = banners[0].get("name").expect("the name survives fixing");
    Ok(to_canonical_snbt(name).expect("name prints"))
}

fn json_name(json: &str) -> String {
    fix_name(JSON_ERA, NbtTag::String(json.into())).expect("vanilla fixes this name")
}

fn nbt_name(data_version: i32, snbt: &str) -> String {
    fix_name(data_version, parse_snbt(snbt).expect("test SNBT parses"))
        .expect("vanilla fixes this name")
}

#[test]
fn string_flags_become_booleans_on_typed_components_only() {
    assert_eq!(
        json_name(
            r#"{"text":"a","bold":"true","italic":"false","extra":[{"text":"b","underlined":"true"}]}"#
        ),
        r#"{bold:1b,extra:[{text:"b",underlined:1b}],italic:0b,text:"a"}"#
    );
    assert_eq!(
        json_name(
            r#"{"text":"x","bold":"yes","italic":1,"underlined":"True","obfuscated":"TRUE","strikethrough":true}"#
        ),
        r#"{bold:0b,italic:1b,obfuscated:1b,strikethrough:1b,text:"x",underlined:1b}"#
    );
    assert_eq!(
        json_name(
            r#"{"translate":"x.y","with":[{"text":"w","bold":"true"}],"separator":{"text":",","bold":"true"}}"#
        ),
        r#"{separator:{bold:1b,text:","},translate:"x.y",with:[{bold:"true",text:"w"}]}"#,
        "DFU does not type translation arguments"
    );
    assert_eq!(
        json_name(r#"[{"text":"a","bold":"true"},"b",["c",{"text":"d","bold":"true"}]]"#),
        r#"[{bold:1b,text:"a"},"b",["c",{bold:1b,text:"d"}]]"#
    );
}

#[test]
fn untyped_fields_keep_their_old_format() {
    assert_eq!(
        json_name(r#"{"text":"x","extra":[1,{"text":"a","bold":"true"}]}"#),
        r#"{extra:[1b,{bold:"true",text:"a"}],text:"x"}"#,
        "a list with a non-component element is not typed at all"
    );
    assert_eq!(
        json_name(r#"{"text":"x","extra":{"text":"a","bold":"true"}}"#),
        r#"{extra:{bold:"true",text:"a"},text:"x"}"#
    );
    assert_eq!(
        json_name(r#"{"text":"x","separator":5,"extra":[{"text":"a","bold":"true"}]}"#),
        r#"{extra:[{bold:1b,text:"a"}],separator:5b,text:"x"}"#
    );
    assert_eq!(
        json_name(r#"[1,{"text":"a","bold":"true"}]"#),
        r#"[{bold:1b,text:"a"}]"#,
        "the unflattened root is read with partial results"
    );
}

#[test]
fn lists_holding_a_non_component_are_never_typed() {
    assert_eq!(
        nbt_name(4290, r#"[1,{text:"a",bold:"true"}]"#),
        r#"[1,{bold:"true",text:"a"}]"#
    );
    assert_eq!(
        nbt_name(
            4290,
            r#"{text:"x",separator:[1,{text:"a",bold:"true"}],hoverEvent:{action:"show_text",contents:[2,{text:"b",italic:"true"}]}}"#
        ),
        r#"{hover_event:{action:"show_text",value:[2,{italic:"true",text:"b"}]},separator:[1,{bold:"true",text:"a"}],text:"x"}"#
    );
}

#[test]
fn legacy_show_text_hovers_keep_their_component_unfixed() {
    assert_eq!(
        json_name(
            r#"{"text":"a","hoverEvent":{"action":"show_text","value":{"text":"tip","bold":"true"}}}"#
        ),
        r#"{hover_event:{action:"show_text",value:{bold:"true",text:"tip"}},text:"a"}"#
    );
    assert_eq!(
        json_name(
            r#"{"text":"a","hoverEvent":{"action":"show_text","contents":{"text":"c","italic":"true"},"value":"v"}}"#
        ),
        r#"{hover_event:{action:"show_text",value:"v"},text:"a"}"#
    );
    assert_eq!(
        json_name(
            r#"{"text":"a","extra":["b",{"text":"c","hoverEvent":{"action":"show_text","value":"legacy"}}]}"#
        ),
        r#"{extra:["b",{hover_event:{action:"show_text",value:"legacy"},text:"c"}],text:"a"}"#
    );
}

#[test]
fn events_inside_a_converted_legacy_show_text_are_refused() {
    for json in [
        r#"{"text":"a","hoverEvent":{"action":"show_text","value":{"text":"v","clickEvent":{"action":"open_file","value":"f"}}}}"#,
        r#"{"text":"a","hoverEvent":{"action":"show_text","contents":"c","value":{"text":"v","extra":[{"text":"e","clickEvent":{"action":"open_file","value":"f"}}]}}}"#,
        r#"{"text":"a","hoverEvent":{"action":"show_text","value":{"text":"c","hoverEvent":{"action":"show_text","value":"inner"}}}}"#,
    ] {
        assert!(
            matches!(
                fix_name(JSON_ERA, NbtTag::String(json.into())),
                Err(FixError::Unsupported(_))
            ),
            "vanilla half-converts the events in {json}"
        );
    }
}

#[test]
fn modern_hover_contents_are_typed_children() {
    assert_eq!(
        json_name(
            r#"{"text":"x","hoverEvent":{"action":"show_text","contents":{"text":"c","bold":"true"}}}"#
        ),
        r#"{hover_event:{action:"show_text",value:{bold:1b,text:"c"}},text:"x"}"#
    );
    assert_eq!(
        json_name(r#"{"text":"x","hoverEvent":{"action":"show_text","contents":5}}"#),
        r#"{hover_event:{action:"show_text",value:5b},text:"x"}"#
    );
    assert_eq!(
        json_name(
            r#"{"text":"x","extra":[{"text":"y","hoverEvent":{"action":"show_text","contents":{"text":"z","extra":[{"text":"w","bold":"true"}]}}}]}"#
        ),
        r#"{extra:[{hover_event:{action:"show_text",value:{extra:[{bold:1b,text:"w"}],text:"z"}},text:"y"}],text:"x"}"#
    );
    assert_eq!(
        json_name(
            r#"{"text":"x","hoverEvent":{"action":"show_text","contents":{"text":"c","hoverEvent":{"action":"show_text","value":{"text":"inner","bold":"true"}}}}}"#
        ),
        r#"{hover_event:{action:"show_text",value:{hover_event:{action:"show_text",value:{bold:"true",text:"inner"}},text:"c"}},text:"x"}"#
    );
}

#[test]
fn entity_hovers_flatten_and_only_the_schema_name_is_typed() {
    assert_eq!(
        json_name(
            r#"{"text":"a","hoverEvent":{"action":"show_entity","contents":{"type":"minecraft:pig","id":"0-0-0-0-1","name":{"text":"Piggy","bold":"true"}}}}"#
        ),
        r#"{hover_event:{action:"show_entity",id:"minecraft:pig",name:{bold:"true",text:"Piggy"},uuid:"0-0-0-0-1"},text:"a"}"#
    );
    assert_eq!(
        json_name(
            r#"{"text":"x","hoverEvent":{"action":"show_entity","name":{"text":"n","bold":"true"},"contents":{"type":"minecraft:pig","id":"00000000-0000-0000-0000-000000000001"}}}"#
        ),
        r#"{hover_event:{action:"show_entity",id:"minecraft:pig",name:{bold:1b,text:"n"},uuid:"00000000-0000-0000-0000-000000000001"},text:"x"}"#
    );
}

#[test]
fn other_legacy_hovers_become_placeholder_text() {
    let placeholder = |json: &str| {
        format!(
            "{{hover_event:{{action:\"show_text\",value:{{text:'Legacy hoverEvent: {json}'}}}},text:\"a\"}}"
        )
    };
    assert_eq!(
        json_name(
            r#"{"text":"a","hoverEvent":{"action":"show_achievement","value":"achievement.x"}}"#
        ),
        placeholder(r#"{"action":"show_achievement","value":"achievement.x"}"#)
    );
    assert_eq!(
        json_name(
            r#"{"text":"a","hoverEvent":{"action":"show_item","value":{"b":[1,2],"a":{"z":true,"y":false}}}}"#
        ),
        placeholder(r#"{"action":"show_item","value":{"a":{"y":0,"z":1},"b":[1,2]}}"#)
    );
    assert_eq!(
        json_name(r#"{"text":"a","hoverEvent":{"value":"x"}}"#),
        placeholder(r#"{"value":"x"}"#)
    );
    assert_eq!(
        json_name(r#"{"text":"a","hoverEvent":{"action":5,"value":"v"}}"#),
        placeholder(r#"{"action":5,"value":"v"}"#)
    );
    assert_eq!(
        json_name(
            r#"{"text":"a","hoverEvent":{"action":"show_entity","value":"{x}","name":{"text":"n","bold":"true"}}}"#
        ),
        placeholder(r#"{"action":"show_entity","name":{"bold":"true","text":"n"},"value":"{x}"}"#),
        "the placeholder shows the hover from before the pass fixed its children"
    );
    assert_eq!(
        json_name(r#"{"text":"a","hoverEvent":{"action":"show_item","value":[1.5,2.5e-5]}}"#),
        placeholder(r#"{"action":"show_item","value":[1.5,2.5E-5]}"#)
    );
    assert!(matches!(
        fix_name(
            JSON_ERA,
            NbtTag::String(
                r#"{"text":"a","hoverEvent":{"action":"show_item","value":1e400}}"#.into()
            )
        ),
        Err(FixError::RejectedByVanilla(_))
    ));
}

#[test]
fn untyped_hovers_only_move_alongside_a_click_event() {
    assert_eq!(
        json_name(r#"{"text":"a","hoverEvent":{"action":"show_achievement","x":1}}"#),
        r#"{hoverEvent:{action:"show_achievement",x:1b},text:"a"}"#
    );
    assert_eq!(
        json_name(
            r#"{"text":"a","hoverEvent":{"action":"show_achievement","x":1},"clickEvent":{"action":"open_file","value":"f"}}"#
        ),
        r#"{click_event:{action:"open_file",path:"f"},hover_event:{action:"show_achievement",x:1b},text:"a"}"#
    );
    assert_eq!(
        json_name(r#"{"text":"a","hoverEvent":"notamap"}"#),
        r#"{hoverEvent:"notamap",text:"a"}"#
    );
}

#[test]
fn click_events_are_renamed_or_dropped_like_vanilla() {
    assert_eq!(
        json_name(
            r#"{"text":"x","clickEvent":{"action":"change_page","value":"+5"},"extra":[
            {"text":"a","clickEvent":{"action":"change_page","value":"-3"}},
            {"text":"b","clickEvent":{"action":"change_page","value":" 5"}},
            {"text":"c","clickEvent":{"value":"v"}},
            {"text":"d","clickEvent":{"action":"open_url","value":"HTTP://X"}},
            {"text":"e","clickEvent":{"action":"open_url","value":"http:foo"}},
            {"text":"f","clickEvent":{"action":"open_url","value":"http://"}},
            {"text":"g","clickEvent":{"action":"open_url","value":"ftp://x"}},
            {"text":"h","clickEvent":{"action":"change_page","value":2.7}},
            {"text":"i","clickEvent":"str"},
            {"text":"j","clickEvent":{"action":"run_command","value":5}},
            {"text":"k","clickEvent":{"action":"run_command","value":"/say §a"}},
            {"text":"l","clickEvent":{"action":"suggest_command","value":"/hi"}},
            {"text":"m","clickEvent":{"action":"copy_to_clipboard","value":"cp"}}]}"#
        ),
        r#"{click_event:{action:"change_page",page:5},extra:[{click_event:{action:"change_page",page:1},text:"a"},{text:"b"},{click_event:{value:"v"},text:"c"},{click_event:{action:"open_url",url:"HTTP://X"},text:"d"},{click_event:{action:"open_url",url:"http:foo"},text:"e"},{text:"f"},{text:"g"},{click_event:{action:"change_page",page:2},text:"h"},{click_event:"str",text:"i"},{click_event:{action:"run_command",command:5b},text:"j"},{text:"k"},{click_event:{action:"suggest_command",command:"/hi"},text:"l"},{click_event:{action:"copy_to_clipboard",value:"cp"},text:"m"}],text:"x"}"#
    );
    assert!(matches!(
        fix_name(
            JSON_ERA,
            NbtTag::String(
                r#"{"text":"a","clickEvent":{"action":"open_url","value":"http://[::1]/"}}"#.into()
            )
        ),
        Err(FixError::Unsupported(_))
    ));
}

#[test]
fn each_fix_only_runs_on_data_older_than_its_schema() {
    assert_eq!(
        nbt_name(
            4290,
            r#"{text:"a",bold:"true",hoverEvent:{action:"show_text",value:{text:"v",italic:"1"}}}"#
        ),
        r#"{bold:1b,hover_event:{action:"show_text",value:{italic:"1",text:"v"}},text:"a"}"#
    );
    assert_eq!(
        nbt_name(
            4291,
            r#"{text:"a",bold:"true",hoverEvent:{action:"show_text",contents:"t"},clickEvent:{action:"open_url",value:"https://a"}}"#
        ),
        r#"{bold:"true",click_event:{action:"open_url",url:"https://a"},hover_event:{action:"show_text",value:"t"},text:"a"}"#
    );
    assert_eq!(
        nbt_name(
            4290,
            r#"{text:"a",hoverEvent:{action:"show_entity",contents:{type:"minecraft:potion",id:[I;0,0,0,1]}}}"#
        ),
        r#"{hover_event:{action:"show_entity",id:"minecraft:potion",uuid:[I;0,0,0,1]},text:"a"}"#
    );
    assert_eq!(
        nbt_name(4292, r#"{text:"a",bold:"true"}"#),
        r#"{bold:"true",text:"a"}"#
    );
}

#[test]
fn names_dfu_cannot_type_are_never_touched() {
    assert_eq!(fix_name(JSON_ERA, NbtTag::Int(5)), Ok("5".to_owned()));
    assert_eq!(
        fix_name(
            JSON_ERA,
            parse_snbt(r#"{text:"a",bold:"true"}"#).expect("SNBT")
        ),
        Ok(r#"{bold:"true",text:"a"}"#.to_owned()),
        "before 4290 only strings are typed names"
    );
    assert_eq!(fix_name(4290, NbtTag::Int(5)), Ok("5".to_owned()));
    assert_eq!(nbt_name(4290, r#""plain""#), r#""plain""#);
}

#[test]
fn stored_heterogeneous_lists_are_read_unwrapped() {
    let wrapped = NbtCompound::from_values(vec![("".into(), NbtTag::String("b".into()))]);
    let styled = NbtCompound::from_values(vec![
        ("text".into(), NbtTag::String("c".into())),
        ("bold".into(), NbtTag::String("true".into())),
    ]);
    let name = NbtCompound::from_values(vec![
        ("text".into(), NbtTag::String("a".into())),
        (
            "extra".into(),
            NbtTag::List(NbtList::Compound(vec![wrapped, styled])),
        ),
    ]);
    assert_eq!(
        fix_name(4290, NbtTag::Compound(name)),
        Ok(r#"{extra:["b",{bold:1b,text:"c"}],text:"a"}"#.to_owned())
    );
}

#[test]
fn json_numbers_and_booleans_at_the_root_make_vanilla_throw() {
    for json in ["5", "true", "1.0"] {
        assert!(
            matches!(
                fix_name(JSON_ERA, NbtTag::String(json.into())),
                Err(FixError::RejectedByVanilla(_))
            ),
            "{json}"
        );
    }
}

#[test]
fn item_hovers_need_item_stack_fixes_until_26_3() {
    let item_hover = r#"{text:"a",hover_event:{action:"show_item",id:"minecraft:chain"}}"#;
    assert!(matches!(
        fix_name(4292, parse_snbt(item_hover).expect("SNBT")),
        Err(FixError::Unsupported(_))
    ));
    assert!(matches!(
        fix_name(JSON_ERA, NbtTag::String(r#"{"text":"a","hoverEvent":{"action":"show_item","contents":{"id":"minecraft:chain","count":2}}}"#.into())),
        Err(FixError::Unsupported(_))
    ));
    assert_eq!(
        nbt_name(DATA_VERSION, item_hover),
        r#"{hover_event:{action:"show_item",id:"minecraft:chain"},text:"a"}"#
    );
}

#[test]
fn deeply_nested_names_are_refused_while_dfu_would_recurse_through_them() {
    let nested = |levels: usize| {
        format!(
            "{}\"x\"{}",
            r#"{"text":"a","extra":["#.repeat(levels),
            "]}".repeat(levels)
        )
    };
    assert!(fix_name(JSON_ERA, NbtTag::String(nested(16).into())).is_ok());
    assert!(matches!(
        fix_name(JSON_ERA, NbtTag::String(nested(40).into())),
        Err(FixError::Unsupported(_))
    ));
    let deep = parse_snbt(
        &nested(40)
            .replace("\"text\"", "text")
            .replace("\"extra\"", "extra"),
    )
    .expect("SNBT");
    assert!(
        fix_name(DATA_VERSION, deep).is_ok(),
        "26.3 data skips DFU entirely"
    );
}
