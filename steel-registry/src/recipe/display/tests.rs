use crate::vanilla_recipe_display_types;

#[test]
fn recipe_display_type_ids_follow_vanilla_registration_order() {
    assert_eq!(vanilla_recipe_display_types::CRAFTING_SHAPELESS, 0);
    assert_eq!(vanilla_recipe_display_types::CRAFTING_SHAPED, 1);
    assert_eq!(vanilla_recipe_display_types::FURNACE, 2);
    assert_eq!(vanilla_recipe_display_types::STONECUTTER, 3);
    assert_eq!(vanilla_recipe_display_types::SMITHING, 4);
}

mod encoding {
    use std::io::Cursor;

    use steel_utils::Identifier;
    use steel_utils::codec::VarInt;
    use steel_utils::serial::{ReadFrom, WriteTo};

    use super::super::{RecipeDisplay, RecipeDisplayEntry, RecipeDisplayId, SlotDisplay};
    use crate::recipe::{Ingredient, vanilla_recipe_book_categories};
    use crate::{
        RegistryEntry, init_vanilla_registry, vanilla_items, vanilla_recipe_display_types,
        vanilla_slot_display_types,
    };

    fn var_int(cursor: &mut Cursor<&[u8]>) -> i32 {
        let Ok(value) = VarInt::read(cursor) else {
            panic!("a VarInt is next");
        };
        value.0
    }

    fn identifier(cursor: &mut Cursor<&[u8]>) -> Identifier {
        let Ok(value) = Identifier::read(cursor) else {
            panic!("an identifier is next");
        };
        value
    }

    fn encode(value: &impl WriteTo) -> Vec<u8> {
        let mut bytes = Vec::new();
        assert!(value.write(&mut bytes).is_ok());
        bytes
    }

    fn planks() -> Identifier {
        Identifier::vanilla_static("planks")
    }

    #[test]
    fn ingredient_display_is_its_holder_set_like_vanilla() {
        init_vanilla_registry();
        assert_eq!(
            Ingredient::Tag(planks()).display(),
            SlotDisplay::Tag(Ingredient::Tag(planks()))
        );
        assert_eq!(
            Ingredient::Item(&vanilla_items::STICK).display(),
            SlotDisplay::Tag(Ingredient::Item(&vanilla_items::STICK))
        );
        assert_eq!(Ingredient::Empty.display(), SlotDisplay::Empty);
    }

    #[test]
    fn slot_display_item_encodes_type_then_item_id() {
        init_vanilla_registry();
        let bytes = encode(&SlotDisplay::Item(&vanilla_items::CRAFTING_TABLE));
        let mut cursor = Cursor::new(bytes.as_slice());

        assert_eq!(var_int(&mut cursor), vanilla_slot_display_types::ITEM);
        assert_eq!(
            var_int(&mut cursor) as usize,
            vanilla_items::CRAFTING_TABLE.id()
        );
        assert_eq!(cursor.position() as usize, bytes.len());
    }

    #[test]
    fn slot_display_tag_encodes_a_named_holder_set() {
        init_vanilla_registry();
        let bytes = encode(&Ingredient::Tag(planks()).display());
        let mut cursor = Cursor::new(bytes.as_slice());

        assert_eq!(var_int(&mut cursor), vanilla_slot_display_types::TAG);
        assert_eq!(var_int(&mut cursor), 0);
        assert_eq!(identifier(&mut cursor), planks());
        assert_eq!(cursor.position() as usize, bytes.len());
    }

    #[test]
    fn recipe_display_entry_encodes_vanilla_field_order() {
        init_vanilla_registry();
        let entry = RecipeDisplayEntry {
            id: RecipeDisplayId(7),
            display: RecipeDisplay::Shapeless {
                ingredients: vec![SlotDisplay::Empty],
                result: SlotDisplay::AnyFuel,
                station: SlotDisplay::Empty,
            },
            group: Some(2),
            category: &vanilla_recipe_book_categories::CRAFTING_MISC,
            crafting_requirements: Some(vec![Ingredient::Item(&vanilla_items::STICK)]),
        };
        let bytes = encode(&entry);
        let mut cursor = Cursor::new(bytes.as_slice());

        assert_eq!(var_int(&mut cursor), 7, "display id");
        assert_eq!(
            var_int(&mut cursor),
            vanilla_recipe_display_types::CRAFTING_SHAPELESS
        );
        assert_eq!(var_int(&mut cursor), 1, "one ingredient slot");
        assert_eq!(var_int(&mut cursor), vanilla_slot_display_types::EMPTY);
        assert_eq!(var_int(&mut cursor), vanilla_slot_display_types::ANY_FUEL);
        assert_eq!(var_int(&mut cursor), vanilla_slot_display_types::EMPTY);
        assert_eq!(var_int(&mut cursor), 3, "group 2 as an optional VarInt");
        assert_eq!(
            var_int(&mut cursor) as usize,
            vanilla_recipe_book_categories::CRAFTING_MISC.id()
        );
        let Ok(present) = bool::read(&mut cursor) else {
            panic!("requirements presence is next");
        };
        assert!(present);
        assert_eq!(var_int(&mut cursor), 1, "one requirement");
        assert_eq!(var_int(&mut cursor), 2, "a direct holder set of one item");
        assert_eq!(var_int(&mut cursor) as usize, vanilla_items::STICK.id());
        assert_eq!(cursor.position() as usize, bytes.len());
    }
}

mod recipes {
    use steel_utils::Identifier;

    use super::super::{RecipeDisplay, SlotDisplay};
    use crate::recipe::{
        Ingredient, RecipeBookCategoryRef, UntypedRecipeRef, recipe_book_category,
        vanilla_recipe_book_categories as categories,
    };
    use crate::{REGISTRY, init_vanilla_registry, vanilla_items};

    fn key(path: &'static str) -> Identifier {
        Identifier::vanilla_static(path)
    }

    fn recipe(path: &'static str) -> UntypedRecipeRef {
        init_vanilla_registry();
        let Some(recipe) = REGISTRY.recipes.by_key(&key(path)) else {
            panic!("vanilla recipe {path} is registered");
        };
        recipe
    }

    fn displays(path: &'static str) -> Vec<RecipeDisplay> {
        init_vanilla_registry();
        REGISTRY
            .recipes
            .displays_for(&key(path))
            .iter()
            .map(|entry| entry.display.clone())
            .collect()
    }

    fn is_stack(display: &SlotDisplay, item: crate::items::ItemRef, count: i32) -> bool {
        matches!(display, SlotDisplay::ItemStack(stack) if stack.item() == item && stack.count() == count)
    }

    fn category(path: &'static str) -> RecipeBookCategoryRef {
        recipe_book_category(recipe(path))
    }

    #[test]
    fn shaped_recipe_display_matches_vanilla() {
        let table = displays("crafting_table");
        let [
            RecipeDisplay::Shaped {
                width,
                height,
                ingredients,
                result,
                station,
            },
        ] = table.as_slice()
        else {
            panic!("the crafting table has one shaped display");
        };
        assert_eq!((*width, *height), (2, 2));
        let planks = SlotDisplay::Tag(Ingredient::Tag(key("planks")));
        assert_eq!(ingredients, &vec![planks; 4]);
        assert!(is_stack(result, &vanilla_items::CRAFTING_TABLE, 1));
        assert_eq!(station, &SlotDisplay::Item(&vanilla_items::CRAFTING_TABLE));
    }

    #[test]
    fn cooking_display_uses_the_furnace_of_its_type() {
        let smelting = displays("iron_ingot_from_smelting_raw_iron");
        let [
            RecipeDisplay::Furnace {
                fuel,
                result,
                station,
                duration,
                experience,
                ..
            },
        ] = smelting.as_slice()
        else {
            panic!("a smelting recipe has one furnace display");
        };
        assert_eq!(fuel, &SlotDisplay::AnyFuel);
        assert!(is_stack(result, &vanilla_items::IRON_INGOT, 1));
        assert_eq!(station, &SlotDisplay::Item(&vanilla_items::FURNACE));
        assert_eq!(*duration, 200);
        assert!((experience - 0.7).abs() < f32::EPSILON);

        let blasting = displays("iron_ingot_from_blasting_raw_iron");
        let [RecipeDisplay::Furnace { station, .. }] = blasting.as_slice() else {
            panic!("a blasting recipe has one furnace display");
        };
        assert_eq!(station, &SlotDisplay::Item(&vanilla_items::BLAST_FURNACE));
    }

    #[test]
    fn transmute_recipe_has_one_display_per_material_count() {
        let all = displays("map_cloning");
        assert_eq!(all.len(), 8, "material counts 1 through 8");
        let RecipeDisplay::Shapeless {
            ingredients,
            result,
            ..
        } = &all[2]
        else {
            panic!("transmute displays are shapeless");
        };
        assert_eq!(ingredients.len(), 4, "the input and three maps");
        let SlotDisplay::Composite(results) = result else {
            panic!("a result without an item shows every input item");
        };
        assert!(
            results
                .iter()
                .all(|stack| matches!(stack, SlotDisplay::ItemStack(stack) if stack.count() == 4))
        );
    }

    #[test]
    fn special_recipes_have_no_display() {
        assert!(displays("repair_item").is_empty());
    }

    #[test]
    fn display_ids_are_dense_and_groups_are_numbered_by_first_use() {
        init_vanilla_registry();
        let entries = REGISTRY.recipes.displays();
        assert!(!entries.is_empty());
        for (index, entry) in entries.iter().enumerate() {
            assert_eq!(entry.id.0 as usize, index);
        }
        // Vanilla numbers every recipe's group in recipe order, displays or not.
        let mut groups: rustc_hash::FxHashMap<String, i32> = rustc_hash::FxHashMap::default();
        for recipe in REGISTRY.recipes.iter() {
            let group = recipe
                .data()
                .properties()
                .and_then(|properties| properties.recipe_book.as_ref())
                .and_then(|book| book.group.clone())
                .filter(|group| !group.is_empty());
            let expected = group.map(|group| {
                let next = i32::try_from(groups.len()).unwrap_or(i32::MAX);
                *groups.entry(group).or_insert(next)
            });
            for entry in REGISTRY.recipes.displays_for(recipe.key()) {
                assert_eq!(entry.group, expected, "group of {}", recipe.key());
            }
        }
    }

    #[test]
    fn display_lookup_round_trips() {
        init_vanilla_registry();
        let entry = &REGISTRY.recipes.displays_for(&key("crafting_table"))[0];
        let Some((found, owner)) = REGISTRY.recipes.display_by_id(entry.id) else {
            panic!("the display id resolves");
        };
        assert_eq!(found, entry);
        assert_eq!(owner.key(), &key("crafting_table"));
        assert!(
            REGISTRY
                .recipes
                .display_by_id(super::super::RecipeDisplayId(i32::MAX))
                .is_none()
        );
    }

    #[test]
    fn recipe_book_categories_follow_vanilla() {
        let is = |path, expected: RecipeBookCategoryRef| {
            assert!(std::ptr::eq(category(path), expected), "category of {path}");
        };
        is("crafting_table", &categories::CRAFTING_MISC);
        is("cooked_beef", &categories::FURNACE_FOOD);
        is(
            "iron_ingot_from_blasting_raw_iron",
            &categories::BLAST_FURNACE_MISC,
        );
        is("cooked_beef_from_smoking", &categories::SMOKER_FOOD);
        is("cooked_beef_from_campfire_cooking", &categories::CAMPFIRE);
    }
}

#[test]
fn every_learnable_recipe_has_placement_data() {
    crate::init_vanilla_registry();
    let missing: Vec<String> = crate::REGISTRY
        .recipes
        .iter()
        .filter(|recipe| !recipe.is_special() && recipe.placement().is_none())
        .map(|recipe| recipe.key().to_string())
        .collect();
    assert!(missing.is_empty(), "no placement: {missing:?}");
}
