//! Output gamut compression: a colour the target space can't show is pulled
//! in by reducing its Oklab chroma, keeping its lightness and hue.
//!
//! Clipping each channel instead flattens saturated colours (a deep blue sky
//! runs into one flat colour) and turns their hue. Oklab's lightness and hue
//! hold still under chroma changes, so the colour stays what it was, only
//! less vivid. The curve is the Academy's reference gamut compression
//! (ACES 1.3), applied to the ratio `x` of the colour's chroma to the most
//! chroma the target holds at that lightness and hue: nothing moves up to
//! [`KNEE`] of the boundary; from there a smooth curve brings everything up
//! to [`LIMIT`] times the boundary inside it, the steepness set by [`POWER`].
//! What the curve keeps apart stays apart (a gradient doesn't band); only
//! colours beyond the limit meet at the boundary.
//!
//! The GPU does the same steps (`gamut_compress` in `develop.wgsl`), with
//! the same number of bisection steps.
//!
//! [`VERSION`] goes into every edit's render hash, whatever its profile:
//! this step changes Matrix, Camera match and DCP renders as well as
//! Standard's.

use super::look::{self, LAB_TO_LMS, LMS_TO_LAB};
use super::mul3;

/// Bumped when this step's rendering changes: [`KNEE`], [`LIMIT`],
/// [`POWER`] or the method. Part of every edit's render hash (the hash
/// can't tell a raw from a finished image, so JPEG edits' hashes change
/// with it too, though the step never touches them). `tests/standard.rs`
/// snapshots the constants with it.
pub const VERSION: u32 = 1;

/// Relative chroma below which a colour is left alone.
pub const KNEE: f32 = 0.9;
/// Relative chroma that is brought to the boundary itself.
pub const LIMIT: f32 = 1.5;
/// How sharply the curve bends at the knee.
pub const POWER: f32 = 1.2;

/// How far a channel may be past the target's range and still count as inside.
const TOLERANCE: f32 = 1e-4;

/// The root is aimed this far inside the tolerance, so rounding can't leave
/// the result outside it.
const AIM: f32 = 1e-6;

/// The curve's scale, so that `x = LIMIT` lands on 1.
fn scale() -> f32 {
    let r = ((1.0 - KNEE) / (LIMIT - KNEE)).powf(-POWER) - 1.0;
    (LIMIT - KNEE) / r.powf(1.0 / POWER)
}

/// `rec` (linear Rec.2020) with its chroma compressed into `to_space`
/// (Rec.2020 → the target's linear RGB), and `x`: the chroma as a multiple
/// of the largest the target holds at its lightness and hue before
/// compression (above 1: it was outside). `lms` is
/// [`look::lms_matrices`]: Rec.2020 → Oklab's LMS, and back. Colours within
/// [`KNEE`] of the boundary come back untouched, with `x` at most `KNEE`.
pub fn compress(
    rec: [f32; 3],
    to_space: &[[f32; 3]; 3],
    lms: &([[f32; 3]; 3], [[f32; 3]; 3]),
) -> ([f32; 3], f32) {
    let l3 = mul3(&lms.0, rec).map(look::cbrt);
    let [l, a, b] = mul3(&LMS_TO_LAB, l3);
    let c = a.hypot(b);
    if c < 1e-6 || l <= 0.0 {
        return (rec, 0.0);
    }
    let (cos, sin) = (a / c, b / c);
    let upper = (l * l * l).max(1.0);
    let at = |cc: f32| {
        mul3(
            &lms.1,
            mul3(&LAB_TO_LMS, [l, cc * cos, cc * sin]).map(|v| v * v * v),
        )
    };
    // How far inside the chroma `cc` is: not negative where it is inside.
    let margin = |cc: f32| {
        let q = mul3(to_space, at(cc));
        (q[0].min(q[1]).min(q[2]) + TOLERANCE).min(upper + TOLERANCE - q[0].max(q[1]).max(q[2]))
    };
    if margin(c / KNEE) >= 0.0 {
        return (rec, KNEE);
    }
    // Bisection brackets the boundary to a 65536th of the chroma; the
    // margin is nearly linear over so short a step, so the root between
    // the two ends is the boundary to rounding, however a step came out
    // (the GPU's rounding differs).
    let (lo, hi) = look::bisect(c / KNEE, |cc| margin(cc) >= 0.0);
    let (m_lo, m_hi) = (margin(lo), margin(hi));
    let c_max = if m_lo >= 0.0 && m_hi < 0.0 {
        lo + (hi - lo) * ((m_lo - AIM) / (m_lo - m_hi)).max(0.0)
    } else {
        lo
    }
    .max(1e-6);
    let x = c / c_max;
    let d = (x - KNEE).max(0.0);
    // The curve's asymptote is a little past 1 (ACES leaves what is beyond
    // the limit outside); here nothing ends past the boundary.
    let squeezed = (KNEE + d / (1.0 + (d / scale()).powf(POWER)).powf(1.0 / POWER)).min(1.0);
    (at(squeezed * c_max), x)
}
