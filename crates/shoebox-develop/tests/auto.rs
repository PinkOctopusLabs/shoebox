//! Auto: its exposure on synthetic scene-linear scenes whose correct
//! exposure is known (written in multiples of the camera value that shows
//! as mid grey at exposure 0, so `BASELINE_EV` is accounted for), and its
//! settings from the statistics.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::OnceLock;

use shoebox_decode::raw::RawImage;
use shoebox_develop::auto::{SL_MAX, Shot, Stats, measure, settings};
use shoebox_develop::colour;
use shoebox_develop::cpu::{self, Demosaiced, MID_GREY, Options, Referred, Rgb};
use shoebox_develop::edit::{Profile, Settings};
use shoebox_fixtures::Dng;

const RGGB: [[u8; 2]; 2] = [[0, 1], [1, 2]];
/// The scenes' size (4:3, as the grey card, so a lens grid fits it).
const W: usize = 200;
const H: usize = 150;

/// `tests/cpu.rs`'s grey card: a DNG with Z f-like matrices and balance.
fn grey_card(level: f32) -> RawImage {
    let dng = Dng::new(64, 48);
    let n = dng.neutral;
    let range = f32::from(dng.white - dng.black);
    let bytes = dng.write(|x, y| {
        let c = usize::from(RGGB[(y % 2) as usize][(x % 2) as usize]);
        dng.black + (n[c] * level * range) as u16
    });
    shoebox_decode::raw::decode(&bytes).unwrap()
}

/// The camera the scenes are shot with: the grey card's matrices and
/// as-shot balance, and its colour matrix at exposure 0 (camera values
/// balanced at as shot → scene-linear Rec.2020, `BASELINE_EV` included).
struct Camera {
    raw: RawImage,
    as_shot: [f32; 3],
    colour: [[f32; 3]; 3],
    from_rec: [[f32; 3]; 3],
    luma: [f32; 3],
}

fn camera() -> &'static Camera {
    static C: OnceLock<Camera> = OnceLock::new();
    C.get_or_init(|| {
        let raw = grey_card(0.2);
        let as_shot = cpu::demosaic(&raw, &Default::default(), None).as_shot;
        let probe = Demosaiced::new(Rgb::new(4, 3), as_shot, Referred::Scene);
        let f = cpu::frame(&raw, &probe, &Settings::default(), &Options::default());
        let from_rec = colour::inv(&f.colour.map(|r| r.map(f64::from)))
            .unwrap()
            .map(|r| r.map(|v| v as f32));
        Camera {
            raw,
            as_shot,
            colour: f.colour,
            from_rec,
            luma: f.look.luma,
        }
    })
}

fn luma(p: [f32; 3], w: [f32; 3]) -> f32 {
    p[0] * w[0] + p[1] * w[1] + p[2] * w[2]
}

/// The balanced camera value (every channel) whose luminance at exposure 0
/// is `MID_GREY`.
fn grey() -> f32 {
    let c = camera();
    MID_GREY / luma(cpu::mul3(&c.colour, [1.0; 3]), c.luma)
}

/// A colour (linear Rec.2020, any scale) at `times` mid grey's luminance,
/// as the camera's balanced values.
fn paint(rec: [f32; 3], times: f32) -> [f32; 3] {
    let c = camera();
    let k = times * MID_GREY / luma(rec, c.luma);
    cpu::mul3(&c.from_rec, rec.map(|v| v * k))
}

const NEUTRAL: [f32; 3] = [1.0, 1.0, 1.0];
/// A clear mid-blue sky and sunlit foliage (linear Rec.2020).
const SKY: [f32; 3] = [0.28, 0.4, 1.0];
const FOLIAGE: [f32; 3] = [0.69, 1.0, 0.34];

/// A scene: `f(x, y)` gives the source's balanced camera values.
fn scene(w: usize, h: usize, f: impl Fn(usize, usize) -> [f32; 3]) -> (RawImage, Demosaiced) {
    let c = camera();
    let mut img = Rgb::new(w, h);
    for y in 0..h {
        for x in 0..w {
            img.data[(y * w + x) * 3..][..3].copy_from_slice(&f(x, y));
        }
    }
    (
        c.raw.clone(),
        Demosaiced::new(img, c.as_shot, Referred::Scene),
    )
}

/// Texture: a deterministic hash of the position, −1…1.
fn grain(x: usize, y: usize) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    v ^= v >> 15;
    v = v.wrapping_mul(0x2C1B_3C6D);
    v ^= v >> 12;
    (v & 0xFFFF) as f32 / 32767.5 - 1.0
}

/// `stops` of texture, ±.
fn textured(p: [f32; 3], stops: f32, x: usize, y: usize) -> [f32; 3] {
    let k = 2f32.powf(stops * grain(x, y));
    p.map(|v| v * k)
}

/// The failure case: a clear blue sky (1.4× grey) over foliage (0.6×
/// grey), `share` of the frame sky, nothing near white; `gain` scales it,
/// and `patch` adds a neutral block (`(share of the frame, times grey)`)
/// in the sky.
fn sky_scene(share: f32, gain: f32, patch: Option<(f32, f32)>) -> (RawImage, Demosaiced) {
    let (sky, leaves) = (paint(SKY, 1.4 * gain), paint(FOLIAGE, 0.6 * gain));
    let line = (share * H as f32).round() as usize;
    // The patch: a block in the sky, 20 rows high.
    let patch = patch.map(|(area, times)| {
        let cols = (area * (W * H) as f32 / 20.0).round() as usize;
        (cols, paint(NEUTRAL, times * gain))
    });
    scene(W, H, |x, y| {
        if let Some((cols, v)) = patch
            && (5..25).contains(&y)
            && (20..20 + cols).contains(&x)
        {
            return v;
        }
        textured(if y < line { sky } else { leaves }, 0.25, x, y)
    })
}

/// Night: 99.6% of the frame at 0.5× grey, 0.4% lights at 16× grey.
fn night_scene() -> (RawImage, Demosaiced) {
    let (dark, light) = (paint(NEUTRAL, 0.5), paint(NEUTRAL, 16.0));
    // Four lights of 5×6 pixels: 120 of 30,000.
    let lights = [(30, 40), (80, 60), (140, 30), (170, 100)];
    scene(W, H, |x, y| {
        let lit = lights
            .iter()
            .any(|&(lx, ly)| (lx..lx + 5).contains(&x) && (ly..ly + 6).contains(&y));
        if lit {
            light
        } else {
            textured(dark, 0.25, x, y)
        }
    })
}

fn sky_shot() -> Shot {
    Shot {
        ev100: Some(14.0),
        compensation: 0.0,
    }
}

fn night_shot() -> Shot {
    Shot {
        ev100: Some(2.0),
        compensation: 0.0,
    }
}

fn auto(sc: &(RawImage, Demosaiced), shot: Shot) -> Stats {
    let s = measure(&sc.0, &sc.1, &shot);
    eprintln!(
        "key {:+.3} highlights {:+.3} target {:+.3} exposure {:+.3} scene EV100 {:?} haze {:.3} dark {:.3} smart {:.1}",
        s.key_ev,
        s.highlights_ev,
        s.target_ev,
        s.exposure_ev,
        s.scene_ev100,
        s.haze,
        s.dark_share,
        s.smart_lighting
    );
    s
}

#[test]
fn the_failure_case_sky_over_foliage() {
    let s = auto(&sky_scene(0.5, 1.0, None), sky_shot());
    assert!(s.exposure_ev.abs() <= 0.3, "{s:?}");
}

#[test]
fn a_little_white_cloud_doesnt_hold_daylight_dark() {
    // 2% white cloud, 2.8 stops above grey.
    let s = auto(
        &sky_scene(0.5, 1.0, Some((0.02, 2f32.powf(2.8)))),
        sky_shot(),
    );
    assert!(s.exposure_ev.abs() <= 0.3, "cloud: {s:?}");
    // A 2% window, four stops above.
    let s = auto(&sky_scene(0.5, 1.0, Some((0.02, 16.0))), sky_shot());
    assert!(s.exposure_ev >= -0.3, "window: {s:?}");
}

/// The stop numbers `auto.rs`'s docs give for the clipping budget and the
/// dark threshold, on Standard's curve as tuned.
#[test]
fn the_budget_sits_where_its_docs_say() {
    let curve = shoebox_develop::cpu::Curve::new(
        &shoebox_develop::edit::DisplayTransform::default(),
        shoebox_develop::standard::CONTRAST,
    );
    // Stops above mid grey at which the curve shows `v` (it only rises).
    let at = |v: f32| {
        let (mut lo, mut hi) = (-12.0f32, 8.0f32);
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if curve.apply(0.18 * 2f32.powf(mid)) < v {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    };
    use shoebox_develop::auto::{CLIP_99, CLIP_999, DARK_SHOWN};
    for (v, stops) in [
        (CLIP_99, 3.5),
        (CLIP_999, 4.1),
        (DARK_SHOWN, -1.8),
        (0.96, 2.6),
    ] {
        let got = at(v);
        println!("{v} shown at {got:+.3} stops");
        assert!(
            (got - stops).abs() <= 0.05,
            "{v}: {got} stops, docs say {stops}"
        );
    }
}

#[test]
fn two_stops_under_comes_up_two() {
    let s = auto(
        &sky_scene(0.5, 0.25, None),
        Shot {
            ev100: Some(16.0),
            compensation: 0.0,
        },
    );
    assert!((s.exposure_ev - 2.0).abs() <= 0.3, "{s:?}");
}

#[test]
fn snow_stays_white() {
    // Sunlit snow the camera metered to grey: in the raw at 1× grey.
    let snow = paint([0.95, 1.0, 1.1], 1.0);
    let s = auto(
        &scene(W, H, |x, y| textured(snow, 0.3, x, y)),
        Shot {
            ev100: Some(17.0),
            compensation: 0.0,
        },
    );
    assert!(s.exposure_ev >= 0.6, "{s:?}");
}

#[test]
fn night_stays_dark() {
    let s = auto(&night_scene(), night_shot());
    assert!(s.exposure_ev <= s.key_ev - 0.7, "{s:?}");
}

#[test]
fn a_low_key_interior_stays_dark() {
    // Lamplit wood and shadow, a stop under grey with two stops of spread
    // either way of it and nothing bright.
    let room = paint([1.0, 0.95, 0.85], 0.5);
    let s = auto(
        &scene(W, H, |x, y| textured(room, 1.0, x, y)),
        Shot {
            ev100: Some(5.0),
            compensation: 0.0,
        },
    );
    assert!(s.exposure_ev <= s.key_ev - 0.2, "{s:?}");
}

#[test]
fn an_underexposed_frame_never_lifts_past_its_highlights() {
    // The sky two stops under with a 2% window at 4× grey in the raw: the
    // key wants +2.1, the window allows +1.5.
    let s = auto(
        &sky_scene(0.5, 0.25, Some((0.02, 16.0))),
        Shot {
            ev100: Some(16.0),
            compensation: 0.0,
        },
    );
    assert!(
        s.exposure_ev > 0.0 && s.exposure_ev <= s.highlights_ev + 1e-3,
        "{s:?}"
    );
}

/// Backlit: 40% sky `times` grey over a foreground two stops under.
fn backlit(times: f32) -> Stats {
    backlit_shot(times, 0.0)
}

fn backlit_shot(times: f32, compensation: f32) -> Stats {
    let (sky, ground) = (paint([0.9, 0.95, 1.0], times), paint(FOLIAGE, 0.25));
    let line = (0.4 * H as f32) as usize;
    auto(
        &scene(W, H, |x, y| {
            if y < line {
                sky
            } else {
                textured(ground, 0.5, x, y)
            }
        }),
        Shot {
            ev100: Some(13.0),
            compensation,
        },
    )
}

#[test]
fn a_blown_sky_holds_back_at_most_a_stop_and_a_half() {
    // Five stops over (past Standard's white, four up): held back some.
    let s = backlit(32.0);
    let held = s.target_ev - s.exposure_ev;
    assert!(held > 0.0 && held <= 1.5, "held {held}: {s:?}");
    // Ten stops over, more than three past the highlights: a stop and a
    // half, no more.
    let s = backlit(1024.0);
    let held = s.target_ev - s.exposure_ev;
    assert!(
        s.target_ev - s.highlights_ev > 3.0 && (held - 1.5).abs() <= 0.05,
        "held {held}: {s:?}"
    );
}

#[test]
fn smart_lighting_stays_off_for_an_ordinary_sky() {
    let s = auto(&sky_scene(0.5, 1.0, None), sky_shot());
    assert!(s.smart_lighting <= 10.0, "{s:?}");
}

#[test]
fn smart_lighting_lifts_a_backlit_scene() {
    let s = backlit(32.0);
    assert!(s.smart_lighting >= 0.75 * SL_MAX, "{s:?}");
    // Held back by a stop and a half: the full amount.
    let s = backlit(1024.0);
    assert!(s.smart_lighting >= 0.975 * SL_MAX, "{s:?}");
}

#[test]
fn smart_lighting_leaves_night_alone() {
    let s = auto(&night_scene(), night_shot());
    assert!(s.smart_lighting == 0.0, "{s:?}");
    let s = auto(
        &night_scene(),
        Shot {
            ev100: Some(2.0),
            compensation: -3.0,
        },
    );
    assert!(s.smart_lighting == 0.0, "{s:?}");
}

#[test]
fn smart_lighting_rises_with_deep_shadow_in_daylight() {
    // Half the frame in deep shadow (0.06× grey), half in sun, nothing
    // bright; a daylight exposure.
    let s = auto(
        &shadow_scene(),
        Shot {
            ev100: Some(13.0),
            compensation: 0.0,
        },
    );
    // The highlight cap is not what lifts it.
    assert!(s.target_ev - s.highlights_ev < 0.5, "held: {s:?}");
    assert!(s.dark_share > 0.3, "{s:?}");
    assert!(s.smart_lighting >= 0.5 * SL_MAX, "{s:?}");
}

/// Half the frame in deep shadow (0.06x grey), half in sun.
fn shadow_scene() -> (RawImage, Demosaiced) {
    let (shade, sun) = (paint(FOLIAGE, 0.06), paint(SKY, 1.0));
    scene(W, H, |x, y| {
        textured(if y < H / 2 { shade } else { sun }, 0.25, x, y)
    })
}

#[test]
fn smart_lighting_dims_with_the_scene() {
    // The same shadows in a dim scene (EV100 3): the dark is meant.
    let s = auto(
        &shadow_scene(),
        Shot {
            ev100: Some(3.0),
            compensation: 0.0,
        },
    );
    assert!(s.dark_share > 0.3 && s.smart_lighting <= 5.0, "{s:?}");
}

#[test]
fn smart_lighting_yields_to_negative_compensation() {
    // Bright daylight, shadows, and the photographer asked for -3.
    let s = auto(
        &shadow_scene(),
        Shot {
            ev100: Some(13.0),
            compensation: -3.0,
        },
    );
    assert!(s.dark_share > 0.3 && s.smart_lighting <= 5.0, "{s:?}");
}

#[test]
fn smart_lighting_from_the_hold_alone() {
    // A thin strip of sky 13 stops over (held back a stop and a half)
    // over a bright foreground (a bright scene, so the key goes up) that is
    // not dark as shown: only the hold fires.
    let (sky, ground) = (paint([0.9, 0.95, 1.0], 8192.0), paint(FOLIAGE, 64.0));
    let line = (0.06 * H as f32) as usize;
    let s = auto(
        &scene(W, H, |x, y| {
            if y < line {
                sky
            } else {
                textured(ground, 0.5, x, y)
            }
        }),
        Shot {
            ev100: Some(13.0),
            compensation: 0.0,
        },
    );
    assert!(s.target_ev - s.exposure_ev >= 1.25, "held: {s:?}");
    assert!(s.dark_share < 0.2, "{s:?}");
    assert!(s.smart_lighting >= 0.75 * SL_MAX, "{s:?}");
}

/// Smart Lighting follows how far exposure really ended below the target
/// (spec: `max(0, target − exposure)`), not only the soft cap's half of the
/// excess: here the lift cap holds an underexposed frame at its highlights,
/// twice what the soft cap alone would.
#[test]
fn smart_lighting_follows_the_real_hold_back() {
    // An even grey two stops under (the key wants +2) with a 2% light at
    // 26× grey (6.5× in the raw): the highlights allow only about +0.8.
    let (room, light) = (paint(NEUTRAL, 0.25), paint(NEUTRAL, 26.0 * 0.25));
    let cols = (0.02 * (W * H) as f32 / 20.0).round() as usize;
    let s = auto(
        &scene(W, H, |x, y| {
            if (5..25).contains(&y) && (20..20 + cols).contains(&x) {
                light
            } else {
                textured(room, 0.25, x, y)
            }
        }),
        Shot {
            ev100: Some(15.0),
            compensation: 0.0,
        },
    );
    let soft = 0.5 * (s.target_ev - s.highlights_ev);
    let held = s.target_ev - s.exposure_ev;
    // The lift cap holds it at the highlights: the soft cap's share is
    // small, the real hold-back over a stop.
    assert!(
        s.exposure_ev > 0.0 && (s.exposure_ev - s.highlights_ev).abs() <= 1e-3,
        "{s:?}"
    );
    assert!(
        soft <= 0.75 && held >= 1.0,
        "soft {soft} held {held}: {s:?}"
    );
    // Nothing is shown dark: only the hold-back can lift it.
    assert!(s.dark_share < 0.2, "{s:?}");
    assert!(s.smart_lighting >= 0.9 * SL_MAX, "{s:?}");
}

#[test]
fn smart_lighting_ignores_a_black_frame() {
    let s = auto(
        &scene(W, H, |_, _| [0.0; 3]),
        Shot {
            ev100: Some(13.0),
            compensation: 0.0,
        },
    );
    assert!(s.smart_lighting == 0.0 && s.dark_share == 0.0, "{s:?}");
}

#[test]
fn fog_goes_to_its_key() {
    let fog = paint([0.95, 1.0, 1.05], 2.0);
    let s = auto(
        &scene(W, H, |x, y| textured(fog, 0.3, x, y)),
        Shot {
            ev100: Some(12.0),
            compensation: 0.0,
        },
    );
    assert!((s.exposure_ev - s.key_ev).abs() <= 0.3, "{s:?}");
    let out = settings(&Settings::default(), &s, Some(100), None);
    assert!(out.modules.dehaze.amount > 0.0, "{s:?}");
}

/// Clear skies get no Dehaze: half sky, mostly sky, all sky (where the
/// haze measure is highest), and with a white cloud.
#[test]
fn clear_skies_get_no_dehaze() {
    for (share, cloud) in [
        (0.5, None),
        (0.8, None),
        (1.0, None),
        (0.5, Some((0.02, 2f32.powf(2.8)))),
    ] {
        let s = auto(&sky_scene(share, 1.0, cloud), sky_shot());
        let out = settings(&Settings::default(), &s, Some(100), None);
        assert_eq!(
            out.modules.dehaze.amount, 0.0,
            "sky {share}, cloud {cloud:?}: {s:?}"
        );
    }
}

#[test]
fn a_sky_land_sweep_is_continuous() {
    let evs: Vec<f32> = (0..=20)
        .map(|k| auto(&sky_scene(k as f32 * 0.05, 1.0, None), sky_shot()).exposure_ev)
        .collect();
    for (k, p) in evs.windows(2).enumerate() {
        assert!(
            (p[1] - p[0]).abs() <= 0.25,
            "{}% → {}%: {evs:?}",
            k * 5,
            k * 5 + 5
        );
    }
}

#[test]
fn without_exif_the_key_goes_to_mid_grey() {
    let s = auto(&sky_scene(0.5, 1.0, None), Shot::default());
    assert_eq!(s.scene_ev100, None);
    assert!((s.exposure_ev - s.key_ev).abs() <= 0.05, "{s:?}");
    // A flat grey card is already there.
    let g = grey();
    let s = auto(&scene(W, H, |_, _| [g; 3]), Shot::default());
    assert!(
        s.key_ev.abs() <= 0.01 && s.exposure_ev.abs() <= 0.01,
        "{s:?}"
    );
}

#[test]
fn compensation_is_kept() {
    let sky = sky_scene(0.5, 1.0, None);
    let without = auto(&sky, sky_shot());
    let with = auto(
        &sky,
        Shot {
            compensation: 1.0,
            ..sky_shot()
        },
    );
    let d = with.exposure_ev - without.exposure_ev;
    assert!((d - 1.0).abs() <= 0.1, "{d}: {without:?} {with:?}");
    let night = night_scene();
    let without = auto(&night, night_shot());
    let with = auto(
        &night,
        Shot {
            compensation: -3.0,
            ..night_shot()
        },
    );
    assert!(
        with.exposure_ev < without.exposure_ev,
        "{without:?} {with:?}"
    );
}

#[test]
fn a_missing_aperture_falls_back_to_mid_grey() {
    // A manual lens: no FNumber, so no EV100; the compensation still counts.
    let s = auto(
        &sky_scene(0.5, 1.0, None),
        Shot {
            ev100: None,
            compensation: -0.67,
        },
    );
    assert!((s.exposure_ev - (s.key_ev - 0.67)).abs() <= 0.05, "{s:?}");
}

#[test]
fn degenerate_frames_stay_finite() {
    let (bright, g) = (paint(NEUTRAL, 64.0), grey());
    let frames = [
        // The lens cap on.
        scene(W, H, |_, _| [0.0; 3]),
        // A white wall six stops over.
        scene(W, H, |_, _| bright),
        // Noise over eight stops, a little of it below zero.
        scene(W, H, |x, y| {
            let k = g * 2f32.powf(4.0 * grain(y + 7, x));
            [0, 1, 2].map(|c| k * (grain(x * 3 + c, y) + 0.95))
        }),
    ];
    for sc in &frames {
        for shot in [
            Shot::default(),
            sky_shot(),
            night_shot(),
            Shot {
                ev100: Some(f32::NAN),
                compensation: f32::INFINITY,
            },
        ] {
            let s = auto(sc, shot);
            let fields = [
                s.exposure_ev,
                s.smart_lighting,
                s.haze,
                s.key_ev,
                s.highlights_ev,
                s.target_ev,
                s.scene_ev100.unwrap_or(0.0),
                s.dark_share,
            ];
            assert!(fields.iter().all(|v| v.is_finite()), "{shot:?}: {s:?}");
            let out = settings(&Settings::default(), &s, Some(100), None);
            let ev = out.modules.exposure.ev;
            assert!((-3.0..=3.0).contains(&ev), "{shot:?}: {ev} {s:?}");
            assert!(out.modules.smart_lighting.strength.is_finite());
        }
    }
}

/// Auto measures with lens corrections on: a lens that vignettes strongly
/// brightens the corners it then corrects, so the highlights need less
/// exposure than the uncorrected frame suggests.
#[test]
fn measured_through_the_lens_correction() {
    use std::sync::Arc;
    let (w, h) = (240usize, 180usize);
    let g = grey();
    // Bright corners, dim middle: the corrections lift the corners further.
    let corners = |x: usize, y: usize| {
        let r = (x as f32 - 120.0).hypot(y as f32 - 90.0) / 150.0;
        [g * (0.2 + 2.0 * r * r); 3]
    };
    let (raw, plain) = scene(w, h, corners);
    let shot = shoebox_develop::lens::Shot {
        make: "Test".into(),
        model: "Test".into(),
        camera_data: shoebox_decode::nef::LensData {
            distortion: None,
            vignette: Some([1.0, 0.0, 0.0]),
        },
        ..Default::default()
    };
    let lensed = scene(w, h, corners).1.with_lens(Some(Arc::new(shot)));
    let a = measure(&raw, &plain, &Shot::default()).highlights_ev;
    let b = measure(&raw, &lensed, &Shot::default()).highlights_ev;
    assert!(b < a - 0.3, "with the lens {b}, without {a}");
}

fn stats() -> Stats {
    Stats {
        exposure_ev: 1.0,
        smart_lighting: 0.0,
        haze: 0.05,
        key_ev: 1.0,
        highlights_ev: 3.0,
        target_ev: 1.0,
        scene_ev100: Some(12.0),
        dark_share: 0.0,
    }
}

#[test]
fn settings_follow_the_stats() {
    let s = settings(&Settings::default(), &stats(), Some(100), None);
    assert_eq!(s.modules.exposure.ev, 1.0);
    assert_eq!(s.modules.noise_reduction.luminance, 0.0);
    assert_eq!(s.modules.noise_reduction.chroma, 20.0);
    assert_eq!(s.modules.dehaze.amount, 0.0);
    assert_eq!(s.modules.smart_lighting.strength, 0.0);
    // Exposure rounded to 0.05 and clamped to ±3; Smart Lighting from the
    // stats; more noise reduction at high ISO; haze.
    let ev = |e: f32| {
        let st = Stats {
            exposure_ev: e,
            ..stats()
        };
        settings(&Settings::default(), &st, None, None)
            .modules
            .exposure
            .ev
    };
    assert!((ev(1.234) - 1.25).abs() < 1e-9);
    assert!((ev(-0.62) + 0.6).abs() < 1e-9);
    assert_eq!(ev(4.2), 3.0);
    assert_eq!(ev(-7.0), -3.0);
    assert_eq!(ev(f32::NAN), 0.0);
    let st = Stats {
        smart_lighting: 12.4,
        haze: 0.85,
        ..stats()
    };
    let s = settings(&Settings::default(), &st, Some(6400), None);
    assert_eq!(s.modules.smart_lighting.strength, 12.0);
    assert_eq!(s.modules.noise_reduction.luminance, 40.0);
    assert!(s.modules.noise_reduction.chroma > 40.0);
    assert_eq!(s.modules.dehaze.amount, 15.0);
    assert_eq!(s.modules.highlights_shadows.shadows, 0.0);
    // It keeps what it doesn't set, the input colour and lens corrections
    // included (on by default; turned off, Auto doesn't turn them back on
    // and change the framing).
    for profile in [
        Profile::Standard,
        Profile::Matrix,
        Profile::CameraMatch,
        Profile::Dcp,
    ] {
        let mut base = Settings::default();
        base.modules.colour.saturation = 30.0;
        base.modules.input_colour.profile = profile;
        let out = settings(&base, &st, None, None);
        assert_eq!(out.modules.colour.saturation, 30.0);
        assert_eq!(out.modules.input_colour, base.modules.input_colour);
        assert!(out.modules.lens.enabled);
    }
    let mut off = Settings::default();
    off.modules.lens.enabled = false;
    assert!(!settings(&off, &st, None, None).modules.lens.enabled);
}

/// AI denoise from a chosen ISO: on at or above it, with the classic
/// luminance noise reduction cut back; off below it, without a choice or
/// without a known ISO.
#[test]
fn ai_denoise_from_iso() {
    let at = |iso, from| settings(&Settings::default(), &stats(), iso, from);
    let s = at(Some(6400), Some(3200));
    assert!(s.modules.denoise_ai.enabled);
    assert_eq!(s.modules.denoise_ai.strength, 100.0);
    assert_eq!(s.modules.noise_reduction.luminance, 10.0);
    // Colour noise reduction is still by ISO.
    assert!(s.modules.noise_reduction.chroma > 40.0);
    // At the ISO itself; under the cap, the classic amount stays.
    let s = at(Some(3200), Some(3200));
    assert!(s.modules.denoise_ai.enabled);
    assert_eq!(s.modules.noise_reduction.luminance, 10.0);
    let s = at(Some(400), Some(100));
    assert!(s.modules.denoise_ai.enabled);
    assert_eq!(s.modules.noise_reduction.luminance, 0.0);
    for (iso, from) in [
        (Some(3199), Some(3200)),
        (Some(6400), None),
        (None, Some(100)),
    ] {
        let s = at(iso, from);
        assert!(!s.modules.denoise_ai.enabled, "{iso:?} {from:?}");
    }
    assert_eq!(at(Some(6400), None).modules.noise_reduction.luminance, 40.0);
    // Below the ISO it leaves a strength set by hand alone.
    let mut base = Settings::default();
    base.modules.denoise_ai.strength = 60.0;
    let s = settings(&base, &stats(), Some(200), Some(3200));
    assert_eq!(s.modules.denoise_ai, base.modules.denoise_ai);
}
