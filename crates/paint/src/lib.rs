//! A card's ink, laid out once and painted onto any [`Surface`]: the
//! browser's canvas (where it becomes a texture) or anything else that can
//! fill shapes and set type.
//!
//! The ink is the top of a card's three layers; the body and the terrain
//! beneath it are drawn on the GPU. An optional mask surface receives the
//! parts that catch the light: red where the foil is, green where the ink
//! glows.
//!
//! The look follows OpenDAL's design system: the dark ink ramp, one accent
//! (here, the colour of the card's title), the solid bar, system type with
//! monospace for labels and figures.

mod flat;
mod layout;
mod surface;

pub use flat::{LEVELS, Land, Side, face};
pub use layout::{Env, Face, Part, Spot, back, front};
pub use surface::{Align, Family, Font, Rgba, Surface, palette};

use cards_geom::Terrain;
use cards_model::{Card, World};

/// The places a card's summits are named after: where they worked most, or
/// else the areas they worked in.
pub fn summits_of<'a>(world: &'a World, c: &'a Card) -> Vec<(&'a str, u32)> {
    if c.places.is_empty() {
        c.areas
            .iter()
            .filter_map(|&(a, n)| {
                world
                    .site
                    .areas
                    .get(usize::from(a))
                    .map(|f| (f.key.as_str(), n))
            })
            .collect()
    } else {
        c.places.iter().map(|(p, n)| (p.as_str(), *n)).collect()
    }
}

/// A card's land, wherever it is drawn.
pub fn terrain_of(world: &World, c: &Card) -> Terrain {
    Terrain::new(c.id.as_str(), &summits_of(world, c))
}
