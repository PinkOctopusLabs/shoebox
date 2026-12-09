//! Standard: its steeper tone curve, and when it applies.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use shoebox_develop::cpu::{self, Curve, Options, Referred};
use shoebox_develop::edit::{DisplayTransform, Profile, Settings};
use shoebox_develop::standard;
use shoebox_fixtures::Dng;

const RGGB: [[u8; 2]; 2] = [[0, 1], [1, 2]];

fn standard_settings() -> Settings {
    let mut s = Settings::default();
    s.modules.input_colour.profile = Profile::Standard;
    s
}

fn matrix_settings() -> Settings {
    let mut s = Settings::default();
    s.modules.input_colour.profile = Profile::Matrix;
    s
}

fn grey_card(level: f32) -> shoebox_decode::raw::RawImage {
    let dng = Dng::new(64, 48);
    let n = dng.neutral;
    let range = f32::from(dng.white - dng.black);
    let bytes = dng.write(|x, y| {
        let c = usize::from(RGGB[(y % 2) as usize][(x % 2) as usize]);
        dng.black + (n[c] * level * range) as u16
    });
    shoebox_decode::raw::decode(&bytes).unwrap()
}

#[test]
fn raws_open_in_standard() {
    assert_eq!(
        Settings::default().modules.input_colour.profile,
        Profile::Standard
    );
    // Pruned settings leave it out, and the hash still carries STANDARD_VERSION.
    assert!(Settings::default().to_value().get("modules").is_none());
    let bare = serde_json::json!({
        "process_version": shoebox_develop::edit::PROCESS_VERSION,
        "gamut": shoebox_develop::cpu::gamut::VERSION,
        "settings": {},
    });
    let bare = blake3::hash(&serde_json::to_vec(&bare).unwrap())
        .to_hex()
        .to_string();
    assert_ne!(
        shoebox_develop::edit::EditDoc::settings_hash(&Settings::default()),
        bare
    );
}

#[test]
fn standards_curve_is_steeper_and_keeps_grey() {
    let d = DisplayTransform::default();
    let (plain, std) = (Curve::new(&d, 0.0), Curve::new(&d, standard::CONTRAST));
    assert!(
        (std.slope() - plain.slope() * 2f32.powf(standard::CONTRAST as f32 / 100.0)).abs() < 1e-6
    );
    // Mid grey stays mid grey; the curve rises everywhere.
    assert!((std.apply(0.18).powf(2.2) - 0.18).abs() < 1e-3);
    let mut last = 0.0;
    for i in 0..=400 {
        let v = 0.18 * 2f32.powf(-10.0 + i as f32 * 0.035);
        let y = std.apply(v);
        assert!(y >= last, "{v}: {y} < {last}");
        last = y;
    }
}

#[test]
fn contrast_is_an_offset_from_standards() {
    let d = DisplayTransform {
        contrast: -standard::CONTRAST,
        ..Default::default()
    };
    let back = Curve::new(&d, standard::CONTRAST);
    assert!((back.slope() - Curve::new(&DisplayTransform::default(), 0.0).slope()).abs() < 1e-6);
}

#[test]
fn standard_is_scene_referred_only() {
    let mut s = Settings::default();
    s.modules.input_colour.profile = Profile::Standard;
    assert!(standard::active(&s, Referred::Scene));
    assert!(!standard::active(&s, Referred::Display));
    s.modules.input_colour.profile = Profile::Matrix;
    assert!(!standard::active(&s, Referred::Scene));
}

#[test]
fn frame_uses_standards_curve_for_raws() {
    let raw = grey_card(0.2);
    let s = standard_settings();
    let src = cpu::demosaic(&raw, &s.modules.raw, None);
    let f = cpu::frame(&raw, &src, &s, &Options::default());
    let want = Curve::new(&DisplayTransform::default(), standard::CONTRAST).slope();
    assert!((f.display.curve.slope() - want).abs() < 1e-6);
    let plain = cpu::frame(&raw, &src, &matrix_settings(), &Options::default());
    assert!(plain.display.curve.slope() < f.display.curve.slope());
}

// Standard's colour.

use shoebox_develop::colour;
use shoebox_develop::cpu::look::{self, Look};
use shoebox_develop::standard::Colour;

fn look() -> Look {
    use shoebox_develop::edit::{BlackAndWhite, Calibration, Colour};
    Look::new(
        &Colour::default(),
        &Calibration::default(),
        &BlackAndWhite::default(),
    )
}

/// Oklab lightness, chroma and hue (degrees) of a linear Rec.2020 colour.
fn oklab(p: [f32; 3]) -> [f32; 3] {
    look::oklch(&look(), p)
}

fn from_oklab(l: f32, c: f32, h: f32) -> [f32; 3] {
    look::from_oklch(&look(), [l, c, h])
}

/// Hue difference `b - a`, in (-180, 180].
fn dh(a: f32, b: f32) -> f32 {
    let d = (b - a).rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

/// An sRGB byte colour as linear Rec.2020, scaled.
fn srgb(rgb: [u8; 3], scale: f32) -> [f32; 3] {
    let lin = rgb.map(|v| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    let m = colour::mul(
        &colour::xyz_to_rgb(&colour::REC2020, colour::D65),
        &colour::rgb_to_xyz(&colour::SRGB, colour::D65),
    );
    [0, 1, 2].map(|i| (m[i][0] * lin[0] + m[i][1] * lin[1] + m[i][2] * lin[2]) as f32 * scale)
}

/// Chroma ratio and hue move (degrees) of `Colour::apply` on `p`.
fn effect(p: [f32; 3]) -> (f32, f32) {
    effect_with(&Colour::new(), p)
}

/// [`effect`] with another `Colour`.
fn effect_with(c: &Colour, p: [f32; 3]) -> (f32, f32) {
    let (a, b) = (oklab(p), oklab(c.apply(p)));
    (b[1] / a[1], dh(a[2], b[2]))
}

#[test]
fn greys_stay_exactly_grey() {
    let c = Colour::new();
    for i in 0..200 {
        let v = 0.001 * 1.05f32.powi(i); // 0.001 … ~17
        let out = c.apply([v; 3]);
        let lab = oklab(out);
        assert!(lab[1] < 1e-4, "{v}: {out:?}");
        assert!(out.iter().all(|x| x.is_finite()));
    }
    assert_eq!(c.apply([0.0; 3]), [0.0; 3]);
}

#[test]
fn near_neutrals_barely_turn() {
    let mut worst = 0.0f32;
    for chroma in [0.005, 0.01, 0.02] {
        for step in 0..36 {
            let h = step as f32 * 10.0;
            let p = from_oklab(0.6, chroma, h);
            let (_, turn) = effect(p);
            worst = worst.max(turn.abs());
            assert!(turn.abs() <= 2.5, "chroma {chroma} hue {h}: turned {turn}");
        }
    }
    println!("worst near-neutral hue move: {worst}");
}

#[test]
fn muted_colours_gain_and_vivid_ones_less() {
    // Relative chroma 0.1 at L 0.6.
    let (muted, _) = effect(from_oklab(0.6, 0.06, 140.0));
    assert!(muted >= 1.35, "muted green gained {muted}");
    // Relative chroma 0.5, in gamut with headroom (never held), outside the
    // skin window: only the roll-off keeps it down (1.23 without).
    let p = from_oklab(0.5, 0.25, 300.0);
    assert!(p.iter().all(|&v| v > 0.01), "{p:?}");
    let (vivid, _) = effect(p);
    assert!(vivid <= 1.15, "vivid red gained {vivid}");
    println!("muted green {muted}, vivid red {vivid}");
}

#[test]
fn skin_gains_less_than_foliage() {
    let foliage = effect(srgb([87, 108, 67], 1.0)).0;
    let mut worst = 0.0f32;
    for (rgb, name) in [
        ([194, 150, 130], "light skin"),
        ([115, 82, 68], "dark skin"),
    ] {
        for scale in [1.0, 0.25] {
            let (ratio, turn) = effect(srgb(rgb, scale));
            println!("{name} x{scale}: chroma {ratio}, hue {turn}");
            assert!(ratio <= 1.25, "{name} x{scale}: chroma x{ratio}");
            assert!(turn.abs() <= 1.0, "{name} x{scale}: hue moved {turn}");
            assert!(foliage > ratio, "{name} x{scale}: {ratio} vs {foliage}");
            worst = worst.max(ratio);
        }
    }
    println!("foliage {foliage}, worst skin {worst}");
}

#[test]
fn skies_turn_by_the_sky_turn() {
    // A coloured sky at the window's centre turns by most of SKY's turn
    // (none as tuned: the cameras disagreed), never more.
    let (_, sky) = effect(from_oklab(0.6, 0.05, 235.0));
    let turn = standard::SKY.2;
    assert!(
        (0.6 * turn - 1e-3..=turn + 1e-3).contains(&sky),
        "sky turned {sky}"
    );
    let (_, green) = effect(from_oklab(0.6, 0.05, 150.0));
    assert!(green.abs() < 0.1, "green turned {green}");
    println!("sky turn {sky}, green {green}");
}

/// The sky turn's mechanism at a turn (SKY is tuned to none): with the 5°
/// it started at, a coloured sky turns 3–5° towards blue, less towards the
/// window's edge, a near-neutral blue barely, and nothing outside the
/// window or grey moves.
#[test]
fn a_sky_turn_turns_skies_only() {
    let c = Colour {
        sky: (235.0, 40.0, 5.0),
        ..Colour::new()
    };
    let (_, sky) = effect_with(&c, from_oklab(0.6, 0.05, 235.0));
    assert!((3.0..=5.0 + 1e-3).contains(&sky), "sky turned {sky}");
    let (_, edge) = effect_with(&c, from_oklab(0.6, 0.05, 265.0));
    assert!(
        edge > 0.0 && edge < sky,
        "edge turned {edge} (centre {sky})"
    );
    let (_, faint) = effect_with(&c, from_oklab(0.6, 0.005, 235.0));
    assert!(faint.abs() < 0.5, "near-neutral blue turned {faint}");
    for h in [150.0, 50.0, 330.0] {
        let (_, other) = effect_with(&c, from_oklab(0.6, 0.05, h));
        assert!(other.abs() < 0.1, "hue {h} turned {other}");
    }
    for i in 0..100 {
        let v = 0.001 * 1.1f32.powi(i);
        let lab = oklab(c.apply([v; 3]));
        assert!(lab[1] < 1e-4, "grey {v}: {lab:?}");
    }
    println!("sky {sky}, edge {edge}, near-neutral {faint}");
}

#[test]
fn bright_scene_values_stay_finite_and_ungained() {
    let c = Colour::new();
    for k in [1.0f32, 4.0, 16.0] {
        for base in [[0.8, 1.0, 0.7], [0.7, 0.9, 1.0], [1.0, 0.85, 0.8]] {
            let p = base.map(|v| v * k);
            let out = c.apply(p);
            assert!(out.iter().all(|v| v.is_finite()), "{k}: {out:?}");
            let (a, b) = (oklab(p), oklab(out));
            if a[0] > 1.2 {
                let r = b[1] / a[1];
                assert!((r - 1.0).abs() < 1e-3, "{k} {base:?}: {r}");
            }
        }
    }
}

#[test]
fn no_new_negative_channels() {
    let c = Colour::new();
    let mut inputs = vec![
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.05, 0.0, 0.0],
        [0.0, 0.05, 0.0],
        [0.0, 0.0, 0.05],
    ];
    for low in [-0.02f32, -0.01, -0.002, 0.0] {
        inputs.push([low, 0.1, 0.2]);
        inputs.push([0.3, low, 0.1]);
        inputs.push([0.05, 0.2, low]);
        inputs.push([low, 0.5, 0.0]);
    }
    for p in inputs {
        let floor = p.iter().fold(0.0f32, |a, &v| a.min(v));
        let out = c.apply(p);
        for v in out {
            assert!(v >= floor - 1e-6, "{p:?} -> {out:?}");
        }
    }
}

/// A raw whose three channels sit at these fractions of the neutral.
fn coloured_card(levels: [f32; 3]) -> shoebox_decode::raw::RawImage {
    let dng = Dng::new(64, 48);
    let n = dng.neutral;
    let range = f32::from(dng.white - dng.black);
    let bytes = dng.write(|x, y| {
        let c = usize::from(RGGB[(y % 2) as usize][(x % 2) as usize]);
        dng.black + (n[c] * levels[c] * range) as u16
    });
    shoebox_decode::raw::decode(&bytes).unwrap()
}

const MUTED: [f32; 3] = [0.22, 0.17, 0.12];

fn centre(src: &cpu::Demosaiced) -> (usize, usize, [f32; 3]) {
    let (x, y) = (src.rgb.width / 2, src.rgb.height / 2);
    let i = (y * src.rgb.width + x) * 3;
    let d = &src.rgb.data;
    (x, y, [d[i], d[i + 1], d[i + 2]])
}

#[test]
fn the_frame_applies_standard_before_the_look() {
    let raw = coloured_card(MUTED);
    let s = standard_settings();
    let src = cpu::demosaic(&raw, &s.modules.raw, None);
    let f = cpu::frame(&raw, &src, &s, &Options::default());
    let (x, y, px) = centre(&src);
    let st = f.display.standard.expect("Standard on a raw");
    let bare = cpu::mul3(&f.colour, px);
    let want = st.apply(bare);
    assert!(
        want.iter().zip(bare).any(|(a, b)| (a - b).abs() > 1e-3),
        "the card should move"
    );
    let got = cpu::look_input(&src.rgb, &f, x as f32, y as f32);
    for c in 0..3 {
        assert!((got[c] - want[c]).abs() < 1e-6, "{got:?} vs {want:?}");
    }

    let m = matrix_settings();
    let src = cpu::demosaic(&raw, &m.modules.raw, None);
    let f = cpu::frame(&raw, &src, &m, &Options::default());
    assert!(f.display.standard.is_none());
    let (x, y, px) = centre(&src);
    let want = cpu::mul3(&f.colour, px);
    let got = cpu::look_input(&src.rgb, &f, x as f32, y as f32);
    for c in 0..3 {
        assert!((got[c] - want[c]).abs() < 1e-6, "{got:?} vs {want:?}");
    }
}

#[test]
fn range_tones_are_keyed_on_standards_colour() {
    use shoebox_develop::edit::{Local, Mask, MaskPart, Op, Part, Shape};
    // Matrix at Standard's contrast and Standard at 0 have the same curve;
    // only the colour tells them apart.
    let raw = coloured_card(MUTED);
    let mut s = standard_settings();
    s.locals.push(Local {
        id: "l1".into(),
        enabled: true,
        mask: Mask {
            parts: vec![Part::Known(MaskPart {
                op: Op::Add,
                invert: false,
                shape: Shape::Colour {
                    hue: 60.0,
                    width: 60.0,
                },
            })],
        },
        ..Default::default()
    });
    let src = cpu::demosaic(&raw, &s.modules.raw, None);
    let f = cpu::frame(&raw, &src, &s, &Options::default());
    let mut plain = f.display.clone();
    plain.standard = None;
    assert_eq!(
        format!("{:?}", plain.curve),
        format!("{:?}", f.display.curve)
    );
    let a = cpu::layers::layers(&src, &f.colour, &f.display, &s, 1);
    let b = cpu::layers::layers(&src, &f.colour, &plain, &s, 1);
    let (a, b) = (a.masks.expect("masks"), b.masks.expect("masks"));
    assert!(!std::sync::Arc::ptr_eq(&a, &b), "one cache entry for both");
}

#[test]
fn range_masks_read_standards_colour() {
    let raw = coloured_card(MUTED);
    let s = standard_settings();
    let src = cpu::demosaic(&raw, &s.modules.raw, None);
    let f = cpu::frame(&raw, &src, &s, &Options::default());
    let (_, _, px) = centre(&src);
    let (_, _, rel) = cpu::layers::tone_of(px, &f.colour, &f.display);
    let shown = cpu::scene_colour(&f.display, &f.colour, px);
    let lab = oklab(shown);
    assert!((rel - lab[1] / lab[0]).abs() < 1e-4, "{rel}");
    let bare = oklab(cpu::mul3(&f.colour, px));
    assert!(
        rel > bare[1] / bare[0] + 1e-3,
        "{rel} vs bare {}",
        bare[1] / bare[0]
    );
}

/// Equal render hashes must render the same, so a change to a tuned
/// constant needs its version bumped (Standard's, or the output gamut
/// step's): this snapshot fails when a constant moves without its version.
/// To change one: bump the version, then update the snapshot here.
#[test]
fn versions_follow_the_tuned_constants() {
    use shoebox_develop::cpu::gamut;
    type StandardConstants = (
        f64,
        f32,
        (f32, f32),
        (f32, f32),
        (f32, f32),
        (f32, f32, f32),
        (f32, f32, f32),
    );
    let standard_now: (u32, StandardConstants) = (
        standard::STANDARD_VERSION,
        (
            standard::CONTRAST,
            standard::GAIN,
            standard::ROLL,
            standard::DARK,
            standard::LIGHT,
            standard::SKIN,
            standard::SKY,
        ),
    );
    let standard_snapshot: (u32, StandardConstants) = (
        1,
        (
            50.0,
            1.5,
            (0.15, 0.6),
            (0.0, 0.25),
            (0.9, 1.2),
            (50.0, 35.0, 0.45),
            (235.0, 40.0, 0.0),
        ),
    );
    if standard_now.1 != standard_snapshot.1 {
        assert_ne!(
            standard_now.0, standard_snapshot.0,
            "Standard's constants changed but STANDARD_VERSION is still {}: bump it \
             (old previews and exports would keep their hash), then update this snapshot",
            standard_now.0
        );
    }
    assert_eq!(
        standard_now, standard_snapshot,
        "STANDARD_VERSION was bumped: update this snapshot to the new constants and version"
    );
    let gamut_now = (gamut::VERSION, (gamut::KNEE, gamut::LIMIT, gamut::POWER));
    let gamut_snapshot = (1, (0.9, 1.5, 1.2));
    if gamut_now.1 != gamut_snapshot.1 {
        assert_ne!(
            gamut_now.0, gamut_snapshot.0,
            "the output gamut step's constants changed but gamut::VERSION is still {}: bump \
             it (old previews and exports would keep their hash), then update this snapshot",
            gamut_now.0
        );
    }
    assert_eq!(
        gamut_now, gamut_snapshot,
        "gamut::VERSION was bumped: update this snapshot to the new constants and version"
    );
}
