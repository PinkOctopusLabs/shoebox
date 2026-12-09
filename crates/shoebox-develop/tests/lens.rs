//! Lens corrections: Lensfun lookups, the camera's own data, the grid, and
//! straight lines after correcting a synthetic barrel.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use shoebox_decode::nef::LensData;
use shoebox_develop::cpu::{self, Demosaiced, Options, Referred, Rgb};
use shoebox_develop::edit::{LensCorrection, Settings};
use shoebox_develop::lens::{self, Shot};

fn zf(lens_name: &str, data: LensData) -> Shot {
    Shot {
        make: "NIKON CORPORATION".into(),
        model: "NIKON Z f".into(),
        lens: lens_name.into(),
        focal: 40.0,
        aperture: 4.0,
        distance: 0.0,
        camera_data: data,
    }
}

fn on() -> LensCorrection {
    LensCorrection {
        enabled: true,
        ..LensCorrection::default()
    }
}

#[test]
fn lensfun_knows_the_z_f_and_its_lenses() {
    let db = lens::lensfun().unwrap();
    let shot = zf("NIKKOR Z 40mm f/2", LensData::default());
    let l = lens::find(db, &shot, None).unwrap();
    assert_eq!(l.model, "Nikkor Z 40mm f/2");
    let names = lens::lenses_for(&shot);
    assert!(
        names.len() > 20 && names.iter().any(|n| n.contains("Z 24-70mm")),
        "{}",
        names.len()
    );
    // From Lensfun alone: chromatic aberration and vignetting, a source named.
    let g = lens::grid(&shot, &on(), 6048, 4032).unwrap();
    assert!(g.chromatic && g.source.contains("Lensfun"), "{}", g.source);
    // The corner is brightened (f/4: about 2.4×), the centre not.
    let corner = g.at(0.0, 0.0)[6];
    let centre = g.at((g.cols / 2) as f32, (g.rows / 2) as f32)[6];
    assert!(
        corner > 1.8 && (centre - 1.0).abs() < 0.02,
        "{corner} {centre}"
    );
    // On by default; off, nothing to correct.
    assert!(lens::grid(&shot, &LensCorrection::default(), 6048, 4032).is_some());
    let off = LensCorrection {
        enabled: false,
        ..LensCorrection::default()
    };
    assert!(lens::grid(&shot, &off, 6048, 4032).is_none());
}

/// Lensfun's corrections undo the lens rather than add to it (the crate's
/// `reverse = true` simulates a lens, as upstream's does). Lensfun's own
/// simulation takes the raw point the grid reads back to the point shown,
/// and its red-against-green shift there is the opposite of the grid's;
/// and the NIKKOR Z 24-70mm f/2.8 S's pincushion at 70 mm has the frame
/// zoom in, as the camera's JPEG is, where its barrel at 24 mm doesn't.
#[test]
fn lensfun_corrects_the_lens_it_knows() {
    let shot = |focal| Shot {
        focal,
        ..zf("NIKKOR Z 24-70mm f/2.8 S", LensData::default())
    };
    let (w, h) = (6048usize, 4032usize);
    let tele = lens::grid(&shot(70.0), &on(), w, h).unwrap();
    assert!(tele.source.starts_with("Lensfun"), "{}", tele.source);
    assert!(tele.zoom > 1.02, "{}", tele.zoom);
    let wide = lens::grid(&shot(24.0), &on(), w, h).unwrap();
    assert!(wide.zoom <= 1.0, "{}", wide.zoom);

    let db = lens::lensfun().unwrap();
    let l = lens::find(db, &shot(70.0), None).unwrap();
    let mut sim = lensfun::Modifier::new(l, 70.0, 1.0, w as u32, h as u32, true);
    assert!(sim.enable_distortion_correction(l) && sim.enable_tca_correction(l));
    let (cols, rows) = (tele.cols - 1, tele.rows - 1);
    for (gx, gy) in [
        (0, 0),
        (cols, 0),
        (0, rows),
        (cols, rows),
        (cols / 2, 0),
        (0, rows / 2),
    ] {
        let n = tele.at(gx as f32, gy as f32);
        let p = [
            gx as f32 / cols as f32 * (w - 1) as f32,
            gy as f32 / rows as f32 * (h - 1) as f32,
        ];
        let q = [p[0] + n[2] * w as f32, p[1] + n[3] * h as f32];
        let mut back = [0f32; 2];
        sim.apply_geometry_distortion(q[0], q[1], 1, 1, &mut back);
        assert!(
            (back[0] - p[0]).hypot(back[1] - p[1]) < 0.5,
            "node {gx},{gy}: shown at {p:?}, read from {q:?}, which Lensfun puts at {back:?}"
        );
        // Red against green: the grid's shift undoes Lensfun's.
        let grid_red = [(n[0] - n[2]) * w as f32, (n[1] - n[3]) * h as f32];
        let mut c = [0f32; 6];
        sim.apply_subpixel_distortion(q[0], q[1], 1, 1, &mut c);
        let lens_red = [c[0] - c[2], c[1] - c[3]];
        let size = grid_red[0].hypot(grid_red[1]);
        assert!(size > 0.3, "node {gx},{gy}: red shift {grid_red:?}");
        assert!(
            (grid_red[0] + lens_red[0]).hypot(grid_red[1] + lens_red[1]) < 0.25 * size,
            "node {gx},{gy}: the grid shifts red {grid_red:?}, Lensfun's lens {lens_red:?}"
        );
    }
}

/// For the 24-70mm, Lensfun's distortion comes before the camera's: the
/// NEF's own coefficients miss the camera's JPEG, most at the wide end
/// (DECISIONS "Lens corrections: Lensfun the right way round"). The
/// camera's vignetting still comes first.
#[test]
fn lensfun_distortion_before_the_cameras() {
    let data = LensData {
        distortion: Some([0.023, -0.026, 0.049]),
        vignette: Some([0.5, 0.0, 0.0]),
    };
    let shot = Shot {
        focal: 70.0,
        ..zf("NIKKOR Z 24-70mm f/2.8 S", data)
    };
    let alone = Shot {
        camera_data: LensData::default(),
        ..shot.clone()
    };
    let (w, h) = (6048usize, 4032usize);
    let both = lens::grid(&shot, &on(), w, h).unwrap();
    let lensfun = lens::grid(&alone, &on(), w, h).unwrap();
    assert_eq!(both.source, "camera + Lensfun: Nikkor Z 24-70mm f/2.8 S");
    assert!(
        (both.zoom - lensfun.zoom).abs() < 1e-6,
        "{} {}",
        both.zoom,
        lensfun.zoom
    );
    let (cx, cy) = ((w - 1) as f32 / 2.0, (h - 1) as f32 / 2.0);
    let (cols, rows) = (both.cols - 1, both.rows - 1);
    for (gx, gy) in [(0, 0), (cols, rows), (cols / 2, 0), (cols / 3, rows / 4)] {
        let (a, b) = (
            both.at(gx as f32, gy as f32),
            lensfun.at(gx as f32, gy as f32),
        );
        assert!(
            (0..6).all(|k| (a[k] - b[k]).abs() < 1e-6),
            "node {gx},{gy}: {a:?} against Lensfun's {b:?}"
        );
        // The camera's gain, 1 + 0.5·r², where the light fell.
        let p = [
            gx as f32 / cols as f32 * (w - 1) as f32 + a[2] * w as f32,
            gy as f32 / rows as f32 * (h - 1) as f32 + a[3] * h as f32,
        ];
        let r2 = ((p[0] - cx).hypot(p[1] - cy) / cx.hypot(cy)).powi(2);
        assert!(
            (a[6] - (1.0 + 0.5 * r2)).abs() < 1e-3,
            "node {gx},{gy}: gain {}",
            a[6]
        );
    }
}

/// For other lenses the camera's own distortion comes first, even where
/// Lensfun knows the lens: it fits the camera's JPEG of the 85mm f/1.8 S
/// where Lensfun's doesn't, and of the 40mm f/2 as well.
#[test]
fn the_cameras_distortion_comes_first_elsewhere() {
    for name in ["NIKKOR Z 40mm f/2", "NIKKOR Z 85mm f/1.8 S"] {
        let data = LensData {
            distortion: Some([-0.2, 0.0, 0.0]),
            vignette: None,
        };
        let shot = Shot {
            focal: if name.contains("85") { 85.0 } else { 40.0 },
            ..zf(name, data)
        };
        let alone = Shot {
            camera_data: LensData::default(),
            ..shot.clone()
        };
        let with = lens::grid(&shot, &on(), 6048, 4032).unwrap();
        let without = lens::grid(&alone, &on(), 6048, 4032).unwrap();
        let (a, b) = (with.at(0.0, 0.0), without.at(0.0, 0.0));
        assert!((a[2] - b[2]).abs() > 0.01, "{name}: {a:?} {b:?}");
        assert!(
            with.source.starts_with("camera + Lensfun"),
            "{name}: {}",
            with.source
        );
        assert!(with.chromatic, "{name}: Lensfun's fringes still");
    }
}

#[test]
fn the_cameras_own_data() {
    let data = LensData {
        distortion: Some([-0.04, 0.0, 0.0]),
        vignette: Some([0.5, 0.0, 0.0]),
    };
    let shot = zf("", data);
    let g = lens::grid(&shot, &on(), 3000, 2000).unwrap();
    assert!(!g.chromatic && g.source == "camera", "{}", g.source);
    // Barrel: a corner of the corrected frame comes from further in, and
    // the zoom out fills the frame again (more of the raw's edge kept).
    let n = g.at(0.0, 0.0);
    assert!(n[2] > 0.0 && n[3] > 0.0, "{n:?}");
    assert!(g.zoom < 1.0, "{}", g.zoom);
    // Vignetting: gain 1 + 0.5·r² where the light fell (r = 1 at the raw's
    // corner; the corrected corner comes from a little further in).
    assert!(n[6] > 1.4 && n[6] < 1.5, "{}", n[6]);
    // Half the amount.
    let half = lens::grid(
        &shot,
        &LensCorrection {
            distortion: 50.0,
            vignetting: 50.0,
            ..on()
        },
        3000,
        2000,
    )
    .unwrap();
    let h = half.at(0.0, 0.0);
    assert!((h[2] - n[2] / 2.0).abs() < 1e-4, "{h:?}");
    assert!(h[6] > 1.4f32.sqrt() && h[6] < 1.5f32.sqrt(), "{}", h[6]);
}

/// A grid of straight lines, bent by a barrel distortion the correction
/// knows, comes out straight.
#[test]
fn barrel_lines_come_out_straight() {
    let (w, h) = (600usize, 400usize);
    let k = [-0.06f64, 0.01, 0.0];
    let (cx, cy) = ((w as f64 - 1.0) / 2.0, (h as f64 - 1.0) / 2.0);
    let hd = cx.hypot(cy);
    // The distorted (raw) image: the corrected pixel p comes from radius
    // r·(1 + k1 r² + …); paint lines at x = 100, 300, 500 in the corrected
    // frame by inverting numerically, or simply sample the ideal pattern.
    let ideal = |x: f64, y: f64| -> f32 {
        let line = |v: f64, s: f64| {
            let m = v.rem_euclid(s);
            !(2.0..=s - 2.0).contains(&m)
        };
        if line(x, 100.0) || line(y, 100.0) {
            0.9
        } else {
            0.05
        }
    };
    // For each raw pixel, find the corrected position mapping onto it
    // (fixed-point iteration), and paint the ideal pattern there.
    let mut img = Rgb::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let (rx, ry) = (x as f64 - cx, y as f64 - cy);
            let (mut ux, mut uy) = (rx, ry);
            for _ in 0..20 {
                let r2 = (ux.hypot(uy) / hd).powi(2);
                let f = 1.0 + k[0] * r2 + k[1] * r2 * r2;
                ux = rx / f;
                uy = ry / f;
            }
            let v = ideal(ux + cx, uy + cy);
            let i = (y * w + x) * 3;
            img.data[i..i + 3].copy_from_slice(&[v, v, v]);
        }
    }
    let shot = Arc::new(zf(
        "",
        LensData {
            distortion: Some(k),
            vignette: None,
        },
    ));
    let src = Demosaiced::new(img, [1.0; 3], Referred::Scene).with_lens(Some(shot));
    let raw = shoebox_decode::raw::RawImage {
        width: 0,
        height: 0,
        cfa: [[0, 1], [1, 2]],
        data: Vec::new(),
        as_shot: None,
        matrices: Vec::new(),
        make: String::new(),
        model: String::new(),
        linear: None,
    };
    let mut s = Settings::default();
    s.modules.lens.enabled = true;
    let f = cpu::frame(&raw, &src, &s, &Options::default());
    let zoom = f.lens.as_ref().unwrap().zoom;
    let out = cpu::apply(&src.rgb, &f, false);
    // The vertical line at corrected x = 100 (seen at the frame's zoom): its
    // brightest column in each row stays put from top to bottom.
    let want = cx + (100.0 - cx) * f64::from(zoom);
    // (Rows where a horizontal line crosses are skipped.)
    let lo = (want - 15.0) as usize;
    let cols: Vec<usize> = (20..h - 20)
        .step_by(20)
        .filter(|&y| out.px(lo, y)[1] < 0.5)
        .map(|y| {
            (lo..lo + 30)
                .max_by(|&a, &b| out.px(a, y)[1].total_cmp(&out.px(b, y)[1]))
                .unwrap()
        })
        .collect();
    let spread = cols.iter().max().unwrap() - cols.iter().min().unwrap();
    assert!(spread <= 1, "the line wanders: {cols:?}");
    // Uncorrected, it bows.
    s.modules.lens.enabled = false;
    let f = cpu::frame(&raw, &src, &s, &Options::default());
    let bent = cpu::apply(&src.rgb, &f, false);
    let cols: Vec<usize> = (20..h - 20)
        .step_by(20)
        .filter(|&y| bent.px(85, y)[1] < 0.5)
        .map(|y| {
            (85..125)
                .max_by(|&a, &b| bent.px(a, y)[1].total_cmp(&bent.px(b, y)[1]))
                .unwrap()
        })
        .collect();
    let spread = cols.iter().max().unwrap() - cols.iter().min().unwrap();
    assert!(spread >= 3, "the raw bows: {cols:?}");
}

#[test]
fn lens_names_tidied_and_fixed_lens_cameras() {
    assert_eq!(
        lens::sanitise("Sigma 35mm f/1.4 or Tamron 35mm"),
        "Sigma 35mm f/1.4"
    );
    assert_eq!(
        lens::sanitise("NIKKOR Z 40mm f/2 (SE)"),
        "NIKKOR Z 40mm f/2"
    );
    assert_eq!(lens::sanitise("(65535)"), "(65535)");
    assert_eq!(lens::sanitise("NIKKOR Z 40mm f/2"), "NIKKOR Z 40mm f/2");
    // A name with a note still finds the lens.
    let db = lens::lensfun().unwrap();
    let l = lens::find(db, &zf("NIKKOR Z 40mm f/2 (SE)", LensData::default()), None).unwrap();
    assert_eq!(l.model, "Nikkor Z 40mm f/2");
    // A fixed-lens camera with no lens name: its own lens.
    let cam = db
        .cameras
        .iter()
        .find(|c| c.mount.starts_with(|ch: char| ch.is_lowercase()))
        .unwrap();
    let shot = Shot {
        make: cam.maker.clone(),
        model: cam.model.clone(),
        focal: 10.0,
        aperture: 4.0,
        ..Default::default()
    };
    let l = lens::find(db, &shot, None).unwrap();
    assert!(
        l.mounts.contains(&cam.mount),
        "{} on {}",
        l.model,
        cam.mount
    );
    // An interchangeable-lens camera with no name: nothing guessed.
    assert!(lens::find(db, &zf("", LensData::default()), None).is_none());
}
