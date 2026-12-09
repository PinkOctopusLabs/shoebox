//! How a camera JPEG's in-camera distortion correction maps onto the raw:
//! block-match the raw (rendered uncorrected) against the camera's JPEG,
//! then compare candidate models for the NEF's distortion coefficients.
//!
//! `cargo run --release -p shoebox-develop --example lens_probe -- <nef> <jpg> <k1> <k2> <k3>`
//! (a High efficiency NEF needs Adobe DNG Converter; cached in the temp dir).
//!
//! `… -- --compare <nef> <jpg>`: how the camera's JPEG lines up with the
//! raw rendered with lens corrections off, as the app makes them, and from
//! Lensfun alone (see [`compare`]).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use shoebox_develop::cpu::{self, Options};
use shoebox_develop::dng::{Converter, DngCache, needs_dng};
use shoebox_develop::edit::Settings;

const HALF: usize = 2; // work at half size

fn luma_half(rgb: &[f32], w: usize, h: usize) -> (Vec<f32>, usize, usize) {
    let (hw, hh) = (w / HALF, h / HALF);
    let mut out = vec![0f32; hw * hh];
    for y in 0..hh {
        for x in 0..hw {
            let mut s = 0.0;
            for dy in 0..HALF {
                for dx in 0..HALF {
                    let i = ((y * HALF + dy) * w + x * HALF + dx) * 3;
                    s += 0.3 * rgb[i] + 0.6 * rgb[i + 1] + 0.1 * rgb[i + 2];
                }
            }
            out[y * hw + x] = s / (HALF * HALF) as f32;
        }
    }
    (out, hw, hh)
}

/// The best whole-pixel shift of `b` matching the block of `a` at `(x, y)`,
/// by normalised cross-correlation, and its score.
fn best_shift(
    a: &[f32],
    b: &[f32],
    w: usize,
    x: usize,
    y: usize,
    n: usize,
    r: isize,
) -> (isize, isize, f32) {
    let block = |img: &[f32], x0: usize, y0: usize| -> Vec<f32> {
        let mut v = Vec::with_capacity(n * n);
        for yy in y0..y0 + n {
            v.extend_from_slice(&img[yy * w + x0..yy * w + x0 + n]);
        }
        let m = v.iter().sum::<f32>() / v.len() as f32;
        let sd = (v.iter().map(|p| (p - m).powi(2)).sum::<f32>())
            .sqrt()
            .max(1e-9);
        v.iter().map(|p| (p - m) / sd).collect()
    };
    let ref_block = block(a, x, y);
    let mut best = (0, 0, -1.0f32);
    for dy in -r..=r {
        for dx in -r..=r {
            let (bx, by) = (x as isize + dx, y as isize + dy);
            let b2 = block(b, bx as usize, by as usize);
            let s: f32 = ref_block.iter().zip(&b2).map(|(p, q)| p * q).sum();
            if s > best.2 {
                best = (dx, dy, s);
            }
        }
    }
    best
}

/// Where each block of `a` sits in `b`, both full size (`w`×`h`, sRGB
/// 0–255): (x, y) in `a` and (x, y) in `b`, full-size pixels, for blocks
/// with detail that match well.
fn matches(a: &[f32], b: &[f32], w: usize, h: usize) -> Vec<(f64, f64, f64, f64)> {
    let (a, hw, hh) = luma_half(a, w, h);
    let (b, _, _) = luma_half(b, w, h);
    let (n, r) = (48usize, 48isize);
    let mut pts = Vec::new();
    for gy in 1..12 {
        for gx in 1..16 {
            let x = gx * (hw - n) / 16;
            let y = gy * (hh - n) / 12;
            if x < r as usize
                || y < r as usize
                || x + n + r as usize >= hw
                || y + n + r as usize >= hh
            {
                continue;
            }
            let mut v = Vec::new();
            for yy in y..y + n {
                v.extend_from_slice(&a[yy * hw + x..yy * hw + x + n]);
            }
            let m = v.iter().sum::<f32>() / v.len() as f32;
            let sd = (v.iter().map(|p| (p - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt();
            if sd < 6.0 {
                continue;
            }
            let (dx, dy, s) = best_shift(&a, &b, hw, x, y, n, r);
            if s > 0.6 {
                let (cx, cy) = ((x + n / 2) * HALF, (y + n / 2) * HALF);
                pts.push((
                    cx as f64,
                    cy as f64,
                    (cx as f64) + (dx * HALF as isize) as f64,
                    (cy as f64) + (dy * HALF as isize) as f64,
                ));
            }
        }
    }
    pts
}

/// `--compare <nef> <jpg>`: the raw rendered with lens corrections off, as
/// the app makes them (the NEF's data first, then Lensfun) and from
/// Lensfun alone, each block-matched against the camera's JPEG. Prints a
/// line per render: the JPEG's scale against it (1: framed alike), the
/// median distance of a block from where the JPEG has it, and that after
/// the scale is taken out (the shape alone).
fn compare(nef: &str, jpg: &str) {
    use shoebox_develop::lens::Shot;
    let (shot, raw) = load(nef);
    let cam = shoebox_decode::render_path(
        shoebox_decode::Format::Jpeg,
        std::path::Path::new(jpg),
        None,
        1,
        shoebox_decode::Target::Srgb,
    )
    .unwrap();
    let cam: Vec<f32> = cam.px.iter().map(|v| *v as f32).collect();
    let name = std::path::Path::new(nef)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let cases = [
        ("off", None),
        ("app", Some(shot.clone())),
        (
            "lensfun",
            Some(Shot {
                camera_data: Default::default(),
                ..shot.clone()
            }),
        ),
    ];
    for (case, lens) in cases {
        let mut s = Settings::default();
        s.modules.lens.enabled = lens.is_some();
        let src =
            cpu::demosaic(&raw, &s.modules.raw, None).with_lens(lens.map(std::sync::Arc::new));
        let source_name = src
            .lens
            .as_ref()
            .and_then(|l| shoebox_develop::lens::grid(l, &s.modules.lens, 6048, 4032))
            .map(|g| format!("{} (zoom {:.4})", g.source, g.zoom))
            .unwrap_or_else(|| "none".into());
        let img = cpu::render_from(&raw, &src, &s, &Options::default(), true);
        if img.width * img.height * 3 != cam.len() {
            println!("{name}\t{case}\tsize differs from the JPEG");
            return;
        }
        let px: Vec<f32> = cpu::to_u8(&img).iter().map(|v| *v as f32).collect();
        let pts = matches(&px, &cam, img.width, img.height);
        let (ox, oy) = (img.width as f64 / 2.0, img.height as f64 / 2.0);
        // jpg radius = s · render radius, least squares.
        let (mut num, mut den) = (0.0, 0.0);
        for &(rx, ry, jx, jy) in &pts {
            let (rr, rj) = ((rx - ox).hypot(ry - oy), (jx - ox).hypot(jy - oy));
            num += rr * rj;
            den += rr * rr;
        }
        let scale = num / den.max(1e-9);
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
        };
        let off = median(
            pts.iter()
                .map(|&(rx, ry, jx, jy)| (jx - rx).hypot(jy - ry))
                .collect(),
        );
        let shape = median(
            pts.iter()
                .map(|&(rx, ry, jx, jy)| {
                    let (sx, sy) = (ox + (rx - ox) * scale, oy + (ry - oy) * scale);
                    (jx - sx).hypot(jy - sy)
                })
                .collect(),
        );
        println!(
            "{name}\t{}\t{:.1}\t{case}\tscale {scale:.4}\toff {off:.1} px\tshape {shape:.1} px\t{} blocks\t{source_name}",
            shot.lens,
            shot.focal,
            pts.len()
        );
    }
}

/// The raw's lens shot (EXIF and the NEF's own data) and its decoded data.
fn load(nef: &str) -> (shoebox_develop::lens::Shot, shoebox_decode::raw::RawImage) {
    let bytes = std::fs::read(nef).unwrap();
    let info = shoebox_core::exif::read(&bytes);
    let shot = shoebox_develop::lens::Shot {
        make: info.make.clone().unwrap_or_default(),
        model: info.model.clone().unwrap_or_default(),
        lens: info.lens.clone().unwrap_or_default(),
        focal: info.focal.unwrap_or(0.0) as f32,
        aperture: info.fnumber.unwrap_or(0.0) as f32,
        distance: shoebox_core::exif::focus_distance(&bytes).unwrap_or(0.0) as f32,
        camera_data: shoebox_decode::nef::lens_data(&bytes),
    };
    let cache = DngCache::new(&std::env::temp_dir().join("shoebox-lens-probe"), 1 << 34);
    let source = if needs_dng(&bytes) {
        cache
            .get_or_convert(
                &Converter::find(None).unwrap(),
                std::path::Path::new(nef),
                &bytes,
            )
            .unwrap()
    } else {
        nef.into()
    };
    (shot, shoebox_decode::raw::decode_path(&source).unwrap())
}

/// `--fringes <raw>`: transverse chromatic aberration, as how far red and
/// blue sit from green (radially, outwards positive, full-size pixels) in
/// blocks towards the corners, with lens corrections off and on.
fn fringes(nef: &str) {
    let (shot, raw) = load(nef);
    for on in [false, true] {
        let mut s = Settings::default();
        s.modules.lens.enabled = on;
        let src = cpu::demosaic(&raw, &s.modules.raw, None)
            .with_lens(on.then(|| std::sync::Arc::new(shot.clone())));
        let img = cpu::render_from(&raw, &src, &s, &Options::default(), true);
        let (w, h) = (img.width, img.height);
        let ch = |c: usize| -> Vec<f32> { img.data.iter().skip(c).step_by(3).copied().collect() };
        let (r, g, b) = (ch(0), ch(1), ch(2));
        let (ox, oy) = (w as f64 / 2.0, h as f64 / 2.0);
        let half_diag = ox.hypot(oy);
        let n = 40usize;
        // NCC of `other`'s block at (x+dx, y+dy) with green's at (x, y).
        let ncc = |other: &[f32], x: usize, y: usize, dx: isize, dy: isize| -> f64 {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for yy in 0..n {
                for xx in 0..n {
                    let a = f64::from(g[(y + yy) * w + x + xx]);
                    let bi =
                        ((y + yy) as isize + dy) as usize * w + ((x + xx) as isize + dx) as usize;
                    let bv = f64::from(other[bi]);
                    sa += a;
                    sb += bv;
                    saa += a * a;
                    sbb += bv * bv;
                    sab += a * bv;
                }
            }
            let k = (n * n) as f64;
            let cov = sab - sa * sb / k;
            cov / ((saa - sa * sa / k) * (sbb - sb * sb / k))
                .sqrt()
                .max(1e-12)
        };
        let mut out = Vec::new();
        for (name, other) in [("red", &r), ("blue", &b)] {
            let mut radial = Vec::new();
            for gy in 1..24 {
                for gx in 1..36 {
                    let (x, y) = (gx * (w - n) / 36, gy * (h - n) / 24);
                    let (cx, cy) = (x as f64 + n as f64 / 2.0, y as f64 + n as f64 / 2.0);
                    let rr = (cx - ox).hypot(cy - oy);
                    if rr / half_diag < 0.7 || x < 8 || y < 8 || x + n + 8 > w || y + n + 8 > h {
                        continue;
                    }
                    // Enough detail in green to match.
                    let mut v = Vec::with_capacity(n * n);
                    for yy in 0..n {
                        v.extend_from_slice(&g[(y + yy) * w + x..(y + yy) * w + x + n]);
                    }
                    let m = v.iter().sum::<f32>() / v.len() as f32;
                    let sd =
                        (v.iter().map(|p| (p - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt();
                    if sd < 0.04 {
                        continue;
                    }
                    let mut best = (0isize, 0isize, -2.0f64);
                    for dy in -4..=4 {
                        for dx in -4..=4 {
                            let c = ncc(other, x, y, dx, dy);
                            if c > best.2 {
                                best = (dx, dy, c);
                            }
                        }
                    }
                    if best.2 < 0.8 || best.0.abs() == 4 || best.1.abs() == 4 {
                        continue;
                    }
                    // Sub-pixel by a parabola through each axis' neighbours.
                    let refine = |m1: f64, c0: f64, p1: f64| {
                        let d = m1 - 2.0 * c0 + p1;
                        if d.abs() < 1e-12 {
                            0.0
                        } else {
                            0.5 * (m1 - p1) / d
                        }
                    };
                    let (bx, by, c0) = best;
                    let fx = bx as f64
                        + refine(
                            ncc(other, x, y, bx - 1, by),
                            c0,
                            ncc(other, x, y, bx + 1, by),
                        );
                    let fy = by as f64
                        + refine(
                            ncc(other, x, y, bx, by - 1),
                            c0,
                            ncc(other, x, y, bx, by + 1),
                        );
                    let (ux, uy) = ((cx - ox) / rr, (cy - oy) / rr);
                    radial.push(fx * ux + fy * uy);
                }
            }
            radial.sort_by(f64::total_cmp);
            let med = radial.get(radial.len() / 2).copied().unwrap_or(f64::NAN);
            out.push(format!("{name} {med:+.2} px ({} blocks)", radial.len()));
        }
        println!(
            "{}\t{}\t{:.1}\t{}\t{}",
            std::path::Path::new(nef)
                .file_name()
                .unwrap()
                .to_string_lossy(),
            shot.lens,
            shot.focal,
            if on { "on" } else { "off" },
            out.join("\t")
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "--compare" {
        return compare(&args[1], &args[2]);
    }
    if args[0] == "--fringes" {
        return fringes(&args[1]);
    }
    let (nef, jpg) = (&args[0], &args[1]);
    let k: Vec<f64> = args[2..5].iter().map(|v| v.parse().unwrap()).collect();
    let bytes = std::fs::read(nef).unwrap();
    let cache = DngCache::new(&std::env::temp_dir().join("shoebox-lens-probe"), 1 << 34);
    let source = if needs_dng(&bytes) {
        cache
            .get_or_convert(
                &Converter::find(None).unwrap(),
                std::path::Path::new(nef),
                &bytes,
            )
            .unwrap()
    } else {
        nef.into()
    };
    let raw = shoebox_decode::raw::decode_path(&source).unwrap();
    let img = cpu::render(&raw, &Settings::default(), &Options::default());
    let cam = shoebox_decode::render_path(
        shoebox_decode::Format::Jpeg,
        std::path::Path::new(jpg),
        None,
        1,
        shoebox_decode::Target::Srgb,
    )
    .unwrap();
    assert_eq!(
        (cam.width as usize, cam.height as usize),
        (img.width, img.height)
    );
    let (w, h) = (img.width, img.height);
    let (a, hw, hh) = luma_half(
        &cpu::to_u8(&img)
            .iter()
            .map(|v| *v as f32)
            .collect::<Vec<_>>(),
        w,
        h,
    );
    let (b, _, _) = luma_half(&cam.px.iter().map(|v| *v as f32).collect::<Vec<_>>(), w, h);
    // Blocks on a grid: where each raw block sits in the JPEG.
    let (n, r) = (48usize, 48isize);
    let mut pts = Vec::new();
    for gy in 1..12 {
        for gx in 1..16 {
            let x = gx * (hw - n) / 16;
            let y = gy * (hh - n) / 12;
            if x < r as usize
                || y < r as usize
                || x + n + r as usize >= hw
                || y + n + r as usize >= hh
            {
                continue;
            }
            // Skip flat (black) blocks: nothing to match.
            let mut v = Vec::new();
            for yy in y..y + n {
                v.extend_from_slice(&a[yy * hw + x..yy * hw + x + n]);
            }
            let m = v.iter().sum::<f32>() / v.len() as f32;
            let sd = (v.iter().map(|p| (p - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt();
            if sd < 6.0 {
                continue;
            }
            let (dx, dy, s) = best_shift(&a, &b, hw, x, y, n, r);
            eprintln!("block {x},{y} sd {sd:.1}: shift {dx},{dy} score {s:.2}");
            if s > 0.6 {
                // Block centres in full-size pixels, raw → JPEG.
                let (cx, cy) = ((x + n / 2) * HALF, (y + n / 2) * HALF);
                pts.push((
                    cx as f64,
                    cy as f64,
                    (cx as f64) + (dx * HALF as isize) as f64,
                    (cy as f64) + (dy * HALF as isize) as f64,
                ));
            }
        }
    }
    println!("{} matched blocks", pts.len());
    let (ox, oy) = (w as f64 / 2.0, h as f64 / 2.0);
    for (name, norm) in [
        ("half diagonal", (ox.hypot(oy))),
        ("half width", ox),
        ("half height", oy),
    ] {
        for inverse in [false, true] {
            // Model: raw radius = s · jpg radius · (1 + k1 r² + k2 r⁴ + k3 r⁶) (or the
            // jpg radius from the raw one). Fit the scale s by least squares.
            let poly = |r: f64| 1.0 + k[0] * r * r + k[1] * r.powi(4) + k[2] * r.powi(6);
            let mut num = 0.0;
            let mut den = 0.0;
            let mut pred = Vec::new();
            for &(rx, ry, jx, jy) in &pts {
                let rr = (rx - ox).hypot(ry - oy);
                let rj = (jx - ox).hypot(jy - oy);
                let (from, to) = if inverse { (rr, rj) } else { (rj, rr) };
                let model = from * poly(from / norm);
                num += model * to;
                den += model * model;
                pred.push((model, to));
            }
            let s = num / den;
            let rms = (pred.iter().map(|(m, t)| (s * m - t).powi(2)).sum::<f64>()
                / pred.len() as f64)
                .sqrt();
            println!(
                "{name:>14} {}: scale {s:.5}, rms {rms:.3} px",
                if inverse {
                    "jpg = f(raw)"
                } else {
                    "raw = f(jpg)"
                }
            );
        }
    }
    // And no distortion at all (only a scale).
    let mut num = 0.0;
    let mut den = 0.0;
    let mut rs = Vec::new();
    for &(rx, ry, jx, jy) in &pts {
        let rr = (rx - ox).hypot(ry - oy);
        let rj = (jx - ox).hypot(jy - oy);
        num += rj * rr;
        den += rj * rj;
        rs.push((rj, rr));
    }
    let s = num / den;
    let rms = (rs.iter().map(|(j, r)| (s * j - r).powi(2)).sum::<f64>() / rs.len() as f64).sqrt();
    println!("   scale only: scale {s:.5}, rms {rms:.3} px");
}
