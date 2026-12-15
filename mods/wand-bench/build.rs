//! Generates the `steel_heritage` entry file from the probe's extractor dump and imported data in
//! `build_assets/`.

use steel_registry_codegen::content_mod;

fn main() {
    content_mod::build("steel_heritage");
}
