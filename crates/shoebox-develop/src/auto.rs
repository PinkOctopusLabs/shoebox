//! Auto (EDITING-SPEC, Auto mode): image statistics measured once when a
//! raw photo is prepared ([`measure`]), turned into ordinary settings
//! ([`settings`]) that show on the sliders and are stored as plain numbers,
//! so an improved Auto never changes an old edit.
//!
//! Exposure comes from the photo alone: its pixels, how bright the scene
//! was (EV100 from the recorded shutter, aperture and ISO) and the
//! photographer's exposure compensation. Never the camera's JPEG, never a
//! constant for one camera. Measured on the proxy's small copy as Auto's
//! render shows it: as-shot white balance, lens corrections on, Standard's
//! colour and curve.
//!
//! - **Key**: a centre-weighted (half weight at the edges), trimmed (5th to
//!   95th percentile) mean of log luminance; `key_ev` puts it at mid grey.
//!   Unlike a median it moves smoothly as a horizon sweeps the frame.
//! - **Highlights**: the brightest channel after the display transform's
//!   inset, against a clipping budget (its 99th and 99.9th percentiles
//!   shown at most [`CLIP_99`] and [`CLIP_999`]): `highlights_ev`.
//! - **Target**: the key at mid grey, a little brighter for very bright
//!   scenes (sunlit snow and sand) and darker for dim ones (night,
//!   candlelight), smoothly by the key's EV100; plus the photographer's
//!   compensation. Without EV100 (no aperture or exposure time, a scan) the
//!   key goes to mid grey, compensation still applied.
//! - **Soft cap**: past `highlights_ev`, half the excess is held back, at
//!   most [`MAX_HOLD`]; the rest is left to the curve's shoulder (and Smart
//!   Lighting). It only ever lowers exposure.
//! - **Never lifted past the highlights**: a positive exposure (an
//!   underexposed frame brought up, or positive compensation) stops at
//!   `highlights_ev` (at 0 when that's negative), so Auto never brightens
//!   a frame into clipping it didn't have.
//!
//! The constants started (2026-12-09) as values that bring the synthetic
//! scenes of `tests/auto.rs` out right, and were then tuned on three
//! cameras' raw + JPEG pairs with the yardstick
//! (`examples/standard_probe.rs`); each says what the tune did.
//!
//! The rest of Auto:
//! - Noise reduction by ISO; light capture sharpening (raw files are soft
//!   until sharpened, as every raw editor's defaults reflect). From an ISO
//!   the person chooses, AI denoise instead, with only a little of the
//!   classic luminance noise reduction.
//! - Dehaze only when the photo measures hazy.
//! - Lens corrections on when there's a profile.
//! - The input colour is left as the person has it.

use serde::{Deserialize, Serialize};

use crate::cpu::{self, Demosaiced, Frame, Options, look::smoothstep};
use crate::edit::{Profile, Settings};
use shoebox_decode::raw::RawImage;

/// The clipping budget: the brightest channel's 99th percentile may be
/// shown at most this (2.2-encoded display value; Standard's curve gives
/// it 3.5 stops above mid grey)...
///
/// Start value: 0.99, not the 0.96 first planned. On Standard's tuned curve
/// 0.96 is 2.6 stops above grey, and a 2% window four stops up holds a
/// daylight scene about 0.75 stops dark, which the anti-goals forbid; at
/// 0.99 the same window holds it about 0.3 (`tests/auto.rs`). (The choice
/// was made on the first curve, CONTRAST 35: 2.7 stops, 0.6 and 0.25.)
/// Kept by the tune on real pairs: Auto already clips less than the
/// cameras' JPEGs, and a larger budget would buy brightness only with more
/// clipping.
pub const CLIP_99: f32 = 0.99;
/// ...and its 99.9th percentile at most this (Standard's curve: 4.1 stops
/// above grey, about where it reaches white). Start value: 0.995, with
/// [`CLIP_99`] moved.
pub const CLIP_999: f32 = 0.995;
/// The brightness bias: up to this many stops brighter for very bright
/// scenes, ramped in smoothly between these EV100s of the key (sunlit
/// snow and sand are 15–16)...
///
/// Tuned on three cameras' raw + JPEG pairs (`examples/standard_probe.rs`):
/// the ramp starts at 14 (from 14.5), where bright beach and snow scenes
/// begin; earlier starts helped the Sony's beaches but took the Z f's
/// pairs without Active D-Lighting further from their JPEGs.
pub const BRIGHT: f32 = 1.0;
pub const BRIGHT_FROM: f32 = 14.0;
pub const BRIGHT_AT: f32 = 17.0;
/// ...and up to this many darker for dim ones, fully at `DIM_AT` (a
/// street at night) and none from `DIM_FROM` (open shade, an overcast
/// evening). Tuned: 11 (from 7); lit interiors (7–9) now render a little
/// under mid grey, as the cameras' JPEGs show them.
pub const DIM: f32 = 1.0;
pub const DIM_AT: f32 = 2.0;
pub const DIM_FROM: f32 = 11.0;
/// How much less negative compensation counts where the scene is dim
/// (0: at full weight everywhere). Tuned: 0.25 (from 0); the pairs with
/// compensation came nearer their JPEGs (52.7% → 60.2% within ±0.5 EV):
/// at night the camera's meter already renders dark, so dialled-in
/// negative compensation darkens less than its value.
pub const EC_EASE_WHEN_DIM: f32 = 0.25;
/// The soft cap holds exposure back by at most this many stops.
pub const MAX_HOLD: f32 = 1.5;
/// A pixel is dark as shown below this display value (2.2-encoded, about
/// L* 17; 1.8 stops under mid grey through Standard's curve).
pub const DARK_SHOWN: f32 = 0.18;
/// Pixels below this (of raw white, balanced camera values before the
/// colour matrix; 12 stops down, about nine under mid grey) are noise or
/// black, not shadow: they never count as dark, so a black frame gives
/// Smart Lighting nothing to lift.
pub const NOISE_FLOOR: f32 = 1.0 / 4096.0;
/// Smart Lighting's strength at most. Tuned: 25 (from 40). At 40 the
/// Nikons' photos that got it strongly came out 3–7% flatter (L span) than
/// their JPEGs, Active D-Lighting ones included; at 25, 0–4%, and they
/// still clip less than the JPEGs.
pub const SL_MAX: f32 = 25.0;
/// Dehaze starts at this haze measure (`Stats::haze`), rising 1 a
/// hundredth to at most 30. Tuned: 0.7 (from 0.25). On the tuning set no
/// photo was hazy: the measure reaches 0.29–0.53 on clear blue skies with
/// white cloud and up to 0.69 on pale water and thin cloud, where Dehaze
/// darkened and turned skies deep blue; synthetic fog measures 0.77.
pub const HAZE_FROM: f64 = 0.7;
/// Log luminance's floor (so a black frame stays finite).
const FLOOR_EV: i32 = -14;

/// How the photo was taken, from its EXIF (`Default`: nothing known).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shot {
    /// How bright the scene was, as the exposure recorded it: EV100 =
    /// log2(N²/t) − log2(ISO/100). None without a usable aperture,
    /// exposure time or ISO.
    pub ev100: Option<f32>,
    /// The photographer's exposure compensation (ExposureBiasValue, EV;
    /// 0 when missing).
    pub compensation: f32,
}

/// What Auto measured of a photo (at its as-shot white balance, exposure 0,
/// lens corrections on, through Standard), and the exposure it chose.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    /// Auto's exposure (before clamping and rounding): the target less the
    /// soft cap's hold, a positive one no higher than `highlights_ev`.
    pub exposure_ev: f32,
    /// Smart Lighting's strength, 0–[`SL_MAX`].
    pub smart_lighting: f32,
    /// How hazy (0–1): the median of the darkest channel against the
    /// 99.5th percentile of luminance.
    pub haze: f32,
    /// The exposure that puts the key at mid grey.
    pub key_ev: f32,
    /// Where the clipping budget is reached.
    pub highlights_ev: f32,
    /// `key_ev`, the brightness bias and the compensation.
    pub target_ev: f32,
    /// The key's brightness, EV100 (`ev100 − key_ev`), when the shot's
    /// EV100 is known.
    pub scene_ev100: Option<f32>,
    /// The centre-weighted share of the frame shown dark (below [`DARK_SHOWN`]).
    pub dark_share: f32,
}

pub(crate) fn luma(p: [f32; 3], w: [f32; 3]) -> f32 {
    p[0] * w[0] + p[1] * w[1] + p[2] * w[2]
}

/// The exposure (stops, in `lo..hi`) at which `f(ev)` reaches `target`,
/// `f` increasing.
pub(crate) fn solve(f: impl Fn(f32) -> f32, target: f32, lo: f32, hi: f32) -> f32 {
    let (mut lo, mut hi) = (lo, hi);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if f(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

/// The source's small copy as `f` shows it, before the display transform
/// (scene-linear Rec.2020, through the colour matrix and Standard's
/// colour), and each pixel's position in the frame, `-1…1` across.
/// Through the lens grid when `f` has one, its fill zoom keeping the frame
/// inside.
pub(crate) fn scene_values(f: &Frame, src: &Demosaiced) -> Vec<([f32; 3], [f32; 2])> {
    let small = cpu::maps::small(&src.rgb);
    let (sw, sh) = (small.width, small.height);
    let (cx, cy) = ((sw as f32 - 1.0) / 2.0, (sh as f32 - 1.0) / 2.0);
    let (hx, hy) = ((sw as f32 / 2.0).max(0.5), (sh as f32 / 2.0).max(0.5));
    (0..sh)
        .flat_map(|y| (0..sw).map(move |x| (x, y)))
        .map(|(x, y)| {
            let p = match f.lens.as_deref() {
                Some(g) => {
                    let (sx, sy) = (cx + (x as f32 - cx) / g.zoom, cy + (y as f32 - cy) / g.zoom);
                    cpu::lens_sample(&small, Some(g), sx, sy).0
                }
                None => small.px(x, y),
            };
            let at = [(x as f32 - cx) / hx, (y as f32 - cy) / hy];
            (cpu::scene_colour(&f.display, &f.colour, p), at)
        })
        .collect()
}

/// The value at quantile `q` of sorted `v` (not empty).
fn quantile(v: &[f32], q: f32) -> f32 {
    v[((v.len() - 1) as f32 * q) as usize]
}

/// Measure a raw photo: its statistics and Auto's exposure for it.
pub fn measure(raw: &RawImage, src: &Demosaiced, shot: &Shot) -> Stats {
    // As Auto renders it: lens corrections on (as Auto turns them on where
    // there's a profile: their vignetting brightens the corners), and
    // Standard's colour and curve (named, not left to the default).
    let mut s = Settings::default();
    s.modules.lens.enabled = true;
    s.modules.input_colour.profile = Profile::Standard;
    let f = cpu::frame(raw, src, &s, &Options::default());
    let px = scene_values(&f, src);
    if px.is_empty() {
        return Stats {
            exposure_ev: 0.0,
            smart_lighting: 0.0,
            haze: 0.0,
            key_ev: 0.0,
            highlights_ev: 0.0,
            target_ev: 0.0,
            scene_ev100: None,
            dark_share: 0.0,
        };
    }
    let floor = 2f32.powi(FLOOR_EV);
    // The key: log luminance, trimmed to its 5th–95th percentiles, its
    // mean weighted towards the centre (half at the edges' midpoints and
    // beyond).
    let logs: Vec<f32> = px
        .iter()
        .map(|(p, _)| luma(*p, f.look.luma).max(floor).log2())
        .collect();
    let mut sorted = logs.clone();
    sorted.sort_by(f32::total_cmp);
    let (lo, hi) = (quantile(&sorted, 0.05), quantile(&sorted, 0.95));
    let (mut sum, mut total) = (0.0f64, 0.0f64);
    for (l, (_, [dx, dy])) in logs.iter().zip(&px) {
        if (lo..=hi).contains(l) {
            let w = 1.0 - 0.5 * (dx * dx + dy * dy).min(1.0);
            sum += f64::from(w * l);
            total += f64::from(w);
        }
    }
    let k = if total > 0.0 {
        (sum / total) as f32
    } else {
        quantile(&sorted, 0.5)
    };
    let key_ev = cpu::MID_GREY.log2() - k;
    // The highlights: the brightest channel as the curve sees it (after
    // the inset), against the clipping budget.
    let mut m: Vec<f32> = px
        .iter()
        .map(|(p, _)| {
            let v = cpu::mul3(&f.display.inset, *p);
            let m = v[0].max(v[1]).max(v[2]);
            if m.is_finite() { m } else { 0.0 }
        })
        .collect();
    m.sort_by(f32::total_cmp);
    let (m99, m999) = (quantile(&m, 0.99), quantile(&m, 0.999));
    let curve = f.display.curve;
    let reach = |m: f32, clip: f32| solve(|ev| curve.apply(m * 2f32.powf(ev)), clip, -8.0, 8.0);
    let highlights_ev = if m99 > 0.0 {
        reach(m99, CLIP_99).min(reach(m999, CLIP_999))
    } else {
        8.0
    };
    // The target: how bright the scene was moves the key off mid grey;
    // the photographer's compensation is kept.
    let scene_ev100 = shot
        .ev100
        .filter(|e| e.is_finite())
        .map(|e| e - key_ev)
        .filter(|e| e.is_finite());
    let (bias, dim) = scene_ev100.map_or((0.0, 0.0), |k100| {
        let dim = 1.0 - smoothstep(DIM_AT, DIM_FROM, k100);
        (
            BRIGHT * smoothstep(BRIGHT_FROM, BRIGHT_AT, k100) - DIM * dim,
            dim,
        )
    });
    let ec = if shot.compensation.is_finite() {
        shot.compensation
    } else {
        0.0
    };
    let weight = if ec < 0.0 {
        1.0 - EC_EASE_WHEN_DIM * dim
    } else {
        1.0
    };
    let target_ev = key_ev + bias + weight * ec;
    // The soft cap: half the excess over the highlights, at most MAX_HOLD.
    let hold = (0.5 * (target_ev - highlights_ev).max(0.0)).min(MAX_HOLD);
    let exposure_ev = target_ev - hold;
    // Never lifted past the highlights (compensation included): a positive
    // exposure stops at `highlights_ev`, or at 0 when that's below 0, so it
    // stays continuous through 0.
    let exposure_ev = if exposure_ev > 0.0 {
        exposure_ev.min(highlights_ev.max(0.0))
    } else {
        exposure_ev
    };
    // Smart Lighting, from two signals: how far exposure ended below the
    // target, `max(0, target − exposure)` after the soft cap and the lift
    // cap (a backlit scene: bright sky, dark foreground; or an
    // underexposed frame its highlights keep down), and the share of the
    // frame shown dark. The second counts for less in a dim scene (night
    // is meant to be dark) and with negative compensation (the
    // photographer chose dark).
    let (mut dark_w, mut all_w) = (0.0f64, 0.0f64);
    let gain = 2f32.powf(exposure_ev);
    // The floor in scene units: raw white's luminance through the colour
    // matrix, times NOISE_FLOOR.
    let floor_scene = NOISE_FLOOR * luma(cpu::mul3(&f.colour, [1.0; 3]), f.look.luma);
    for (p, [dx, dy]) in &px {
        let w = f64::from(1.0 - 0.5 * (dx * dx + dy * dy).min(1.0));
        all_w += w;
        let y = luma(*p, f.look.luma).max(0.0);
        if y > floor_scene && curve.apply(y * gain) < DARK_SHOWN {
            dark_w += w;
        }
    }
    let dark_share = if all_w > 0.0 {
        (dark_w / all_w) as f32
    } else {
        0.0
    };
    // No highlights above the noise (a black frame) hold nothing back.
    let held = (target_ev - exposure_ev).max(0.0);
    let hold_signal = if m99 > floor_scene { held } else { 0.0 };
    let down = smoothstep(0.0, 1.5, -ec);
    let smart_lighting = SL_MAX
        * smoothstep(0.25, 1.25, hold_signal)
            .max(smoothstep(0.2, 0.5, dark_share) * (1.0 - dim) * (1.0 - down));
    // Haze lifts the darkest channel everywhere: its median against the
    // highlights. (Clear scenes have dark shadows somewhere in every colour;
    // a night scene's darkest channel is near black beside its lights.)
    let mut dark: Vec<f32> = px
        .iter()
        .map(|(p, _)| p[0].min(p[1]).min(p[2]).max(0.0))
        .collect();
    dark.sort_by(f32::total_cmp);
    let p995 = 2f32.powf(quantile(&sorted, 0.995));
    let haze = (quantile(&dark, 0.5) / p995).clamp(0.0, 1.0);
    let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
    Stats {
        exposure_ev: finite(exposure_ev),
        smart_lighting: finite(smart_lighting),
        haze: finite(haze),
        key_ev: finite(key_ev),
        highlights_ev: finite(highlights_ev),
        target_ev: finite(target_ev),
        scene_ev100,
        dark_share: finite(dark_share),
    }
}

/// Most classic luminance noise reduction Auto leaves under AI denoise.
const LUMINANCE_UNDER_AI: f64 = 10.0;

/// `base` with Auto's settings: exposure, noise reduction, sharpening,
/// dehaze, Smart Lighting and (with `lens`) lens corrections. `ai_from`:
/// AI denoise for photos of at least this ISO (raw photos only: callers
/// pass None for others; an unknown ISO never qualifies). The input colour
/// is left as it is.
pub fn settings(
    base: &Settings,
    s: &Stats,
    iso: Option<u32>,
    lens: bool,
    ai_from: Option<u32>,
) -> Settings {
    let mut out = base.clone();
    let finite = |v: f32| if v.is_finite() { f64::from(v) } else { 0.0 };
    let ai = matches!((iso, ai_from), (Some(iso), Some(from)) if iso >= from);
    out.modules.exposure.ev = round(finite(s.exposure_ev).clamp(-3.0, 3.0), 0.05);
    let iso = f64::from(iso.unwrap_or(100).max(50));
    let stops = (iso / 400.0).log2();
    out.modules.noise_reduction.luminance = round((10.0 * stops).clamp(0.0, 60.0), 1.0);
    out.modules.noise_reduction.chroma =
        round((20.0 + 6.0 * (iso / 100.0).log2()).clamp(20.0, 50.0), 1.0);
    if ai {
        // The model does the work; the classic tier only tidies up.
        out.modules.denoise_ai.enabled = true;
        out.modules.denoise_ai.strength = 100.0;
        let l = &mut out.modules.noise_reduction.luminance;
        *l = l.min(LUMINANCE_UNDER_AI);
    }
    out.modules.sharpening.amount = 30.0;
    out.modules.sharpening.masking = 20.0;
    out.modules.dehaze.amount = round(((finite(s.haze) - HAZE_FROM) * 100.0).clamp(0.0, 30.0), 1.0);
    out.modules.smart_lighting.strength = round(finite(s.smart_lighting), 1.0);
    out.modules.lens.enabled = lens;
    out
}

fn round(v: f64, step: f64) -> f64 {
    (v / step).round() * step
}
