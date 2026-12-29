//! Opens and saves photos: upright, with only the metadata that was
//! asked for. A photo can come from anyone, so nothing in it is trusted.
mod exif;
mod open;
mod save;

pub use exif::Exif;
pub use open::{open, open_deep, read_size, DeepPicture, Picture, MAX_BYTES, MAX_PIXELS};
pub use save::{save, save_deep, to_8_bits, Format, Keep};
