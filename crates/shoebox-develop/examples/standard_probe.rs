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
//! within +-0.5 EV (all, with compensation, without, and by the camera's
//! dynamic-range processing: Active D-Lighting or DRO on or off, from
//! `styles.csv`), and Smart Lighting and Dehaze as Auto sets them. Auto's
//! whole render (everything `auto::settings` sets: exposure, Smart
//! Lighting, Dehaze, noise reduction, sharpening) is also compared with the
//! JPEG: its median dL and its clipping against the JPEG's, so "a dark
//! exposure that Smart Lighting lifts" is told apart from "dark". A pair
//! that fails is listed as skipped with its reason; the run goes on.
//!
//! Options: `--csv <file>` writes the rows (in order, as they come);
//! `--sheets <dir>` writes PNGs 512 px tall: Standard at the JPEG's
//! exposure | Auto's whole render | the JPEG. `--only <names>` runs only
//! these pairs (comma-separated names as printed, or a file of them, one a
//! line). `--jobs <n>` runs n pairs at once (default 4). `--auto-only
//! <csv>`: Auto alone, for tuning it once the look is settled: each pair's
//! matched exposure, camera JPEG and look columns are taken from an
//! earlier run's CSV (the matched exposure depends on Standard's curve, so
//! only while the look's constants are unchanged); pairs not in it are
//! skipped.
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

    fn from_row(r: [f32; Self::COLS]) -> Self {
        Self {
            dl: r[0],
            span: r[1],
            chroma: [r[2], r[3], r[4], r[5]],
            hue: [r[6], r[7], r[8], r[9]],
            clip_ours: r[10],
            clip_jpeg: r[11],
        }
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
    /// The camera's dynamic-range processing for the JPEG (Active
    /// D-Lighting, else DRO) as `styles.csv` has it; empty when unknown.
    dr: String,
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
    /// Auto's exposure before rounding and clamping.
    exposure_ev: f32,
    scene_ev100: Option<f32>,
    dark_share: f32,
    standard: Side,
    matrix: Side,
    /// Auto's whole render (all of `auto::settings`) against the JPEG.
    auto: Side,
}

impl Pair {
    /// Dynamic-range processing was on for the camera's JPEG.
    fn dr_on(&self) -> bool {
        !self.dr.is_empty() && !self.dr.eq_ignore_ascii_case("off")
    }
}

/// A pair's style (Picture Control or Creative Style) and dynamic-range
/// processing, from `styles.csv`.
#[derive(Clone, Debug, Default)]
struct Style {
    name: String,
    dr: String,
}

/// What an earlier run found for a pair (`--auto-only`): the exposure truth,
/// which camera JPEG passed and the look columns, kept as they were.
#[derive(Clone, Debug)]
struct Prior {
    jpeg_ev_std: f32,
    jpeg_ev_mat: f32,
    embedded: bool,
    lens_matched: bool,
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

/// A look's settings: `profile`, lens corrections on, `ev`, the rest default.
fn look_settings(profile: Profile, ev: f32) -> Settings {
    let mut s = Settings::default();
    s.modules.input_colour.profile = profile;
    s.modules.lens.enabled = true;
    s.modules.exposure.ev = f64::from(ev);
    s
}

/// Render `s` at the proxy's size, 8-bit sRGB; and whether a lens grid was
/// found.
fn render_as(inp: &Input, src: &cpu::Demosaiced, s: &Settings) -> (Rgb8, bool) {
    let o = Options {
        long_edge: Some(LONG_EDGE),
        orientation: inp.orientation,
        target: cpu::Target::Srgb,
    };
    let mut f = cpu::frame(&inp.raw, src, s, &o);
    f.sharp = true;
    let grid = f.lens.is_some();
    (to_rgb8(&cpu::apply_from(src, s, &f, true)), grid)
}

/// Render `profile` (lens corrections on) at the exposure matching `jpeg`'s
/// median; the image as 8-bit sRGB, the exposure and whether a lens grid
/// was found.
fn render(
    inp: &Input,
    src: &cpu::Demosaiced,
    ev_src: &cpu::Demosaiced,
    profile: Profile,
    jpeg: &Rgb8,
) -> (Rgb8, f32, bool) {
    let ev = jpeg_ev(&inp.raw, ev_src, &look_settings(profile, 0.0), jpeg);
    let (img, grid) = render_as(inp, src, &look_settings(profile, ev));
    (img, ev, grid)
}

/// Run one pair; `sheet` receives Standard's render, Auto's and the resized
/// JPEG. With `prior` (`--auto-only`), the look and the exposure truth are
/// the earlier run's and only Auto is measured.
fn run_one(
    name: &str,
    style: &Style,
    inp: &Input,
    jpeg_full: &Rgb8,
    embedded: bool,
    prior: Option<&Prior>,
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
    let looks = match prior {
        Some(p) => {
            // As the earlier run measured it; Standard is rendered again
            // only for a sheet.
            let std_img = sheet.is_some().then(|| {
                let s = look_settings(Profile::Standard, p.jpeg_ev_std);
                centre(&render_as(inp, &src, &s).0, cw, ch)
            });
            Looks {
                standard: p.standard,
                matrix: p.matrix,
                ev_std: p.jpeg_ev_std,
                ev_mat: p.jpeg_ev_mat,
                grid: p.lens_matched,
                std_img,
            }
        }
        None => measure_looks(inp, &src, &jpeg, (w, h), (cw, ch), cropped)?,
    };
    // Auto, on the same source: its exposure, and its whole render.
    let stats = auto::measure(&inp.raw, &src, &inp.shot);
    let base = {
        let mut s = Settings::default();
        s.modules.input_colour.profile = Profile::Standard;
        s
    };
    let a = auto::settings(&base, &stats, inp.iso, src.lens.is_some(), None);
    let auto_ev = a.modules.exposure.ev as f32;
    let (auto_full, _) = render_as(inp, &src, &a);
    if (auto_full.width, auto_full.height) != (w, h) {
        return Err(format!(
            "Auto's render is {}×{}, expected {w}×{h}",
            auto_full.width, auto_full.height
        ));
    }
    let auto_img = centre(&auto_full, cw, ch);
    let auto = compare(&auto_img.px, &jpeg.px, cw as usize, ch as usize);
    if let Some(dir) = sheet {
        let mut panels: Vec<&Rgb8> = looks.std_img.iter().collect();
        panels.extend([&auto_img, &jpeg]);
        write_sheet(dir, name, &panels).map_err(|e| format!("sheet: {e}"))?;
    }
    Ok(Pair {
        name: name.to_string(),
        model: inp.raw.model.clone(),
        style: style.name.clone(),
        group: group_of(&style.name),
        dr: style.dr.clone(),
        ev100: inp.shot.ev100,
        compensation: inp.shot.compensation,
        lens_matched: looks.grid,
        cropped,
        embedded,
        jpeg_ev_std: looks.ev_std,
        jpeg_ev_mat: looks.ev_mat,
        auto_ev,
        auto_err: auto_ev - looks.ev_std,
        smart_lighting: a.modules.smart_lighting.strength as f32,
        dehaze: a.modules.dehaze.amount as f32,
        haze: stats.haze,
        key_ev: stats.key_ev,
        highlights_ev: stats.highlights_ev,
        target_ev: stats.target_ev,
        exposure_ev: stats.exposure_ev,
        scene_ev100: stats.scene_ev100,
        dark_share: stats.dark_share,
        standard: looks.standard,
        matrix: looks.matrix,
        auto,
    })
}

/// Standard's and Matrix's numbers for a pair, at their matched exposures.
struct Looks {
    standard: Side,
    matrix: Side,
    ev_std: f32,
    ev_mat: f32,
    grid: bool,
    /// Standard's render, cut to the JPEG's shape (for a sheet).
    std_img: Option<Rgb8>,
}

/// Render Standard and Matrix at the exposures matching the JPEG and
/// compare them with it. `(w, h)`: the proxy's upright size; `(cw, ch)`:
/// the JPEG's shape within it (`cropped`: another aspect).
fn measure_looks(
    inp: &Input,
    src: &cpu::Demosaiced,
    jpeg: &Rgb8,
    (w, h): (u32, u32),
    (cw, ch): (u32, u32),
    cropped: bool,
) -> Result<Looks, String> {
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
        let grid = cpu::frame(&inp.raw, src, &s, &o).lens;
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
    let ev_src = cropped_src.as_ref().unwrap_or(src);
    let (std_full, ev_std, grid) = render(inp, src, ev_src, Profile::Standard, jpeg);
    let (mat_full, ev_mat, _) = render(inp, src, ev_src, Profile::Matrix, jpeg);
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
    let corr = luma_correlation(&std_img, jpeg);
    if corr < MIN_CORRELATION {
        return Err(format!(
            "no shared structure: luminance correlation {corr:.2} at 48 px (a near-black or featureless frame, or a different photo)"
        ));
    }
    let (w, h) = (cw as usize, ch as usize);
    Ok(Looks {
        standard: compare(&std_img.px, &jpeg.px, w, h),
        matrix: compare(&mat_img.px, &jpeg.px, w, h),
        ev_std,
        ev_mat,
        grid,
        std_img: Some(std_img),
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
    style: &Style,
    inp: &Input,
    candidates: &[(bool, Rgb8)],
    mut notes: Vec<String>,
    prior: Option<&Prior>,
    sheet: Option<&Path>,
) -> Result<Pair, String> {
    for (embedded, jpeg) in candidates {
        match run_one(name, style, inp, jpeg, *embedded, prior, sheet) {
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

/// The images side by side, each fitted to the sheet's height.
fn write_sheet(dir: &Path, name: &str, panels: &[&Rgb8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let fit = |i: &Rgb8| {
        let w = (u64::from(i.width) * u64::from(SHEET_HEIGHT) / u64::from(i.height)).max(1) as u32;
        i.resize(w, SHEET_HEIGHT)
    };
    let fitted: Vec<Rgb8> = panels.iter().map(|i| fit(i)).collect();
    let width = fitted.iter().map(|i| i.width).sum();
    let mut px = Vec::with_capacity((width * SHEET_HEIGHT * 3) as usize);
    for y in 0..SHEET_HEIGHT as usize {
        for i in &fitted {
            px.extend_from_slice(&i.px[y * i.width as usize * 3..][..i.width as usize * 3]);
        }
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
/// the style name (Nikon Picture Control, else Sony Creative Style) and
/// the dynamic-range processing (Active D-Lighting, else DRO).
fn read_styles(dir: &Path) -> BTreeMap<String, Style> {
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
    let (adl, dro) = (col("ActiveD-Lighting"), col("DynamicRangeOptimizer"));
    for l in lines {
        let c = split(l);
        let get = |i: Option<usize>| i.and_then(|i| c.get(i)).filter(|v| !v.is_empty());
        if let Some(style) = get(pc).or(get(cs)) {
            let dr = get(adl).or(get(dro)).cloned().unwrap_or_default();
            out.insert(
                c[f].to_ascii_lowercase(),
                Style {
                    name: style.clone(),
                    dr,
                },
            );
        }
    }
    out
}

fn style_of(styles: &BTreeMap<String, Style>, dir: &Path, raw: &Path, jpg: &Path) -> Style {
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
    Style::default()
}

/// An earlier run's CSV (`--auto-only`): pair name → what it found.
fn read_prior(path: &Path) -> Result<BTreeMap<String, Prior>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next().ok_or("an empty CSV")?.split(',').collect();
    let col = |n: &str| {
        head.iter()
            .position(|h| *h == n)
            .ok_or(format!("no column {n} in {}", path.display()))
    };
    let (name, source, grid) = (col("name")?, col("jpeg_source")?, col("lens_grid")?);
    let (ev_std, ev_mat) = (col("jpeg_ev_standard")?, col("jpeg_ev_matrix")?);
    let side_cols = |look: &str| -> Result<Vec<usize>, String> {
        COLUMNS
            .iter()
            .map(|c| col(&format!("{look}_{}", c.replace(':', "_"))))
            .collect()
    };
    let (std_cols, mat_cols) = (side_cols("standard")?, side_cols("matrix")?);
    let mut out = BTreeMap::new();
    for l in lines {
        let c: Vec<&str> = l.split(',').collect();
        let text = |i: usize| c.get(i).copied().unwrap_or("");
        let num = |i: usize| text(i).parse::<f32>().unwrap_or(f32::NAN);
        let side = |cols: &[usize]| Side::from_row(std::array::from_fn(|k| num(cols[k])));
        out.insert(
            text(name).to_string(),
            Prior {
                jpeg_ev_std: num(ev_std),
                jpeg_ev_mat: num(ev_mat),
                embedded: text(source) == "embedded",
                lens_matched: text(grid) == "true",
                standard: side(&std_cols),
                matrix: side(&mat_cols),
            },
        );
    }
    Ok(out)
}

/// A pair's raw, its camera JPEG candidates (embedded or not) and why earlier ones were dropped.
type Loaded = (Input, Vec<(bool, Rgb8)>, Vec<String>);

/// A pair's inputs from its files. `only`: the one camera JPEG an earlier
/// run used (embedded or not); else the sibling then the NEF's own.
fn load(
    raw_path: &Path,
    jpg: &Path,
    cache: &DngCache,
    converter: Option<&Converter>,
    only: Option<bool>,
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
    let is_nef = Format::from_path(raw_path) == Some(Format::Nef) && only != Some(false);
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
    if only == Some(true) {
        // The earlier run used the NEF's own.
    } else if let (Some(a), Some(b)) = (info.capture_time.as_deref(), jinfo.capture_time.as_deref())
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
    /// Within ±0.5 by the camera's dynamic-range processing (on, off).
    dr_n: [usize; 2],
    within_dr: [f32; 2],
    sl: f32,
    sl_pos: f32,
    dehaze: f32,
    dehaze_pos: f32,
    jpeg_ev: f32,
    /// Auto's whole render against the JPEG: median dL; mean clipped
    /// shares (Auto, Standard at the JPEG's exposure, the JPEG); the share
    /// of pairs where Auto clips more than half a percent of the frame more
    /// than the JPEG.
    whole_dl: f32,
    clip_auto: f32,
    clip_std: f32,
    clip_jpeg: f32,
    clips_more: f32,
}

/// Auto's whole render clips this much more of the frame than the JPEG.
const CLIPS_MORE: f32 = 0.005;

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
    let dr =
        |on: bool| -> Vec<&Pair> { pairs.iter().copied().filter(|p| p.dr_on() == on).collect() };
    let (on, off) = (dr(true), dr(false));
    let avg = |f: fn(&Pair) -> f32| mean(&pairs.iter().map(|p| f(p)).collect::<Vec<_>>());
    AutoRow {
        n: pairs.len(),
        err: med(|p| p.auto_err),
        abs_err: med(|p| p.auto_err.abs()),
        within: share(pairs, ok),
        comp_n: comp.len(),
        within_comp: share(&comp, ok),
        within_plain: share(&plain, ok),
        dr_n: [on.len(), off.len()],
        within_dr: [share(&on, ok), share(&off, ok)],
        sl: med(|p| p.smart_lighting),
        sl_pos: share(pairs, |p| p.smart_lighting > 0.0),
        dehaze: med(|p| p.dehaze),
        dehaze_pos: share(pairs, |p| p.dehaze > 0.0),
        jpeg_ev: med(|p| p.jpeg_ev_std),
        whole_dl: med(|p| p.auto.dl),
        clip_auto: avg(|p| p.auto.clip_ours),
        clip_std: avg(|p| p.standard.clip_ours),
        clip_jpeg: avg(|p| p.auto.clip_jpeg),
        clips_more: share(pairs, |p| p.auto.clip_ours > p.auto.clip_jpeg + CLIPS_MORE),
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
        dr_n: [0, 1].map(|i| rows.iter().map(|r| r.dr_n[i]).sum()),
        within_dr: [m(|r| r.within_dr[0]), m(|r| r.within_dr[1])],
        sl: m(|r| r.sl),
        sl_pos: m(|r| r.sl_pos),
        dehaze: m(|r| r.dehaze),
        dehaze_pos: m(|r| r.dehaze_pos),
        jpeg_ev: m(|r| r.jpeg_ev),
        whole_dl: m(|r| r.whole_dl),
        clip_auto: m(|r| r.clip_auto),
        clip_std: m(|r| r.clip_std),
        clip_jpeg: m(|r| r.clip_jpeg),
        clips_more: m(|r| r.clips_more),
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
        "{label:<34} {:>4}  err med {} |err| med {}  within ±0.5: {} (comp≠0: {} of {}; comp=0: {}; \
         DR on: {} of {}; DR off: {} of {})  jpeg_ev med {}  SL med {} (>0: {})  dehaze med {} (>0: {})",
        a.n,
        f(a.err, 6, 2),
        f(a.abs_err, 5, 2),
        f(a.within * 100.0, 5, 1),
        f(a.within_comp * 100.0, 5, 1),
        a.comp_n,
        f(a.within_plain * 100.0, 5, 1),
        f(a.within_dr[0] * 100.0, 5, 1),
        a.dr_n[0],
        f(a.within_dr[1] * 100.0, 5, 1),
        a.dr_n[1],
        f(a.jpeg_ev, 5, 2),
        f(a.sl, 4, 1),
        f(a.sl_pos * 100.0, 5, 1),
        f(a.dehaze, 4, 1),
        f(a.dehaze_pos * 100.0, 5, 1),
    );
    println!(
        "{:<40} Auto's whole render: dL med {}; clipped (mean %): Auto {}, Standard at the JPEG's ev {}, JPEG {}; \
         pairs where Auto clips {:.1}% more than the JPEG: {}%",
        "",
        f(a.whole_dl, 6, 2),
        f(a.clip_auto * 100.0, 5, 2),
        f(a.clip_std * 100.0, 5, 2),
        f(a.clip_jpeg * 100.0, 5, 2),
        CLIPS_MORE * 100.0,
        f(a.clips_more * 100.0, 5, 1),
    );
}

fn totals(pairs: &[Pair]) {
    let all: Vec<&Pair> = pairs.iter().collect();
    let mut models: BTreeMap<&str, Vec<&Pair>> = BTreeMap::new();
    let mut groups: BTreeMap<&str, Vec<&Pair>> = BTreeMap::new();
    let mut both: BTreeMap<(&str, &str), Vec<&Pair>> = BTreeMap::new();
    // Target styles by camera and dynamic-range processing (on/off).
    let mut by_dr: BTreeMap<(&str, &str), Vec<&Pair>> = BTreeMap::new();
    for p in pairs {
        models.entry(&p.model).or_default().push(p);
        groups.entry(p.group).or_default().push(p);
        both.entry((&p.model, p.group)).or_default().push(p);
        if p.group == "target" {
            let dr = if p.dr_on() { "DR on" } else { "DR off" };
            by_dr.entry((&p.model, dr)).or_default().push(p);
        }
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
    println!("-- target styles per camera model and dynamic-range processing (ADL / DRO)");
    for ((m, d), set) in &by_dr {
        let (s, x) = rows(set);
        print_side(&format!("{m} / {d}"), &s, &x);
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
    println!("-- target styles per camera model and dynamic-range processing (ADL / DRO)");
    for ((m, d), set) in &by_dr {
        print_auto(&format!("{m} / {d}"), &auto_total(set));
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
        "name,model,style,group,dr,ev100,compensation,lens_grid,cropped,jpeg_source,jpeg_ev_standard,jpeg_ev_matrix,auto_ev,auto_err,smart_lighting,dehaze,haze,key_ev,highlights_ev,target_ev,exposure_ev,scene_ev100,dark_share",
    );
    for look in ["standard", "matrix", "auto"] {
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
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        p.name.replace(',', ";"),
        p.model.replace(',', ";"),
        p.style,
        p.group,
        p.dr.replace(',', ";"),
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
        n(p.exposure_ev),
        p.scene_ev100.map_or(String::new(), n),
        n(p.dark_share),
    );
    for s in [&p.standard, &p.matrix, &p.auto] {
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
    let style = Style {
        name: "Standard".into(),
        dr: String::new(),
    };
    let p = run_pair(
        "self-test",
        &style,
        &inp,
        &[(false, jpeg)],
        Vec::new(),
        None,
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
    let (mut csv, mut sheets, mut only, mut auto_only) = (None, None, None, None);
    let mut jobs = 4usize;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--csv" => csv = it.next().map(PathBuf::from),
            "--sheets" => sheets = it.next().map(PathBuf::from),
            "--only" => only = it.next().cloned(),
            "--auto-only" => auto_only = it.next().map(PathBuf::from),
            "--jobs" => jobs = it.next().and_then(|v| v.parse().ok()).unwrap_or(jobs),
            _ => folder = Some(PathBuf::from(a)),
        }
    }
    let Some(dir) = folder else {
        eprintln!(
            "usage: standard_probe <folder> [--csv <file>] [--sheets <dir>] [--only <names|file>] \
             [--jobs <n>] [--auto-only <earlier csv>] | --self-test"
        );
        std::process::exit(2);
    };
    let started = Instant::now();
    let (mut list, mut lone) = find_pairs(&dir);
    let name_of = |raw: &Path| {
        raw.strip_prefix(&dir)
            .unwrap_or(raw)
            .with_extension("")
            .display()
            .to_string()
    };
    if let Some(only) = &only {
        let text = std::fs::read_to_string(only).unwrap_or_else(|_| only.replace(',', "\n"));
        let names: std::collections::BTreeSet<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        list.retain(|(raw, _)| names.contains(name_of(raw).as_str()));
        lone.clear();
    }
    let prior = auto_only.as_ref().map(|p| match read_prior(p) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("--auto-only: {e}");
            std::process::exit(2);
        }
    });
    let styles = read_styles(&dir);
    println!(
        "{} pairs in {} ({} styles read){}",
        list.len(),
        dir.display(),
        styles.len(),
        auto_only.as_ref().map_or(String::new(), |p| format!(
            "; Auto only: the look and the matched exposures are {}'s",
            p.display()
        ))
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
    let (next, work) = (AtomicUsize::new(0), AtomicUsize::new(0));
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
        // Pairs run `jobs` at once; results are reported in the list's order.
        let (tx, rx) = std::sync::mpsc::channel::<(usize, String, Result<Pair, String>)>();
        for _ in 0..jobs.max(1) {
            let tx = tx.clone();
            let (work, list, name_of) = (&work, &list, &name_of);
            let (styles, dir, cache, converter) = (&styles, &dir, &cache, converter.as_ref());
            let (prior, sheets) = (prior.as_ref(), sheets.as_deref());
            scope.spawn(move || {
                loop {
                    let k = work.fetch_add(1, Ordering::Relaxed);
                    let Some((raw, jpg)) = list.get(k) else { break };
                    let name = name_of(raw);
                    let style = style_of(styles, dir, raw, jpg);
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let earlier = match prior {
                            Some(m) => Some(
                                m.get(&name.replace(',', ";"))
                                    .ok_or("not measured in the earlier run")?,
                            ),
                            None => None,
                        };
                        let only = earlier.map(|e| e.embedded);
                        let (inp, candidates, notes) = load(raw, jpg, cache, converter, only)?;
                        run_pair(&name, &style, &inp, &candidates, notes, earlier, sheets)
                    }))
                    .unwrap_or_else(|_| Err("panicked".to_string()));
                    if tx.send((k, name, result)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        let mut pending = BTreeMap::new();
        let mut emit = 0;
        for (k, name, result) in rx {
            pending.insert(k, (name, result));
            while let Some((name, result)) = pending.remove(&emit) {
                emit += 1;
                match result {
                    Ok(p) => {
                        println!(
                            "[{}/{}] {}{} | {} | {} {} {} | ev100 {} comp {:+.2} | jpeg_ev {:+.2} auto {:+.2} (err {:+.2}) SL {:.1} dehaze {:.1} | Std dL {} span {} | Mat dL {} span {} | Auto dL {} clip {:.4} (JPEG {:.4})",
                            emit,
                            list.len(),
                            p.name,
                            if p.embedded { " (embedded JPEG)" } else { "" },
                            p.model,
                            if p.style.is_empty() { "?" } else { &p.style },
                            p.group,
                            if p.dr_on() { "DR on" } else { "DR off" },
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
                            f(p.auto.dl, 5, 1),
                            p.auto.clip_ours,
                            p.auto.clip_jpeg,
                        );
                        if let Some(w) = csv_out.as_mut() {
                            writeln!(w, "{}", csv_row(&p)).unwrap();
                            w.flush().unwrap();
                        }
                        done.push(p);
                    }
                    Err(e) => {
                        println!("[{emit}/{}] {name}: SKIPPED: {e}", list.len());
                        skipped.push((name, e));
                    }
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
