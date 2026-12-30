//! Draws a finished look on a photo: the shader of the app, pixel by pixel.
mod blend;
mod brush;
mod draw;
mod frame;
mod heal;
mod look;
mod look2;
mod maps;
mod maps2;
mod process2;

pub use blend::blend;
pub use brush::Painted;
pub use draw::draw;
pub use frame::{smaller, Frame};
pub use heal::heal;
pub use look::{Look, NUMBERS};
pub use look2::Look2;
pub use maps::{surroundings, Photo, Sample, Surroundings};
pub use maps2::Deep;
pub use process2::{draw as draw2, draw_framed};
