//! The yardstick for Standard and Auto, against camera JPEGs:
//! `cargo run --release -p shoebox-develop --example standard_probe -- <folder> [--csv <file>] [--sheets <dir>]`
//! and `... -- --self-test` (a synthetic pair; prints `ok`).
//!
//! Run it on the tuning set (`~/repos/shoebox-tuning`, APFS clones of raw +
//! JPEG pairs) or another APFS clone, never on the library: it only reads,
//! but the rule is the rule. Camera JPEGs are a yardstick for development
//! only: neither Standard nor Auto reads one at run time.
//!
//! Pairs are a raw (NEF, ARW, DNG) and a JPEG of the same stem in the same
//! folder, found recursively; High efficiency NEFs go through Adobe DNG
//! Converter (`DngCache` in `<temp dir>/shoebox-standard-probe`). If
//! `<folder>/styles.csv` exists (exiftool `-csv` with SourceFile,
//! PictureControlName, CreativeStyle, ...), each pair gets its style:
//! group "target" is Standard or Auto (Nikon Picture Control, Sony Creative
//! Style), "punchy" Landscape, "gentle" Portrait, "other" the rest.
//!
//! Per pair, at a 1024 px proxy (lens corrections on, sRGB):
//!  * the JPEG is decoded upright, resized (area average) to the proxy's
//!    size, and the comparison uses the middle 70% (15%..85% each way; the
//!    camera's distortion correction moves the edges);
//!  * Standard and Matrix are each rendered at the exposure whose median
//!    matches the JPEG's (`profile::jpeg_ev`), so exposure error doesn't
//!    leak into the look; Auto's exposure (`auto::measure` then
//!    `auto::settings`: rounded and clamped) is compared with Standard's;
//!  * both images are 8-bit sRGB after Shoebox's output stage.
//!
//! Metrics (ours against the JPEG, pixel for pixel; every ratio and offset
//! is ours over/minus theirs):
//!  * `dL`: median of L*(ours) - L*(JPEG), CIELAB D65 from linear sRGB.
//!  * `span`: (p95 - p5 of L*(ours)) / (p95 - p5 of L*(JPEG)).
//!  * Bands, by the JPEG pixel's Oklab colour (L, chroma C, hue h in
//!    degrees), first match wins: sky (h 200..275, C >= 0.03, L >= 0.45),
//!    foliage (h 100..170, C >= 0.03), skin (h 25..80, 0.03 <= C <= 0.15,
//!    0.45 <= L <= 0.9), other (C >= 0.02, none of those). A band needs 50
//!    pixels.
//!  * `chroma`: per band, the median over its pixels of C(ours)/C(JPEG).
//!  * `hue`: per band, the circular median of h(ours) - h(JPEG) in degrees
//!    (offsets wrapped to -180..180 about their circular mean, median taken,
//!    mean added back).
//!  * `clip`: the share of pixels with any channel >= 254 of 255, ours and
//!    the JPEG's.
//!
//! Totals: per camera model, per style group, per camera and group, then
//! overall as the mean of per-camera medians (each camera counts equally),
//! for all pairs and for the target styles. Standard and Matrix side by
//! side. Auto: its error against Standard's matched exposure, the shares
//! within +-0.5 EV (all, with compensation, without), and Smart Lighting
//! and Dehaze as Auto sets them. A pair that fails is listed as skipped
//! with its reason; the run goes on. `--csv` writes the rows as they come;
//! `--sheets` writes `ours | JPEG` PNGs 512 px tall (Standard).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use shoebox_decode::raw::RawImage;
use shoebox_decode::{Format, Rgb8, Target};
use shoebox_develop::auto;
use shoebox_develop::cpu::{self, Options};
use shoebox_develop::dng::{Converter, DngCache, needs_dng};
use shoebox_develop::edit::{Profile, Settings};
use shoebox_develop::lens::Shot as LensShot;
use shoebox_develop::profile::jpeg_ev;

const LONG_EDGE: u32 = 1024;
const SHEET_HEIGHT: u32 = 512;
/// Pixels a band needs before its numbers mean anything.
const MIN_BAND: usize = 50;
const BANDS: [&str; 4] = ["sky", "foliage", "skin", "other"];

// ---------------------------------------------------------------- colour

/// 8-bit sRGB → linear.
fn linear_table() -> [f32; 256] {
    std::array::from_fn(|i| cpu::srgb_eotf(i as f32 / 255.0))
}

/// CIELAB L* (D65) of linear sRGB.
fn lab_l(c: [f32; 3]) -> f32 {
    let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let f = if y > 216.0 / 24389.0 {
        y.cbrt()
    } else {
        (24389.0 / 27.0 * y + 16.0) / 116.0
    };
    116.0 * f - 16.0
}

/// Oklab (L, chroma, hue in degrees 0..360) of linear sRGB.
fn oklch(c: [f32; 3]) -> (f32, f32, f32) {
    let l = (0.412_221_46 * c[0] + 0.536_332_55 * c[1] + 0.051_445_995 * c[2]).cbrt();
    let m = (0.211_903_5 * c[0] + 0.680_699_5 * c[1] + 0.107_396_96 * c[2]).cbrt();
    let s = (0.088_302_46 * c[0] + 0.281_718_85 * c[1] + 0.629_978_7 * c[2]).cbrt();
    let ll = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let b = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    let h = b.atan2(a).to_degrees();
    (ll, a.hypot(b), if h < 0.0 { h + 360.0 } else { h })
}

/// Which band a JPEG pixel (Oklab L, C, h) is in; None: too grey.
fn band(l: f32, c: f32, h: f32) -> Option<usize> {
    if (200.0..=275.0).contains(&h) && c >= 0.03 && l >= 0.45 {
        Some(0)
    } else if (100.0..=170.0).contains(&h) && c >= 0.03 {
        Some(1)
    } else if (25.0..=80.0).contains(&h) && (0.03..=0.15).contains(&c) && (0.45..=0.9).contains(&l)
    {
        Some(2)
    } else if c >= 0.02 {
        Some(3)
    } else {
        None
    }
}

// ----------------------------------------------------------------- stats

fn finite(v: &[f32]) -> Vec<f32> {
    v.iter().copied().filter(|x| x.is_finite()).collect()
}

/// The value at quantile `q` of `v` (any order; NaN when empty).
fn quantile(v: &[f32], q: f32) -> f32 {
    let mut v = finite(v);
    if v.is_empty() {
        return f32::NAN;
    }
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * q).round() as usize]
}

fn median(v: &[f32]) -> f32 {
    quantile(v, 0.5)
}

fn mean(v: &[f32]) -> f32 {
    let v = finite(v);
    if v.is_empty() {
        f32::NAN
    } else {
        v.iter().sum::<f32>() / v.len() as f32
    }
}

fn wrap(d: f32) -> f32 {
    let d = d.rem_euclid(360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

/// The median of angle differences (degrees), taken about their circular
/// mean so a cluster across ±180 stays one cluster.
fn circular_median(d: &[f32]) -> f32 {
    let (s, c) = d.iter().fold((0.0f64, 0.0f64), |(s, c), v| {
        let r = f64::from(v.to_radians());
        (s + r.sin(), c + r.cos())
    });
    let centre = s.atan2(c).to_degrees() as f32;
    let dev: Vec<f32> = d.iter().map(|v| wrap(v - centre)).collect();
    wrap(median(&dev) + centre)
}

// --------------------------------------------------------------- metrics

/// One render's numbers against the JPEG's.
#[derive(Clone, Copy, Debug)]
struct Side {
    dl: f32,
    span: f32,
    chroma: [f32; 4],
    hue: [f32; 4],
    clip_ours: f32,
    clip_jpeg: f32,
}

impl Side {
    const COLS: usize = 12;
    fn row(&self) -> [f32; Self::COLS] {
        let mut r = [f32::NAN; Self::COLS];
        r[0] = self.dl;
        r[1] = self.span;
        r[2..6].copy_from_slice(&self.chroma);
        r[6..10].copy_from_slice(&self.hue);
        r[10] = self.clip_ours;
        r[11] = self.clip_jpeg;
        r
    }
}

const COLUMNS: [&str; Side::COLS] = [
    "dL", "span", "chr:sky", "chr:fol", "chr:skin", "chr:oth", "hue:sky", "hue:fol", "hue:skin",
    "hue:oth", "clip", "clipJ",
];

/// Compare two 8-bit sRGB images of one size, over their middle 70%.
fn compare(ours: &[u8], jpeg: &[u8], w: usize, h: usize) -> Side {
    let lin = linear_table();
    let px = |d: &[u8], i: usize| [0, 1, 2].map(|k| lin[usize::from(d[i * 3 + k])]);
    let (mut lo, mut lj) = (Vec::new(), Vec::new());
    let mut ratio: [Vec<f32>; 4] = Default::default();
    let mut hue: [Vec<f32>; 4] = Default::default();
    let (mut clip_o, mut clip_j, mut n) = (0usize, 0usize, 0usize);
    for y in h * 15 / 100..h * 85 / 100 {
        for x in w * 15 / 100..w * 85 / 100 {
            let i = y * w + x;
            n += 1;
            clip_o += usize::from(ours[i * 3..i * 3 + 3].iter().any(|&v| v >= 254));
            clip_j += usize::from(jpeg[i * 3..i * 3 + 3].iter().any(|&v| v >= 254));
            let (po, pj) = (px(ours, i), px(jpeg, i));
            lo.push(lab_l(po));
            lj.push(lab_l(pj));
            let (l, c, hj) = oklch(pj);
            if let Some(b) = band(l, c, hj) {
                let (_, co, ho) = oklch(po);
                ratio[b].push(co / c);
                hue[b].push(wrap(ho - hj));
            }
        }
    }
    let diff: Vec<f32> = lo.iter().zip(&lj).map(|(a, b)| a - b).collect();
    let span = |v: &[f32]| quantile(v, 0.95) - quantile(v, 0.05);
    let n = n.max(1) as f32;
    Side {
        dl: median(&diff),
        span: span(&lo) / span(&lj),
        chroma: std::array::from_fn(|b| {
            if ratio[b].len() >= MIN_BAND {
                median(&ratio[b])
            } else {
                f32::NAN
            }
        }),
        hue: std::array::from_fn(|b| {
            if hue[b].len() >= MIN_BAND {
                circular_median(&hue[b])
            } else {
                f32::NAN
            }
        }),
        clip_ours: clip_o as f32 / n,
        clip_jpeg: clip_j as f32 / n,
    }
}

// ------------------------------------------------------------------ pair

#[derive(Clone, Debug)]
struct Pair {
    name: String,
    model: String,
    style: String,
    group: &'static str,
    ev100: Option<f32>,
    compensation: f32,
    lens_matched: bool,
    /// The JPEG is a crop of the raw's frame (another aspect).
    cropped: bool,
    /// The camera JPEG is the NEF's own (JpgFromRaw), not a sibling file.
    embedded: bool,
    jpeg_ev_std: f32,
    jpeg_ev_mat: f32,
    auto_ev: f32,
    auto_err: f32,
    smart_lighting: f32,
    dehaze: f32,
    haze: f32,
    key_ev: f32,
    highlights_ev: f32,
    target_ev: f32,
    standard: Side,
    matrix: Side,
}

/// Everything about a raw one pair needs besides its pixels.
struct Input {
    raw: RawImage,
    orientation: u16,
    lens: Option<std::sync::Arc<LensShot>>,
    shot: auto::Shot,
    iso: Option<u32>,
}

fn group_of(style: &str) -> &'static str {
    match style.to_ascii_lowercase().as_str() {
        "standard" | "auto" => "target",
        "landscape" => "punchy",
        "portrait" => "gentle",
        _ => "other",
    }
}

fn to_rgb8(img: &cpu::raw::Rgb) -> Rgb8 {
    Rgb8::new(img.width as u32, img.height as u32, cpu::to_u8(img)).expect("an image")
}

/// Render `s` (lens corrections on) at the exposure matching `jpeg`'s
/// median; the image as 8-bit sRGB, the exposure and whether a lens grid
/// was found.
fn render(
    inp: &Input,
    src: &cpu::Demosaiced,
    ev_src: &cpu::Demosaiced,
    profile: Profile,
    jpeg: &Rgb8,
) -> (Rgb8, f32, bool) {
    let mut s = Settings::default();
    s.modules.input_colour.profile = profile;
    s.modules.lens.enabled = true;
    let ev = jpeg_ev(&inp.raw, ev_src, &s, jpeg);
    s.modules.exposure.ev = f64::from(ev);
    let o = Options {
        long_edge: Some(LONG_EDGE),
        orientation: inp.orientation,
        target: cpu::Target::Srgb,
    };
    let mut f = cpu::frame(&inp.raw, src, &s, &o);
    f.sharp = true;
    let grid = f.lens.is_some();
    let img = cpu::apply_from(src, &s, &f, true);
    (to_rgb8(&img), ev, grid)
}

/// Run one pair; `sheet` receives Standard's render and the resized JPEG.
fn run_one(
    name: &str,
    style: &str,
    inp: &Input,
    jpeg_full: &Rgb8,
    embedded: bool,
    sheet: Option<&Path>,
) -> Result<Pair, String> {
    let src =
        cpu::demosaic(&inp.raw, &Default::default(), Some(LONG_EDGE)).with_lens(inp.lens.clone());
    // The proxy's upright size, to resize the JPEG to.
    let (mut w, mut h) = (src.rgb.width as u32, src.rgb.height as u32);
    if inp.orientation >= 5 {
        std::mem::swap(&mut w, &mut h);
    }
    let (jw, jh) = (jpeg_full.width, jpeg_full.height);
    if embedded && (jw < w || jh < h) {
        return Err(format!(
            "the NEF's own JPEG ({jw}×{jh}) is smaller than the proxy ({w}×{h})"
        ));
    }
    let (ja, ra) = (f64::from(jw) / f64::from(jh), f64::from(w) / f64::from(h));
    // A JPEG shot in another aspect (the NEX-3's 16:9) is the middle of the
    // raw's frame: both are cut to the JPEG's shape. A turned one isn't.
    let cropped = (ja / ra - 1.0).abs() > 0.02;
    if cropped && (ja > 1.0) != (ra > 1.0) {
        return Err(format!(
            "shape differs: JPEG {jw}×{jh}, raw proxy {w}×{h} (orientation?)"
        ));
    }
    let (cw, ch) = if !cropped {
        (w, h)
    } else if ja > ra {
        (w, ((f64::from(w) / ja).round() as u32).clamp(1, h))
    } else {
        (((f64::from(h) * ja).round() as u32).clamp(1, w), h)
    };
    let jpeg = if (jw, jh) == (cw, ch) {
        jpeg_full.clone()
    } else {
        resize_linear(jpeg_full, cw, ch)
    };
    // The exposure truth compares like with like: on a crop, over the same
    // middle of the source, with the lens treatment of the full frame (its
    // vignetting gain and fill zoom baked in, as `auto::scene_values`
    // samples them), the grid's positions being the whole frame's.
    let cropped_src = cropped.then(|| {
        let mut s = Settings::default();
        s.modules.input_colour.profile = Profile::Standard;
        s.modules.lens.enabled = true;
        let o = Options {
            long_edge: Some(LONG_EDGE),
            orientation: inp.orientation,
            target: cpu::Target::Srgb,
        };
        let grid = cpu::frame(&inp.raw, &src, &s, &o).lens;
        let (sw, sh) = (src.rgb.width, src.rgb.height);
        let (cx, cy) = if inp.orientation >= 5 {
            (ch as usize, cw as usize)
        } else {
            (cw as usize, ch as usize)
        };
        let (x0, y0) = ((sw - cx) / 2, (sh - cy) / 2);
        let zoom = grid.as_deref().map_or(1.0, |g| g.zoom);
        let (mx, my) = ((sw as f32 - 1.0) / 2.0, (sh as f32 - 1.0) / 2.0);
        let mut rgb = cpu::Rgb::new(cx, cy);
        for y in 0..cy {
            for x in 0..cx {
                let (fx, fy) = ((x0 + x) as f32, (y0 + y) as f32);
                let (sx, sy) = (mx + (fx - mx) / zoom, my + (fy - my) / zoom);
                let p = cpu::lens_sample(&src.rgb, grid.as_deref(), sx, sy).0;
                rgb.data[(y * cx + x) * 3..][..3].copy_from_slice(&p);
            }
        }
        cpu::Demosaiced::new(rgb, src.as_shot, src.referred)
    });
    let ev_src = cropped_src.as_ref().unwrap_or(&src);
    let (std_full, ev_std, grid) = render(inp, &src, ev_src, Profile::Standard, &jpeg);
    let (mat_full, ev_mat, _) = render(inp, &src, ev_src, Profile::Matrix, &jpeg);
    // A black (or white) JPEG's median can't be matched: the search ends at
    // its limit, and the pair says nothing about the look.
    if ev_std.abs() > 7.9 || ev_mat.abs() > 7.9 {
        return Err(format!(
            "no exposure matches the JPEG's median (search limit: {ev_std:+.1} / {ev_mat:+.1}): a black or blown frame"
        ));
    }
    if (std_full.width, std_full.height) != (w, h) {
        return Err(format!(
            "render is {}×{}, expected {w}×{h}",
            std_full.width, std_full.height
        ));
    }
    let (std_img, mat_img) = (centre(&std_full, cw, ch), centre(&mat_full, cw, ch));
    let corr = luma_correlation(&std_img, &jpeg);
    if corr < MIN_CORRELATION {
        return Err(format!(
            "no shared structure: luminance correlation {corr:.2} at 48 px (a near-black or featureless frame, or a different photo)"
        ));
    }
    let (w, h) = (cw as usize, ch as usize);
    let standard = compare(&std_img.px, &jpeg.px, w, h);
    let matrix = compare(&mat_img.px, &jpeg.px, w, h);
    // Auto, on the same source.
    let stats = auto::measure(&inp.raw, &src, &inp.shot);
    let base = {
        let mut s = Settings::default();
        s.modules.input_colour.profile = Profile::Standard;
        s
    };
    let a = auto::settings(&base, &stats, inp.iso, src.lens.is_some(), None);
    let auto_ev = a.modules.exposure.ev as f32;
    if let Some(dir) = sheet {
        write_sheet(dir, name, &std_img, &jpeg).map_err(|e| format!("sheet: {e}"))?;
    }
    Ok(Pair {
        name: name.to_string(),
        model: inp.raw.model.clone(),
        style: style.to_string(),
        group: group_of(style),
        ev100: inp.shot.ev100,
        compensation: inp.shot.compensation,
        lens_matched: grid,
        cropped,
        embedded,
        jpeg_ev_std: ev_std,
        jpeg_ev_mat: ev_mat,
        auto_ev,
        auto_err: auto_ev - ev_std,
        smart_lighting: a.modules.smart_lighting.strength as f32,
        dehaze: a.modules.dehaze.amount as f32,
        haze: stats.haze,
        key_ev: stats.key_ev,
        highlights_ev: stats.highlights_ev,
        target_ev: stats.target_ev,
        standard,
        matrix,
    })
}

/// A real pair's coarse luminance agrees (exposure and tone differ, the
/// picture doesn't); a pair that was renamed apart doesn't.
const MIN_CORRELATION: f32 = 0.5;

/// Pearson correlation of the two images' luminance at 48 px across.
fn luma_correlation(a: &Rgb8, b: &Rgb8) -> f32 {
    let lin = linear_table();
    let w = 48u32.min(a.width);
    let h = (u64::from(a.height) * u64::from(w) / u64::from(a.width)).max(1) as u32;
    let luma = |i: &Rgb8| -> Vec<f32> {
        i.resize(w, h)
            .px
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| {
                0.2126 * lin[usize::from(p[0])]
                    + 0.7152 * lin[usize::from(p[1])]
                    + 0.0722 * lin[usize::from(p[2])]
            })
            .map(cpu::srgb_oetf)
            .collect()
    };
    let (x, y) = (luma(a), luma(b));
    let (mx, my) = (mean(&x), mean(&y));
    let (mut sxy, mut sxx, mut syy) = (0.0f32, 0.0f32, 0.0f32);
    for (p, q) in x.iter().zip(&y) {
        sxy += (p - mx) * (q - my);
        sxx += (p - mx) * (p - mx);
        syy += (q - my) * (q - my);
    }
    sxy / (sxx * syy).sqrt().max(1e-9)
}

/// Area-average resize in linear light (the proxy's own binning is linear;
/// `Rgb8::resize` averages the encoded values, a shade darker on texture).
fn resize_linear(i: &Rgb8, w: u32, h: u32) -> Rgb8 {
    let lin = linear_table();
    let (sw, sh, w, h) = (i.width as usize, i.height as usize, w as usize, h as usize);
    // Source span of output cell `k` of `n` over `len`: (first, last, weights).
    let spans = |len: usize, n: usize| -> Vec<(usize, Vec<f32>)> {
        let scale = len as f64 / n as f64;
        (0..n)
            .map(|k| {
                let (a, b) = (k as f64 * scale, (k + 1) as f64 * scale);
                let (i0, i1) = (a.floor() as usize, (b.ceil() as usize).min(len));
                let ws: Vec<f32> = (i0..i1)
                    .map(|j| ((b.min(j as f64 + 1.0) - a.max(j as f64)).max(0.0) / scale) as f32)
                    .collect();
                (i0, ws)
            })
            .collect()
    };
    let (xs, ys) = (spans(sw, w), spans(sh, h));
    // Horizontal pass: w × sh, linear.
    let mut mid = vec![0.0f32; w * sh * 3];
    for y in 0..sh {
        for (x, (i0, ws)) in xs.iter().enumerate() {
            let mut acc = [0.0f32; 3];
            for (j, wt) in ws.iter().enumerate() {
                for c in 0..3 {
                    acc[c] += wt * lin[usize::from(i.px[(y * sw + i0 + j) * 3 + c])];
                }
            }
            mid[(y * w + x) * 3..][..3].copy_from_slice(&acc);
        }
    }
    let mut px = Vec::with_capacity(w * h * 3);
    for (i0, ws) in &ys {
        for x in 0..w {
            for c in 0..3 {
                let v: f32 = ws
                    .iter()
                    .enumerate()
                    .map(|(j, wt)| wt * mid[((i0 + j) * w + x) * 3 + c])
                    .sum();
                px.push((cpu::srgb_oetf(v.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8);
            }
        }
    }
    Rgb8::new(w as u32, h as u32, px).expect("a resize")
}

/// The middle `w`×`h` of an image.
fn centre(i: &Rgb8, w: u32, h: u32) -> Rgb8 {
    if (i.width, i.height) == (w, h) {
        return i.clone();
    }
    let (x0, y0) = ((i.width - w) / 2, (i.height - h) / 2);
    let mut px = Vec::with_capacity((w * h * 3) as usize);
    for y in y0..y0 + h {
        let at = (y * i.width + x0) as usize * 3;
        px.extend_from_slice(&i.px[at..at + w as usize * 3]);
    }
    Rgb8::new(w, h, px).expect("a crop")
}

/// Run one pair: the sibling JPEG where it is the same photo, else the
/// NEF's own. `notes` are why earlier candidates were dropped.
fn run_pair(
    name: &str,
    style: &str,
    inp: &Input,
    candidates: &[(bool, Rgb8)],
    mut notes: Vec<String>,
    sheet: Option<&Path>,
) -> Result<Pair, String> {
    for (embedded, jpeg) in candidates {
        match run_one(name, style, inp, jpeg, *embedded, sheet) {
            Ok(p) => return Ok(p),
            Err(e) => notes.push(format!(
                "{}: {e}",
                if *embedded {
                    "embedded JPEG"
                } else {
                    "sibling JPEG"
                }
            )),
        }
    }
    Err(notes.join("; "))
}

fn write_sheet(dir: &Path, name: &str, ours: &Rgb8, jpeg: &Rgb8) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let fit = |i: &Rgb8| {
        let w = (u64::from(i.width) * u64::from(SHEET_HEIGHT) / u64::from(i.height)).max(1) as u32;
        i.resize(w, SHEET_HEIGHT)
    };
    let (a, b) = (fit(ours), fit(jpeg));
    let width = a.width + b.width;
    let mut px = Vec::with_capacity((width * SHEET_HEIGHT * 3) as usize);
    for y in 0..SHEET_HEIGHT as usize {
        px.extend_from_slice(&a.px[y * a.width as usize * 3..][..a.width as usize * 3]);
        px.extend_from_slice(&b.px[y * b.width as usize * 3..][..b.width as usize * 3]);
    }
    let f = std::fs::File::create(dir.join(format!("{}.png", name.replace('/', "_"))))?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), width, SHEET_HEIGHT);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header()
        .map_err(std::io::Error::other)?
        .write_image_data(&px)
        .map_err(std::io::Error::other)
}

// ----------------------------------------------------------------- files

fn is_raw(p: &Path) -> bool {
    matches!(ext(p).as_str(), "nef" | "arw" | "dng")
}

fn ext(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// (raw, JPEG) pairs by folder and stem, and the raws with no JPEG.
fn find_pairs(dir: &Path) -> (Vec<(PathBuf, PathBuf)>, Vec<PathBuf>) {
    let mut files = Vec::new();
    walk(dir, &mut files);
    files.sort();
    let key = |p: &Path| {
        (
            p.parent().map(Path::to_path_buf),
            p.file_stem().map(|s| s.to_ascii_lowercase()),
        )
    };
    let jpegs: BTreeMap<_, _> = files
        .iter()
        .filter(|p| matches!(ext(p).as_str(), "jpg" | "jpeg"))
        .map(|p| (key(p), p.clone()))
        .collect();
    let (mut pairs, mut lone) = (Vec::new(), Vec::new());
    for p in files.iter().filter(|p| is_raw(p)) {
        match jpegs.get(&key(p)) {
            Some(j) => pairs.push((p.clone(), j.clone())),
            None => lone.push(p.clone()),
        }
    }
    (pairs, lone)
}

/// `styles.csv`: path (as exiftool wrote it, relative to the folder) →
/// the style name (Nikon Picture Control, else Sony Creative Style).
fn read_styles(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(dir.join("styles.csv")) else {
        return out;
    };
    let mut lines = text.lines();
    let split = |l: &str| -> Vec<String> {
        l.split(',')
            .map(|c| c.trim().trim_matches('"').to_string())
            .collect()
    };
    let Some(head) = lines.next().map(split) else {
        return out;
    };
    let col = |n: &str| head.iter().position(|h| h == n);
    let (Some(f), pc, cs) = (
        col("SourceFile"),
        col("PictureControlName"),
        col("CreativeStyle"),
    ) else {
        return out;
    };
    for l in lines {
        let c = split(l);
        let get = |i: Option<usize>| i.and_then(|i| c.get(i)).filter(|v| !v.is_empty());
        if let Some(style) = get(pc).or(get(cs)) {
            out.insert(c[f].to_ascii_lowercase(), style.clone());
        }
    }
    out
}

fn style_of(styles: &BTreeMap<String, String>, dir: &Path, raw: &Path, jpg: &Path) -> String {
    for p in [raw, jpg] {
        let rel = p
            .strip_prefix(dir)
            .unwrap_or(p)
            .to_string_lossy()
            .to_ascii_lowercase();
        if let Some(s) = styles.get(&rel) {
            return s.clone();
        }
    }
    String::new()
}

/// A pair's raw, its camera JPEG candidates (embedded or not) and why earlier ones were dropped.
type Loaded = (Input, Vec<(bool, Rgb8)>, Vec<String>);

/// A pair's inputs from its files.
fn load(
    raw_path: &Path,
    jpg: &Path,
    cache: &DngCache,
    converter: Option<&Converter>,
) -> Result<Loaded, String> {
    let bytes = std::fs::read(raw_path).map_err(|e| format!("reading the raw: {e}"))?;
    let source = if needs_dng(&bytes) {
        let c = converter.ok_or("a High efficiency NEF and no Adobe DNG Converter")?;
        cache
            .get_or_convert(c, raw_path, &bytes)
            .map_err(|e| format!("DNG conversion: {e}"))?
    } else {
        raw_path.to_path_buf()
    };
    let raw = shoebox_decode::raw::decode_path(&source).map_err(|e| format!("decoding: {e}"))?;
    let info = shoebox_core::exif::read(&bytes);
    let orientation = info
        .orientation
        .or_else(|| shoebox_decode::nef::ifd0_orientation(&bytes).ok().flatten())
        .unwrap_or(1);
    let lens = match (&info.make, &info.model) {
        (Some(make), Some(model)) => Some(std::sync::Arc::new(LensShot {
            make: make.clone(),
            model: model.clone(),
            lens: info.lens.clone().unwrap_or_default(),
            focal: info.focal.unwrap_or(0.0) as f32,
            aperture: info.fnumber.unwrap_or(0.0) as f32,
            distance: shoebox_core::exif::focus_distance(&bytes).unwrap_or(0.0) as f32,
            camera_data: shoebox_decode::nef::lens_data(&bytes),
        })),
        _ => None,
    };
    let shot = auto::Shot {
        ev100: info.ev100().map(|v| v as f32),
        compensation: shoebox_core::exif::exposure_bias(&bytes).unwrap_or(0.0) as f32,
    };
    // The NEF's own largest JPEG: the camera's render, with the Picture
    // Control, turned as the raw is.
    let is_nef = Format::from_path(raw_path) == Some(Format::Nef);
    let embedded = is_nef
        .then(|| shoebox_decode::nef::jpg_from_raw(&bytes))
        .and_then(Result::ok)
        .flatten()
        .and_then(|r| {
            shoebox_decode::render(Format::Jpeg, &bytes[r], None, orientation, Target::Srgb).ok()
        });
    drop(bytes);
    let mut candidates = Vec::new();
    let mut notes = Vec::new();
    let jbytes = std::fs::read(jpg).map_err(|e| format!("reading the JPEG: {e}"))?;
    let jinfo = shoebox_core::exif::read(&jbytes);
    // Two files with one name aren't always one photo (renamed apart, or a
    // second in the same second): the capture times must agree.
    if let (Some(a), Some(b)) = (info.capture_time.as_deref(), jinfo.capture_time.as_deref())
        && a != b
    {
        notes.push(format!(
            "sibling JPEG: not the same photo: raw taken {a}, JPEG {b}"
        ));
    } else {
        let jo = jinfo.orientation.unwrap_or(1);
        match shoebox_decode::render(Format::Jpeg, &jbytes, None, jo, Target::Srgb) {
            Ok(j) => candidates.push((false, j)),
            Err(e) => notes.push(format!("sibling JPEG: decoding: {e}")),
        }
    }
    candidates.extend(embedded.map(|j| (true, j)));
    Ok((
        Input {
            raw,
            orientation,
            lens,
            shot,
            iso: info.iso,
        },
        candidates,
        notes,
    ))
}

// ---------------------------------------------------------------- totals

#[derive(Clone, Copy)]
struct Row {
    n: usize,
    m: [f32; Side::COLS],
}

fn side_total(pairs: &[&Pair], pick: fn(&Pair) -> &Side) -> Row {
    let m = std::array::from_fn(|c| {
        let v: Vec<f32> = pairs.iter().map(|p| pick(p).row()[c]).collect();
        // Hue offsets are small and centred: a plain median.
        median(&v)
    });
    Row { n: pairs.len(), m }
}

fn equal_weight(rows: &[Row]) -> Row {
    Row {
        n: rows.iter().map(|r| r.n).sum(),
        m: std::array::from_fn(|c| mean(&rows.iter().map(|r| r.m[c]).collect::<Vec<_>>())),
    }
}

#[derive(Clone, Copy)]
struct AutoRow {
    n: usize,
    err: f32,
    abs_err: f32,
    within: f32,
    comp_n: usize,
    within_comp: f32,
    within_plain: f32,
    sl: f32,
    sl_pos: f32,
    dehaze: f32,
    dehaze_pos: f32,
    jpeg_ev: f32,
}

fn share(v: &[&Pair], f: impl Fn(&Pair) -> bool) -> f32 {
    if v.is_empty() {
        f32::NAN
    } else {
        v.iter().filter(|p| f(p)).count() as f32 / v.len() as f32
    }
}

fn auto_total(pairs: &[&Pair]) -> AutoRow {
    let med = |f: fn(&Pair) -> f32| median(&pairs.iter().map(|p| f(p)).collect::<Vec<_>>());
    let ok = |p: &Pair| p.auto_err.abs() <= 0.5;
    let comp: Vec<&Pair> = pairs
        .iter()
        .copied()
        .filter(|p| p.compensation != 0.0)
        .collect();
    let plain: Vec<&Pair> = pairs
        .iter()
        .copied()
        .filter(|p| p.compensation == 0.0)
        .collect();
    AutoRow {
        n: pairs.len(),
        err: med(|p| p.auto_err),
        abs_err: med(|p| p.auto_err.abs()),
        within: share(pairs, ok),
        comp_n: comp.len(),
        within_comp: share(&comp, ok),
        within_plain: share(&plain, ok),
        sl: med(|p| p.smart_lighting),
        sl_pos: share(pairs, |p| p.smart_lighting > 0.0),
        dehaze: med(|p| p.dehaze),
        dehaze_pos: share(pairs, |p| p.dehaze > 0.0),
        jpeg_ev: med(|p| p.jpeg_ev_std),
    }
}

fn auto_equal_weight(rows: &[AutoRow]) -> AutoRow {
    let m = |f: fn(&AutoRow) -> f32| mean(&rows.iter().map(f).collect::<Vec<_>>());
    AutoRow {
        n: rows.iter().map(|r| r.n).sum(),
        err: m(|r| r.err),
        abs_err: m(|r| r.abs_err),
        within: m(|r| r.within),
        comp_n: rows.iter().map(|r| r.comp_n).sum(),
        within_comp: m(|r| r.within_comp),
        within_plain: m(|r| r.within_plain),
        sl: m(|r| r.sl),
        sl_pos: m(|r| r.sl_pos),
        dehaze: m(|r| r.dehaze),
        dehaze_pos: m(|r| r.dehaze_pos),
        jpeg_ev: m(|r| r.jpeg_ev),
    }
}

fn f(v: f32, w: usize, d: usize) -> String {
    if v.is_finite() {
        format!("{v:w$.d$}")
    } else {
        format!("{:>w$}", "-")
    }
}

fn print_header() {
    print!("{:<34} {:>4} {:<8}", "", "n", "look");
    for c in COLUMNS {
        print!(" {c:>8}");
    }
    println!();
}

fn print_side(label: &str, std: &Row, mat: &Row) {
    for (look, r) in [("Standard", std), ("Matrix", mat)] {
        print!(
            "{:<34} {:>4} {:<8}",
            if look == "Standard" { label } else { "" },
            r.n,
            look
        );
        for (i, v) in r.m.iter().enumerate() {
            match i {
                0 => print!(" {}", f(*v, 8, 2)),
                1..=5 => print!(" {}", f(*v, 8, 3)),
                6..=9 => print!(" {}", f(*v, 8, 1)),
                _ => print!(" {}", f(*v, 8, 4)),
            }
        }
        println!();
    }
}

fn print_auto(label: &str, a: &AutoRow) {
    println!(
        "{label:<34} {:>4}  err med {} |err| med {}  within ±0.5: {} (comp≠0: {} of {}; comp=0: {})  \
         jpeg_ev med {}  SL med {} (>0: {})  dehaze med {} (>0: {})",
        a.n,
        f(a.err, 6, 2),
        f(a.abs_err, 5, 2),
        f(a.within * 100.0, 5, 1),
        f(a.within_comp * 100.0, 5, 1),
        a.comp_n,
        f(a.within_plain * 100.0, 5, 1),
        f(a.jpeg_ev, 5, 2),
        f(a.sl, 4, 1),
        f(a.sl_pos * 100.0, 5, 1),
        f(a.dehaze, 4, 1),
        f(a.dehaze_pos * 100.0, 5, 1),
    );
}

fn totals(pairs: &[Pair]) {
    let all: Vec<&Pair> = pairs.iter().collect();
    let mut models: BTreeMap<&str, Vec<&Pair>> = BTreeMap::new();
    let mut groups: BTreeMap<&str, Vec<&Pair>> = BTreeMap::new();
    let mut both: BTreeMap<(&str, &str), Vec<&Pair>> = BTreeMap::new();
    for p in pairs {
        models.entry(&p.model).or_default().push(p);
        groups.entry(p.group).or_default().push(p);
        both.entry((&p.model, p.group)).or_default().push(p);
    }
    let rows = |set: &[&Pair]| {
        (
            side_total(set, |p| &p.standard),
            side_total(set, |p| &p.matrix),
        )
    };
    println!("\n== Look: medians of each metric (ours against the JPEG; middle 70%) ==");
    println!(
        "dL: L* difference (ours - JPEG); span: 5-95% L* span ratio; chr:*: chroma ratio by \
         band; hue:*: hue offset, degrees; clip/clipJ: share of pixels with a channel >= 254 \
         (ours / JPEG)"
    );
    print_header();
    println!("-- per camera model");
    for (m, set) in &models {
        let (s, x) = rows(set);
        print_side(m, &s, &x);
    }
    println!("-- per style group");
    for (g, set) in &groups {
        let (s, x) = rows(set);
        print_side(g, &s, &x);
    }
    println!("-- per camera model and style group");
    for ((m, g), set) in &both {
        let (s, x) = rows(set);
        print_side(&format!("{m} / {g}"), &s, &x);
    }
    println!("-- overall: the mean of per-camera medians (each camera counts equally)");
    let overall = |only_target: bool| {
        let (mut s, mut x) = (Vec::new(), Vec::new());
        for (m, set) in &models {
            let set: Vec<&Pair> = set
                .iter()
                .copied()
                .filter(|p| !only_target || p.group == "target")
                .collect();
            let _ = m;
            if !set.is_empty() {
                let (a, b) = rows(&set);
                s.push(a);
                x.push(b);
            }
        }
        (equal_weight(&s), equal_weight(&x))
    };
    let (s, x) = overall(false);
    print_side("all pairs", &s, &x);
    let (s, x) = overall(true);
    print_side("target styles only", &s, &x);

    println!(
        "\n== Auto: exposure against Standard's matched exposure (auto - jpeg_ev), and its Smart Lighting and Dehaze =="
    );
    println!(
        "err in EV; within ±0.5 in % of pairs; SL = Smart Lighting strength; shares of pairs with SL or Dehaze > 0"
    );
    println!("-- per camera model");
    for (m, set) in &models {
        print_auto(m, &auto_total(set));
    }
    println!("-- per style group");
    for (g, set) in &groups {
        print_auto(g, &auto_total(set));
    }
    println!("-- per camera model and style group");
    for ((m, g), set) in &both {
        print_auto(&format!("{m} / {g}"), &auto_total(set));
    }
    println!("-- overall");
    print_auto("all pairs, pooled", &auto_total(&all));
    let per_cam: Vec<AutoRow> = models.values().map(|s| auto_total(s)).collect();
    print_auto("all pairs, cameras equal", &auto_equal_weight(&per_cam));
    let target: Vec<&Pair> = all
        .iter()
        .copied()
        .filter(|p| p.group == "target")
        .collect();
    print_auto("target styles, pooled", &auto_total(&target));
    let per_cam_t: Vec<AutoRow> = models
        .values()
        .map(|s| {
            s.iter()
                .copied()
                .filter(|p| p.group == "target")
                .collect::<Vec<_>>()
        })
        .filter(|s| !s.is_empty())
        .map(|s| auto_total(&s))
        .collect();
    print_auto(
        "target styles, cameras equal",
        &auto_equal_weight(&per_cam_t),
    );
    println!(
        "pairs with a lens grid: {} of {}; JPEG a crop of the frame (compared in its shape): {}",
        pairs.iter().filter(|p| p.lens_matched).count(),
        pairs.len(),
        pairs.iter().filter(|p| p.cropped).count()
    );
    for (m, set) in &models {
        println!(
            "{m}: camera JPEG from the sibling file {}, from the NEF's own JPEG {}",
            set.iter().filter(|p| !p.embedded).count(),
            set.iter().filter(|p| p.embedded).count()
        );
    }
}

// ------------------------------------------------------------------- csv

fn csv_header() -> String {
    let mut h = String::from(
        "name,model,style,group,ev100,compensation,lens_grid,cropped,jpeg_source,jpeg_ev_standard,jpeg_ev_matrix,auto_ev,auto_err,smart_lighting,dehaze,haze,key_ev,highlights_ev,target_ev",
    );
    for look in ["standard", "matrix"] {
        for c in COLUMNS {
            h.push_str(&format!(",{look}_{}", c.replace(':', "_")));
        }
    }
    h
}

fn csv_row(p: &Pair) -> String {
    let n = |v: f32| {
        if v.is_finite() {
            format!("{v:.5}")
        } else {
            String::new()
        }
    };
    let mut r = format!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        p.name.replace(',', ";"),
        p.model.replace(',', ";"),
        p.style,
        p.group,
        p.ev100.map_or(String::new(), n),
        n(p.compensation),
        p.lens_matched,
        p.cropped,
        if p.embedded { "embedded" } else { "sibling" },
        n(p.jpeg_ev_std),
        n(p.jpeg_ev_mat),
        n(p.auto_ev),
        n(p.auto_err),
        n(p.smart_lighting),
        n(p.dehaze),
        n(p.haze),
        n(p.key_ev),
        n(p.highlights_ev),
        n(p.target_ev),
    );
    for s in [&p.standard, &p.matrix] {
        for v in s.row() {
            r.push(',');
            r.push_str(&n(v));
        }
    }
    r
}

// ------------------------------------------------------------- self-test

/// A synthetic scene: hue across, brightness down.
fn self_test() -> Result<(), String> {
    use shoebox_fixtures::Dng;
    let (w, h) = (384u32, 256u32);
    let dng = Dng::new(w, h);
    let range = f32::from(dng.white - dng.black);
    let n = dng.neutral;
    let bytes = dng.write(|x, y| {
        let hue = x as f32 / w as f32 * 6.0;
        let rgb = [
            (hue - 3.0).abs() - 1.0,
            2.0 - (hue - 2.0).abs(),
            2.0 - (hue - 4.0).abs(),
        ]
        .map(|v| 0.25 + 0.75 * v.clamp(0.0, 1.0));
        let level = 0.03 + 0.5 * y as f32 / h as f32;
        let c = usize::from([[0u8, 1], [1, 2]][(y % 2) as usize][(x % 2) as usize]);
        dng.black + (n[c] * rgb[c] * level * range).min(range) as u16
    });
    let raw = shoebox_decode::raw::decode(&bytes).map_err(|e| e.to_string())?;
    let inp = Input {
        raw,
        orientation: 1,
        lens: None,
        shot: auto::Shot::default(),
        iso: Some(100),
    };
    // Its own sRGB render, as the "JPEG".
    let src = cpu::demosaic(&inp.raw, &Default::default(), Some(LONG_EDGE));
    let mut s = Settings::default();
    s.modules.input_colour.profile = Profile::Standard;
    s.modules.lens.enabled = true;
    let o = Options {
        long_edge: Some(LONG_EDGE),
        orientation: 1,
        target: cpu::Target::Srgb,
    };
    let jpeg = to_rgb8(&cpu::render_from(&inp.raw, &src, &s, &o, true));
    let p = run_pair(
        "self-test",
        "Standard",
        &inp,
        &[(false, jpeg)],
        Vec::new(),
        None,
    )?;
    println!(
        "self-test: jpeg_ev {:.3}, dL {:.3}, span {:.3}, chroma {:?}, hue {:?}",
        p.jpeg_ev_std, p.standard.dl, p.standard.span, p.standard.chroma, p.standard.hue
    );
    let mut bad = Vec::new();
    if p.jpeg_ev_std.abs() > 0.05 {
        bad.push(format!("jpeg_ev {} not within 0.05 of 0", p.jpeg_ev_std));
    }
    if (p.standard.span - 1.0).abs() > 0.02 {
        bad.push(format!("span ratio {}", p.standard.span));
    }
    let present = p.standard.chroma.iter().filter(|c| c.is_finite()).count();
    if present == 0 {
        bad.push("no band had pixels".into());
    }
    for (b, c) in p.standard.chroma.iter().enumerate() {
        if c.is_finite() && (c - 1.0).abs() > 0.02 {
            bad.push(format!("{} chroma ratio {c}", BANDS[b]));
        }
    }
    for (b, d) in p.standard.hue.iter().enumerate() {
        if d.is_finite() && d.abs() > 1.0 {
            bad.push(format!("{} hue offset {d}", BANDS[b]));
        }
    }
    // The metrics themselves: a known change moves them as it should.
    let grey: Vec<u8> = (0..64 * 64 * 3)
        .map(|i| 40 + (i / 3 % 64) as u8 * 2)
        .collect();
    let flat: Vec<u8> = grey
        .iter()
        .map(|&v| (128 + (i32::from(v) - 128) / 2) as u8)
        .collect();
    let side = compare(&flat, &grey, 64, 64);
    if !(side.span > 0.4 && side.span < 0.6 && side.dl.is_finite()) {
        bad.push(format!("half the contrast gave span {}", side.span));
    }
    let red: Vec<u8> = (0..64 * 64).flat_map(|_| [200u8, 90, 80]).collect();
    let more: Vec<u8> = (0..64 * 64).flat_map(|_| [230u8, 70, 60]).collect();
    let side = compare(&more, &red, 64, 64);
    let skin = side.chroma[2];
    let other = side.chroma[3];
    if !(skin > 1.1 || other > 1.1) {
        bad.push(format!("more chroma gave {:?}", side.chroma));
    }
    // A cluster across +-180 stays one cluster.
    if (circular_median(&[179.0, -179.0, 178.0]).abs() - 180.0).abs() > 3.0 {
        bad.push("circular median across ±180".into());
    }
    if bad.is_empty() {
        println!("ok");
        Ok(())
    } else {
        Err(bad.join("; "))
    }
}

// ------------------------------------------------------------------ main

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--self-test") {
        if let Err(e) = self_test() {
            eprintln!("FAILED: {e}");
            std::process::exit(1);
        }
        return;
    }
    let mut folder = None;
    let (mut csv, mut sheets) = (None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--csv" => csv = it.next().map(PathBuf::from),
            "--sheets" => sheets = it.next().map(PathBuf::from),
            _ => folder = Some(PathBuf::from(a)),
        }
    }
    let Some(dir) = folder else {
        eprintln!("usage: standard_probe <folder> [--csv <file>] [--sheets <dir>] | --self-test");
        std::process::exit(2);
    };
    let started = Instant::now();
    let (list, lone) = find_pairs(&dir);
    let styles = read_styles(&dir);
    println!(
        "{} pairs in {} ({} styles read)",
        list.len(),
        dir.display(),
        styles.len()
    );
    let cache = DngCache::new(
        &std::env::temp_dir().join("shoebox-standard-probe"),
        1 << 36,
    );
    let converter = Converter::find(None);
    let mut csv_out = csv.as_ref().map(|p| {
        let mut f = std::io::BufWriter::new(std::fs::File::create(p).expect("the CSV"));
        writeln!(f, "{}", csv_header()).unwrap();
        f
    });
    let mut done: Vec<Pair> = Vec::new();
    let mut skipped: Vec<(String, String)> = lone
        .iter()
        .map(|p| {
            (
                p.display().to_string(),
                "no JPEG of the same name".to_string(),
            )
        })
        .collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        // Conversions run ahead on their own threads (the cache runs two
        // at once), in the order the main loop will want them.
        if let Some(c) = converter.as_ref() {
            for _ in 0..2 {
                scope.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((raw, _)) = list.get(i) else { break };
                        if let Ok(bytes) = std::fs::read(raw)
                            && needs_dng(&bytes)
                        {
                            let _ = cache.get_or_convert(c, raw, &bytes);
                        }
                    }
                });
            }
        }
        for (k, (raw, jpg)) in list.iter().enumerate() {
            let name = raw
                .strip_prefix(&dir)
                .unwrap_or(raw)
                .with_extension("")
                .display()
                .to_string();
            let style = style_of(&styles, &dir, raw, jpg);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (inp, candidates, notes) = load(raw, jpg, &cache, converter.as_ref())?;
                run_pair(&name, &style, &inp, &candidates, notes, sheets.as_deref())
            }))
            .unwrap_or_else(|_| Err("panicked".to_string()));
            match result {
                Ok(p) => {
                    println!(
                        "[{}/{}] {}{} | {} | {} {} | ev100 {} comp {:+.2} | jpeg_ev {:+.2} auto {:+.2} (err {:+.2}) SL {:.1} dehaze {:.1} | Std dL {} span {} | Mat dL {} span {}",
                        k + 1,
                        list.len(),
                        p.name,
                        if p.embedded { " (embedded JPEG)" } else { "" },
                        p.model,
                        if p.style.is_empty() { "?" } else { &p.style },
                        p.group,
                        p.ev100.map_or("-".into(), |v| format!("{v:.1}")),
                        p.compensation,
                        p.jpeg_ev_std,
                        p.auto_ev,
                        p.auto_err,
                        p.smart_lighting,
                        p.dehaze,
                        f(p.standard.dl, 5, 1),
                        f(p.standard.span, 5, 2),
                        f(p.matrix.dl, 5, 1),
                        f(p.matrix.span, 5, 2),
                    );
                    if let Some(w) = csv_out.as_mut() {
                        writeln!(w, "{}", csv_row(&p)).unwrap();
                        w.flush().unwrap();
                    }
                    done.push(p);
                }
                Err(e) => {
                    println!("[{}/{}] {name}: SKIPPED: {e}", k + 1, list.len());
                    skipped.push((name, e));
                }
            }
        }
        // Whatever is left to convert isn't wanted.
        next.store(usize::MAX / 2, Ordering::Relaxed);
    });
    totals(&done);
    println!("\n== Skipped: {} ==", skipped.len());
    for (n, why) in &skipped {
        println!("{n}: {why}");
    }
    println!(
        "\n{} pairs measured, {} skipped; elapsed {:.0?}",
        done.len(),
        skipped.len(),
        started.elapsed()
    );
}
