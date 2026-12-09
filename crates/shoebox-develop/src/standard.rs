//! Standard: Shoebox's own look, the same for every camera. Raw photos
//! (scene-referred sources) only; a finished image is never touched.
//!
//! Its tone is the display transform's curve made steeper by [`CONTRAST`]
//! (mid grey stays where it is); its colour is [`Colour`], an Oklab stage
//! of its own right after the colour matrix, before the person's colour
//! tools. Everything that tunes Standard lives here, and
//! [`STANDARD_VERSION`] goes into the render hash so a change re-renders
//! Standard photos.

use crate::cpu::look::{self, LAB_TO_LMS, LMS_TO_LAB};
use crate::cpu::{Referred, mul3};
use crate::edit::{Profile, Settings};

/// Bumped when Standard's rendering changes; part of the render hash while
/// the profile is Standard.
pub const STANDARD_VERSION: u32 = 1;

/// Standard's extra display-transform contrast, in the contrast slider's
/// units (the slope at grey scales by `2^(CONTRAST / 100)`).
///
/// Tuned on three cameras' raw + JPEG pairs (`examples/standard_probe.rs`):
/// 50, not the 35 it started at, which left the Z f's pairs without Active
/// D-Lighting (whose JPEGs are the camera's own contrast) 7% flatter than
/// their JPEGs; at 50 they are within 2%, and the cameras' median L span
/// ratios are 1.01–1.07.
pub const CONTRAST: f64 = 50.0;

/// Whether Standard applies: the profile is Standard and the source is a
/// scene-referred one (a raw).
pub fn active(s: &Settings, referred: Referred) -> bool {
    s.modules.input_colour.profile == Profile::Standard && referred == Referred::Scene
}

/// Chroma gain for muted colours.
pub const GAIN: f32 = 1.5;
/// Relative chroma c/L where the gain rolls off to none.
pub const ROLL: (f32, f32) = (0.15, 0.6);
/// Oklab L: the gain rises from black over this range.
pub const DARK: (f32, f32) = (0.0, 0.25);
/// Oklab L: the gain falls to none towards and past white.
pub const LIGHT: (f32, f32) = (0.9, 1.2);
/// Skin: hue centre, half-width (Oklab degrees), share of the gain kept.
/// Tuned: 0.45 (from 0.4) centres the cameras' skin chroma on their JPEGs'
/// and keeps skin's whole gain under the spec's 1.25
/// (`tests/standard.rs`), but only just: light skin reaches ×1.237 and dark
/// skin ×1.247. Any change to [`GAIN`], [`ROLL`] or the Oklab constants
/// must check that bound again.
pub const SKIN: (f32, f32, f32) = (50.0, 35.0, 0.45);
/// Sky: hue centre, half-width, turn towards blue (degrees). Tuned: no
/// turn. A turn brought both Nikons' skies towards their JPEGs but took the
/// Sony's away (at 5°: D3200 −4.1° → −1.7°, Z f −2.4° → −0.1°, NEX-3
/// +0.5° → +2.5°), and the spec turns skies only where the cameras agree.
/// The window stays so a later tune can turn them.
pub const SKY: (f32, f32, f32) = (235.0, 40.0, 0.0);

/// Standard's colour: muted colours gain chroma (less for skin), skies turn
/// by [`SKY`]'s turn (none as tuned), all in Oklab on scene-linear
/// Rec.2020. The GPU packs the tuned fields (gain to sky) into its uniforms
/// (`std0`–`std3`) and does exactly what [`Colour::apply`] does; for
/// `to_lms` and `from_lms` it uses the look's matrices (`p.lms*`,
/// `p.inv*`), the same `look::lms_matrices`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colour {
    pub gain: f32,
    pub roll: (f32, f32),
    pub dark: (f32, f32),
    pub light: (f32, f32),
    pub skin: (f32, f32, f32),
    pub sky: (f32, f32, f32),
    /// Linear Rec.2020 and Oklab's LMS, each way.
    pub to_lms: [[f32; 3]; 3],
    pub from_lms: [[f32; 3]; 3],
}

impl Colour {
    pub fn new() -> Self {
        let (to_lms, from_lms) = look::lms_matrices();
        Self {
            gain: GAIN,
            roll: ROLL,
            dark: DARK,
            light: LIGHT,
            skin: SKIN,
            sky: SKY,
            to_lms,
            from_lms,
        }
    }

    /// Linear Rec.2020 in, linear Rec.2020 out. Greys come back untouched;
    /// no channel ends below the lowest of 0 and the input's own.
    pub fn apply(&self, p: [f32; 3]) -> [f32; 3] {
        let ss = look::smoothstep;
        let lms = mul3(&self.to_lms, p).map(look::cbrt);
        let [l, a, b] = mul3(&LMS_TO_LAB, lms);
        let c = a.hypot(b);
        if c < 1e-7 || l <= 0.0 {
            return p;
        }
        let h = b.atan2(a).to_degrees().rem_euclid(360.0);
        let rel = c / l.max(1e-4);
        let coloured = ss(0.0, 0.08, rel);
        let window = |centre: f32, half: f32| {
            let d = (h - centre).abs();
            let d = d.min(360.0 - d);
            1.0 - ss(0.0, half, d)
        };
        let muted = 1.0 - ss(self.roll.0, self.roll.1, rel);
        let tonal = ss(self.dark.0, self.dark.1, l) * (1.0 - ss(self.light.0, self.light.1, l));
        let skinkeep = 1.0 - (1.0 - self.skin.2) * window(self.skin.0, self.skin.1);
        let c2 = c * (1.0 + (self.gain - 1.0) * muted * tonal * skinkeep);
        let h2 = (h + self.sky.2 * window(self.sky.0, self.sky.1) * coloured).to_radians();
        let (a2, b2) = (c2 * h2.cos(), c2 * h2.sin());
        let out = |k: f32| {
            let lab = [l, a + k * (a2 - a), b + k * (b2 - b)];
            let lms = mul3(&LAB_TO_LMS, lab).map(|v| v * v * v);
            mul3(&self.from_lms, lms)
        };
        let floor = p[0].min(p[1]).min(p[2]).min(0.0);
        look::hold(out, floor)
    }
}

impl Default for Colour {
    fn default() -> Self {
        Self::new()
    }
}
