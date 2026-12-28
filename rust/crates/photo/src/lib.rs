//! Opens and saves photos: upright, in sRGB, with only the metadata that was
//! asked for. A photo can come from anyone, so nothing in it is trusted.
mod exif;
mod open;
mod save;

pub use exif::Exif;
pub use open::{open, read_size, Picture, MAX_BYTES, MAX_PIXELS};
pub use save::{save, Format, Keep};
