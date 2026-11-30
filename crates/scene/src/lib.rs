//! What happens in the world, independent of how it is drawn.
//!
//! Every card is a body chasing a place in the current [`Layout`]; the
//! [`Director`] moves the camera, turns input into intent (orbit, pick,
//! focus, flip, unfold) and hands the renderer one [`Frame`] per tick. Units
//! are card widths: a card is 1 wide and 0.631 tall.

mod camera;
mod director;
mod layout;
mod pick;
mod spring;

pub use camera::Camera;
pub use director::{
    Action, Director, Frame, Hero, Mode, PointerKind, RIPPLE_FADE, RIPPLE_SPEED, RIPPLE_WIDTH,
    RIPPLES, Stage, ripple_wave,
};
pub use layout::{
    ARM_PULL, ARMS, CardInfo, DUST_FLOW, Label, LabelKind, Layout, PATTERN_SPEED, Placement,
    arm_phase, facing, galaxy_radius, galaxy_thickness,
};
pub use pick::{Ray, pick};
pub use spring::{Spring, damp, damp_vec3};

/// A card's height in card widths.
pub const CARD_ASPECT: f32 = 0.631;

/// One card as the renderer gets it each frame.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Instance {
    pub pos: [f32; 3],
    pub scale: f32,
    pub rot: [f32; 4],
    /// Hovered (0-1), matched by the search (0-1), dimmed (0-1), and how
    /// near the mouse it is (0-1), which swells it under the lens.
    pub state: [f32; 4],
}
