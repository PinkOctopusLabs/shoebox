//! Output gamut compression: chroma pulled in at constant Oklab lightness and
//! hue, so saturated colours keep their shape instead of clipping flat.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use shoebox_develop::colour::{self, M3};
use shoebox_develop::cpu::look::{LAB_TO_LMS, LMS_TO_LAB};
use shoebox_develop::cpu::{self, Display, Proof, Target, gamut, mul3};
use shoebox_develop::edit::DisplayTransform;

type Lms = ([[f32; 3]; 3], [[f32; 3]; 3]);

fn lms() -> Lms {
    Display::new(&DisplayTransform::default(), Target::Srgb, false).lms
}

fn oklch(rec: [f32; 3], lms: &Lms) -> [f32; 3] {
    let l3 = mul3(&lms.0, rec).map(f32::cbrt);
    let [l, a, b] = mul3(&LMS_TO_LAB, l3);
    [l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)]
}

fn from_oklch(lch: [f32; 3], lms: &Lms) -> [f32; 3] {
    let h = lch[2].to_radians();
    let lab = [lch[0], lch[1] * h.cos(), lch[1] * h.sin()];
    mul3(&lms.1, mul3(&LAB_TO_LMS, lab).map(|v| v * v * v))
}

fn to_f32(m: &M3) -> [[f32; 3]; 3] {
    m.map(|r| r.map(|v| v as f32))
}

fn hue_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).abs();
    d.min(360.0 - d)
}

#[test]
fn colours_well_inside_are_untouched() {
    let lms = lms();
    let to = to_f32(&Target::Srgb.from_rec2020());
    let from = to_f32(&colour::inv(&Target::Srgb.from_rec2020()).unwrap());
    for s in [
        [0.2, 0.25, 0.15],
        [0.5, 0.4, 0.3],
        [0.1, 0.3, 0.5],
        [0.6, 0.55, 0.5],
        [0.3, 0.3, 0.3],
    ] {
        let rec = mul3(&from, s);
        let (out, x) = gamut::compress(rec, &to, &lms);
        assert!(x <= gamut::KNEE, "{s:?}: x {x}");
        for c in 0..3 {
            assert!((out[c] - rec[c]).abs() < 1e-6, "{s:?}: {out:?} vs {rec:?}");
        }
    }
}

#[test]
fn out_of_gamut_colours_come_inside_keeping_lightness_and_hue() {
    let lms = lms();
    let to = to_f32(&Target::Srgb.from_rec2020());
    let mut moved = 0;
    for prim in [
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 1.0, 0.0],
    ] {
        let l1 = oklch(prim, &lms)[0];
        for target_l in [0.5f32, 0.65, 0.8] {
            let k = (target_l / l1).powi(3);
            let rec = prim.map(|v| v * k);
            let (out, x) = gamut::compress(rec, &to, &lms);
            assert!(x > 1.0, "{prim:?} at L {target_l}: x {x}");
            moved += 1;
            let q = mul3(&to, out);
            assert!(
                q.iter().all(|&v| (-1e-4..=1.0 + 1e-4).contains(&v)),
                "{prim:?} at L {target_l}: {q:?}"
            );
            let (a, b) = (oklch(rec, &lms), oklch(out, &lms));
            assert!((a[0] - b[0]).abs() < 1e-4, "L {a:?} {b:?}");
            assert!(hue_gap(a[2], b[2]) < 0.5, "hue {a:?} {b:?}");
            assert!(b[1] < a[1], "chroma only goes down");
        }
    }
    assert_eq!(moved, 12);
}

/// The display's colour, quantised to 8 bits, and as Oklab again.
fn shown(d: &Display, scene: [f32; 3], lms: &Lms) -> ([u8; 3], [f32; 3]) {
    let (px, _) = cpu::display_out(d, scene);
    let q = px.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    let lin = q.map(|v| cpu::srgb_eotf(f32::from(v) / 255.0));
    let back = to_f32(&colour::inv(&d.target.from_rec2020()).unwrap());
    (q, oklch(mul3(&back, lin), lms))
}

/// The display's colour before 8-bit rounding, as Oklab (hue and chroma).
fn shown_float(d: &Display, scene: [f32; 3], lms: &Lms) -> [f32; 3] {
    let (px, _) = cpu::display_out(d, scene);
    let lin = px.map(cpu::srgb_eotf);
    let back = to_f32(&colour::inv(&d.target.from_rec2020()).unwrap());
    oklch(mul3(&back, lin), lms)
}

/// What compression saw: how far past the boundary the colour was.
fn x_of(d: &Display, scene: [f32; 3], lms: &Lms) -> f32 {
    let rec = mul3(&d.outset, cpu::shape(d, scene));
    gamut::compress(rec, &d.to_target, lms).1
}

#[test]
fn a_saturated_sky_gradient_has_no_flat_runs_or_steps() {
    let lms = lms();
    for target in [Target::Srgb, Target::DisplayP3] {
        let d = Display::new(&DisplayTransform::default(), target, true);
        let mut shots = Vec::new();
        let mut xs = Vec::new();
        let mut hues = Vec::new();
        let mut pre_gap = 0.0f32;
        for i in 0..256 {
            let chroma = 0.35 * i as f32 / 255.0;
            let scene = from_oklch([0.6, chroma, 255.0], &lms);
            shots.push(shown(&d, scene, &lms));
            xs.push(x_of(&d, scene, &lms));
            let f = shown_float(&d, scene, &lms);
            let pre = oklch(mul3(&d.outset, cpu::shape(&d, scene)), &lms);
            if f[1] > 0.05 {
                hues.push(f[2]);
                pre_gap = pre_gap.max(hue_gap(f[2], pre[2]));
            }
        }
        eprintln!("{target:?}: compression moved hue by at most {pre_gap} degrees");
        let worst_x = xs.iter().cloned().fold(0.0, f32::max);
        assert!(
            worst_x > 1.0,
            "{target:?}: the gradient never leaves the gamut ({worst_x})"
        );
        // Hue is monotone within a degree (where there is chroma to have one).
        let up = hues.last().unwrap() >= hues.first().unwrap();
        let mut worst_back = 0.0f32;
        for w in hues.windows(2) {
            let step = if up { w[1] - w[0] } else { w[0] - w[1] };
            assert!(step > -1.0, "{target:?}: hue turns back {w:?}");
            worst_back = worst_back.min(step);
        }
        // No long flat run past the knee.
        let (mut run, mut longest) = (1, 1);
        for i in 1..shots.len() {
            if xs[i] > gamut::KNEE && shots[i].0 == shots[i - 1].0 {
                run += 1;
                longest = longest.max(run);
            } else {
                run = 1;
            }
        }
        assert!(longest <= 8, "{target:?}: run of {longest}");
        // No steps: second differences within 3/255 in every channel.
        let mut worst = 0i32;
        for c in 0..3 {
            for w in shots.windows(3) {
                let dd = i32::from(w[0].0[c]) - 2 * i32::from(w[1].0[c]) + i32::from(w[2].0[c]);
                worst = worst.max(dd.abs());
            }
        }
        assert!(worst <= 3, "{target:?}: second difference {worst}");
        eprintln!("{target:?}: hue's worst step back {worst_back}");
        eprintln!(
            "{target:?}: worst x {worst_x}, longest run {longest}, worst second difference {worst}"
        );
    }
}

/// Compression holds a sunset orange's hue and keeps its chroma.
#[test]
fn a_sunset_orange_keeps_its_hue() {
    let lms = lms();
    let d = Display::new(&DisplayTransform::default(), Target::Srgb, true);
    // The display transform itself turns a bright saturated orange towards
    // yellow (55 to 69.5 degrees at L 0.85) before this stage, so this checks
    // the hue entering compression.
    // Straight into compression (display-linear, as after the outset).
    let rec = from_oklch([0.85, 0.25, 55.0], &lms);
    let (out, x) = gamut::compress(rec, &d.to_target, &lms);
    assert!(x > 1.0);
    let lch = oklch(out, &lms);
    assert!(hue_gap(lch[2], 55.0) <= 3.0, "hue {lch:?}");
    assert!(lch[1] >= 0.08, "blended to white: {lch:?}");
    // Through the whole display: the hue is the one the tone stage leaves,
    // and compression adds nothing to it.
    let scene = from_oklch([0.85, 0.25, 55.0], &lms);
    let (q, lch) = shown(&d, scene, &lms);
    let before = oklch(mul3(&d.outset, cpu::shape(&d, scene)), &lms);
    eprintln!("orange: {q:?}, shown {lch:?}, entering compression {before:?}");
    assert!(hue_gap(lch[2], before[2]) <= 1.0, "{lch:?} vs {before:?}");
    assert!(lch[1] >= 0.08, "blended to white: {lch:?}");
}

#[test]
fn proofing_flags_only_what_compression_moved() {
    let lms = lms();
    let mut d = Display::new(&DisplayTransform::default(), Target::DisplayP3, true);
    d.proof = Some(Proof::new(Target::Srgb));
    let from_srgb = to_f32(&colour::inv(&Target::Srgb.from_rec2020()).unwrap());
    let inside = mul3(&from_srgb, [0.2, 0.25, 0.15]);
    assert!(!cpu::display_out(&d, inside).1, "in sRGB: no flag");
    let from_p3 = to_f32(&colour::inv(&Target::DisplayP3.from_rec2020()).unwrap());
    let green = mul3(&from_p3, [0.0, 0.4, 0.0]);
    assert!(oklch(green, &lms)[1] > 0.1);
    assert!(cpu::display_out(&d, green).1, "P3-only green: flagged");
}

/// A proof shows what the export holds: the colour an sRGB export makes of a
/// saturated blue, seen on a P3 screen, not squeezed a second time.
#[test]
fn a_proof_shows_the_exports_colour() {
    let lms = lms();
    let scene = from_oklch([0.3, 0.2, 275.0], &lms);
    let export = Display::new(&DisplayTransform::default(), Target::Srgb, true);
    let mut proofed = Display::new(&DisplayTransform::default(), Target::DisplayP3, true);
    proofed.proof = Some(Proof::new(Target::Srgb));
    let (e, _) = cpu::display_out(&export, scene);
    let (p, _) = cpu::display_out(&proofed, scene);
    // The export's colour as P3 would show it.
    let lin = e.map(cpu::srgb_eotf);
    let to_p3 = colour::mul(
        &Target::DisplayP3.from_rec2020(),
        &colour::inv(&Target::Srgb.from_rec2020()).unwrap(),
    );
    let want = colour::mulv(&to_p3, lin.map(f64::from)).map(|v| cpu::srgb_oetf(v as f32));
    for c in 0..3 {
        assert!((p[c] - want[c]).abs() < 1e-4, "{p:?} vs {want:?}");
    }
    // It was moved (the gamut was left), so the test means something.
    assert!(
        gamut::compress(
            mul3(&export.outset, cpu::shape(&export, scene)),
            &export.to_target,
            &lms
        )
        .1 > 1.0
    );
}
