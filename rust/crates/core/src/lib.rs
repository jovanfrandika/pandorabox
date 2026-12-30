//! Reads Aureliano files. Nothing here panics or fails on a bad file: problems
//! come back as a list, each with a place in the text.
mod apply;
pub mod formula;
mod geometry;
pub mod js;
pub mod manifest;
mod names;
pub mod pipeline;
mod preset;
mod settings;
mod update;
mod write;
mod yaml;

pub use apply::{apply, Applied, AppliedFile, AppliedMask, Input};
pub use geometry::GEOMETRY;
pub use manifest::Manifest;
pub use names::{is_name, to_name};
pub use pipeline::{is_pipeline, Pipeline};
pub use preset::{compile, resolve_path, Def, Kind, Load, Part, Preset, Problem, Rendered, Shape, Type, API_VERSION, LIMITS};
pub use settings::{mask_settings, settings, shapes, Setting, ShapePart, CURVES, PHOTO, SHAPE_NAMES};
pub use update::{rename, update, update_pipeline};
pub use write::{shape_value, write, write_mask};
