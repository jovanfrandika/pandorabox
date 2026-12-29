//! Draws a finished look on a photo: the shader of the app, pixel by pixel.
mod draw;
mod frame;
mod look;
mod look2;
mod maps;
mod maps2;
mod process2;

pub use draw::draw;
pub use frame::Frame;
pub use look::{Look, NUMBERS};
pub use look2::Look2;
pub use maps::{surroundings, Photo, Surroundings};
pub use maps2::Deep;
pub use process2::{draw as draw2, draw_framed};
