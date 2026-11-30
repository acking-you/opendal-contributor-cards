//! The geometry behind every card, the same wherever it is computed:
//!
//! - [`Rng`]: FNV-1a over a string seeds mulberry32, so the same id always
//!   draws the same card.
//! - [`Terrain`]: the owner's land. Value noise on a seeded lattice, a few
//!   octaves of it with a little domain warp, and a massif for each place
//!   they worked most, its summit climbed to where the land is highest.
//! - [`outline`]: the card's rounded rectangle, for meshes and masks.

mod contour;
mod outline;
mod rng;
mod terrain;

pub use contour::contours;
pub use outline::{outline, rounded_rect_sdf};
pub use rng::Rng;
pub use terrain::{Heights, Peak, Terrain};

/// The card face, in card units.
pub const W: f64 = 1000.0;
/// See [`W`].
pub const H: f64 = 631.0;
/// The corner radius, in card units.
pub const R: f64 = 32.0;
/// The margin the type keeps from the edges, in card units.
pub const M: f64 = 64.0;
