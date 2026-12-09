//! Standard: Shoebox's own look, the same for every camera. Raw photos
//! (scene-referred sources) only; a finished image is never touched.
//!
//! Its tone is the display transform's curve made steeper by [`CONTRAST`]
//! (mid grey stays where it is); its colour is added by later stages.
//! Everything that tunes Standard lives here, and [`STANDARD_VERSION`] goes
//! into the render hash so a change re-renders Standard photos.

use crate::cpu::Referred;
use crate::edit::{Profile, Settings};

/// Bumped when Standard's rendering changes; part of the render hash while
/// the profile is Standard.
pub const STANDARD_VERSION: u32 = 1;

/// Standard's extra display-transform contrast, in the contrast slider's
/// units (the slope at grey scales by `2^(CONTRAST / 100)`).
pub const CONTRAST: f64 = 35.0;

/// Whether Standard applies: the profile is Standard and the source is a
/// scene-referred one (a raw).
pub fn active(s: &Settings, referred: Referred) -> bool {
    s.modules.input_colour.profile == Profile::Standard && referred == Referred::Scene
}
