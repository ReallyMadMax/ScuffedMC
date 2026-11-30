//! Saving and loading a panda's genes.

use simdnbt::owned::NbtCompound;

use super::super::gene::Gene;
use super::{field, on_floor, reload, save, spawn_panda};

#[test]
fn genes_save_under_their_vanilla_names() {
    let fixture = field("panda_saving_genes");
    let world = &fixture.world;
    let panda = spawn_panda(world, on_floor(0, 0), Gene::Lazy);
    panda.set_hidden_gene(Gene::Brown);

    let nbt = save(&panda);
    assert_eq!(
        nbt.string("MainGene").map(ToString::to_string),
        Some("lazy".to_owned())
    );
    assert_eq!(
        nbt.string("HiddenGene").map(ToString::to_string),
        Some("brown".to_owned())
    );

    let loaded = reload(world, &nbt);
    assert_eq!(loaded.main_gene(), Gene::Lazy);
    assert_eq!(loaded.hidden_gene(), Gene::Brown);
    assert!(loaded.is_lazy());
}

#[test]
fn missing_or_unknown_genes_load_as_normal() {
    let fixture = field("panda_saving_defaults");
    let world = &fixture.world;

    let bare = reload(world, &NbtCompound::new());
    assert_eq!(bare.main_gene(), Gene::Normal);
    assert_eq!(bare.hidden_gene(), Gene::Normal);

    let mut nbt = NbtCompound::new();
    nbt.insert("MainGene", "sleepy");
    nbt.insert("HiddenGene", "weak");
    let odd = reload(world, &nbt);
    assert_eq!(odd.main_gene(), Gene::Normal);
    assert_eq!(odd.hidden_gene(), Gene::Weak);
}
