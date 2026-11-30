//! # Steel Map Converter
//!
//! Imports vanilla Minecraft maps into a Steel domain while the server is stopped.
//!
//! Vanilla keeps each map in its own saved-data file. This crate reads those
//! files from either vanilla layout, runs the vanilla datafixes that touch map
//! data, decodes them as vanilla 26.3's codecs would, and writes them through
//! Steel's [`steel_core::map::storage`] layer. Map ids are kept, since items
//! refer to them, and a map Steel already has is never overwritten.

mod codec;
mod convert;
mod datafix;
mod error;
mod java;
mod nbt_file;
mod report;
mod vanilla_world;

pub use convert::{ConvertOptions, DimensionRemap, convert};
pub use error::{ConvertError, MapFailure};
pub use report::{ConversionReport, FailedMap, ImportedMap, SkippedMap};
pub use vanilla_world::VanillaLayout;
