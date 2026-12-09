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
fn standards_curve_is_steeper_and_keeps_grey() {
    let d = DisplayTransform::default();
    let (plain, std) = (Curve::new(&d, 0.0), Curve::new(&d, standard::CONTRAST));
    assert!((std.slope() - plain.slope() * 2f32.powf(0.35)).abs() < 1e-6);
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
        contrast: -35.0,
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
    let plain = cpu::frame(&raw, &src, &Settings::default(), &Options::default());
    assert!(plain.display.curve.slope() < f.display.curve.slope());
}
