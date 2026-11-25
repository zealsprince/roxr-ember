//! What the music and the pointer say this step, as the simulation and the
//! draw read it. The wire reader fills it from rox's lines, and the main loop
//! hands one to each step.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    /// The lowest band, 0..1.
    pub low: f32,
    pub mid: f32,
    pub high: f32,
    pub level: f32,
    /// The highest onset or trigger since the last step, 0..1.
    pub pulse: f32,
    /// An aggregate signal's value, or seconds of music played.
    pub phase: f32,
    /// The playing position, in seconds.
    pub time: f32,
    /// Where the pointer is over the target, 0..1 from its top-left.
    pub pointer: Option<[f32; 2]>,
    pub pressed: bool,
}
