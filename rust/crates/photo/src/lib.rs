//! Opens and saves photos: upright, with only the metadata that was
//! asked for. A photo can come from anyone, so nothing in it is trusted.
mod embed;
mod exif;
mod open;
mod preview;
mod raw;
mod save;

pub use embed::{embed, is_photo, manifest_in};
pub use exif::Exif;
pub use open::{open, open_deep, open_raw, read_size, DeepPicture, Picture, MAX_BYTES, MAX_PIXELS};
pub use raw::is_raw;
pub use save::{save, save_deep, to_8_bits, Format, Keep};
