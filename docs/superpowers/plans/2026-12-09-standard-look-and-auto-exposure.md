# Standard Look and Auto Exposure Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make raw photos open punchy and well exposed from the photo alone: a shared, Adobe Color-like **Standard** profile as the raw default, and an Auto exposure from the photo's statistics, scene brightness and exposure compensation, never the camera JPEG.

**Architecture:** Standard is split the way Adobe's profiles are: its contrast is a steeper default slope in the display transform's curve; its colour is an analytic Oklab stage right after the colour matrix (where a DCP's tables run); an output step softly compresses out-of-gamut colours at constant Oklab lightness and hue for every scene-referred render. Auto measures a centre-weighted key, a max-channel clipping budget and the scene's absolute brightness (EV100 from EXIF), adds the photographer's exposure compensation, applies a soft highlight cap, and derives Smart Lighting from the hold-back and the dark share. A development-only yardstick (`standard_probe`) tunes the constants against camera JPEGs from three cameras.

**Tech Stack:** Rust (workspace, toolchain pinned), wgpu/WGSL compute shader, kamadak-exif (in `shoebox-core`), rawler via `shoebox-decode`, egui (app).

**Spec:** `docs/superpowers/specs/2026-12-09-standard-look-and-auto-exposure-design.md` (approved 2026-12-09). Read it before each task; this plan argues from it.

## Global Constraints

- CPU and GPU agree within 1e-4 (`crates/shoebox-develop/tests/gpu.rs`; it skips without an adapter).
- Auto never reads the camera JPEG or any per-camera constant at run time. Camera JPEGs are used only by the yardstick and `examples/camera_match.rs`.
- Standard (tone, colour) applies to scene-referred sources only (`cpu::Referred::Scene`). A finished image (JPEG, TIFF, PNG, HEIC) at default settings still renders exactly as it went in (`tests/cpu.rs::a_finished_image_is_unchanged_by_default`).
- Every Standard constant lives in `crates/shoebox-develop/src/standard.rs` (Auto's in `auto.rs`); the shader reads them from the uniform buffer, never as WGSL literals.
- Settings are stored as differences from code defaults. One user, no migration: old edits re-render with Standard once the default flips (Task 11).
- `thiserror` in libraries, `anyhow` in binaries; no `unwrap()`/`expect()` outside tests and examples' `#![allow]`; no new `unsafe`.
- Before each commit: `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, and the tests the task names. Task 11 runs the full `cargo test`.
- Real photos never enter the repo. The tuning set is `~/repos/shoebox-tuning/` (APFS clones; `manifest.tsv`, `README.md`). Never run anything against the library itself. No licensed editors.
- **Work in a git worktree** (superpowers:using-git-worktrees, `CARGO_INCREMENTAL=0`). The main working tree holds the person's uncommitted changes (`CLAUDE.md`, `app.rs`, `views/crop.rs`, `views/develop.rs`, `views/guided.rs`, `views/look.rs`, `views/mod.rs`, `tests/ui.rs`, `DECISIONS.md`, `EDITING-SPEC.md`, untracked `views/straighten.rs`): never commit, stash, reset or discard them. Several overlap files this plan changes, so ask the person before fast-forwarding main at the end. No push.
- In `crates/shoebox-app/src/views/develop.rs` find code by function name (`profile_choice`, `run_auto`, `first_look`), not line numbers: the person's uncommitted edits shift them.
- Commit messages in the repo's style (`Develop: …`), ending with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **A lens without an aperture.** Manual and adapted lenses record f/0 or no FNumber, and long exposures can lack ExposureTime. `ev100` must be None (not NaN or ±∞), and Auto falls back to mid grey with the compensation still applied. Test in Task 5 (`ev100_is_none_without_a_usable_aperture`) and Task 6 (`a_missing_aperture_falls_back_to_mid_grey`).
2. **A black or blown frame** (lens cap on, a white wall at +5 EV). Percentiles collapse and logs of 0 appear; Auto must stay finite, within −3…+3, with Smart Lighting finite. Test in Task 6 (`degenerate_frames_stay_finite`).
3. **Scene values far above white** (HDR merges, highlight reconstruction, linear DNGs: up to 16× white). Standard's colour stage must stay finite with no gain past its light roll-off. Test in Task 2 (`bright_scene_values_stay_finite_and_ungained`).
4. **Negative channels from the colour matrix** (saturated LEDs, sodium lamps). Standard must never push a channel below the input's own lowest. Test in Task 2 (`no_new_negative_channels`).
5. **A JPEG opened in Develop** after the change. The profile menu stays hidden; neither Standard nor the output gamut step touches it. Covered by `a_finished_image_is_unchanged_by_default` (Task 4 runs it) and Task 8's UI test (`the_profile_menu_offers_standard_for_raws_only`).

---

### Task 1: Standard's tone and the Standard profile

**Files:**
- Create: `crates/shoebox-develop/src/standard.rs`
- Modify: `crates/shoebox-develop/src/lib.rs` (`pub mod standard;`)
- Modify: `crates/shoebox-develop/src/edit.rs` (`Profile::Standard`; `render_hash`, `settings_hash`)
- Modify: `crates/shoebox-develop/src/cpu/mod.rs` (`Curve::new`, `Display::new`, `frame`)
- Test: `crates/shoebox-develop/tests/standard.rs` (new), `crates/shoebox-develop/tests/edit.rs`, `crates/shoebox-develop/tests/cpu.rs` (two existing `Curve::new` calls)

**Interfaces:**
- Produces:
  - `pub const STANDARD_VERSION: u32 = 1;` and `pub const CONTRAST: f64 = 35.0;` in `standard.rs`.
  - `edit::Profile::Standard`, serialised `"standard"`. It is NOT the default yet (Task 11).
  - `cpu::Curve::new(d: &DisplayTransform, base_contrast: f64) -> Curve`: slope `SLOPE · 2^((d.contrast + base_contrast)/100)`.
  - `cpu::Display::new(d: &DisplayTransform, target: Target, standard: bool) -> Display`: `standard` builds the curve with `standard::CONTRAST`.
  - `pub fn standard::active(s: &Settings, referred: cpu::Referred) -> bool`: profile is Standard and the source is scene-referred.

- [ ] **Step 1: Write the failing tests** in `tests/standard.rs`:

```rust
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
    let d = DisplayTransform { contrast: -35.0, ..Default::default() };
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
    // A scene-referred source with Standard: the frame's curve is Standard's.
    // (Build the source as tests/cpu.rs's grey_card raw + cpu::demosaic.)
    let f = cpu::frame(&raw, &src, &standard_settings(), &Options::default());
    assert!((f.display.curve.slope() - Curve::new(&DisplayTransform::default(), standard::CONTRAST).slope()).abs() < 1e-6);
}
```

In `tests/edit.rs`:

```rust
#[test]
fn standard_carries_its_version_into_the_hash() {
    let mut s = Settings::default();
    s.modules.input_colour.profile = Profile::Standard;
    let without = blake3::hash(&serde_json::to_vec(&serde_json::json!({
        "process_version": PROCESS_VERSION, "settings": s.to_value(),
    })).unwrap()).to_hex().to_string();
    assert_ne!(EditDoc::settings_hash(&s), without);
    let mut m = s.clone();
    m.modules.input_colour.profile = Profile::Matrix;
    assert_ne!(EditDoc::settings_hash(&s), EditDoc::settings_hash(&m));
}
```

(If `blake3` isn't a dev-dependency of shoebox-develop, add it; it's already a dependency.)

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p shoebox-develop --test standard --test edit`
Expected: compile errors (`standard` module, `Profile::Standard`, `Curve::new` arity).

- [ ] **Step 3: Implement**
  - `standard.rs`: a module doc comment saying what Standard is (the spec's §1, three lines), `STANDARD_VERSION`, `CONTRAST`, `active`.
  - `Profile::Standard` with a doc comment ("Shoebox's own look, the same for every camera: Standard's curve and colour (see `standard`)").
  - `Curve::new(d, base_contrast)`, and update its two callers in `tests/cpu.rs` to pass `0.0`.
  - `Display::new(d, target, standard)`. `frame()` passes `standard::active(s, src.referred)`; `for_display_referred` and the plain frame near the end of `cpu/mod.rs` (the one built with `DisplayTransform::default()` and `Target::Srgb`) pass `false`. The `Profile` match in `frame()` gets an explicit `Profile::Standard => None` arm for the camera-match look. Gate that look on `Referred::Scene` too (today it's set whatever the source).
  - `render_hash` and `settings_hash`: when `settings.modules.input_colour.profile == Profile::Standard`, add `"standard": STANDARD_VERSION` to the hashed JSON object, beside `process_version`. One private helper serves both.

- [ ] **Step 4: Run and pass**

Run: `cargo test -p shoebox-develop --test standard --test edit --test cpu`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/shoebox-develop/src/standard.rs crates/shoebox-develop/src/lib.rs crates/shoebox-develop/src/edit.rs crates/shoebox-develop/src/cpu/mod.rs crates/shoebox-develop/tests/standard.rs crates/shoebox-develop/tests/edit.rs crates/shoebox-develop/tests/cpu.rs
git commit -m "Develop: the Standard profile's tone curve"
```

---

### Task 2: Standard's colour stage (CPU)

**Files:**
- Modify: `crates/shoebox-develop/src/standard.rs` (`Colour`, its constants)
- Modify: `crates/shoebox-develop/src/cpu/look.rs` (make `smoothstep` and `cbrt` `pub(crate)`)
- Modify: `crates/shoebox-develop/src/cpu/mod.rs` (`Display.standard`, `scene_colour`, `colour_input`, `frame`)
- Modify: `crates/shoebox-develop/src/cpu/layers.rs` (`tone_with`, `shown_upright`)
- Test: `crates/shoebox-develop/tests/standard.rs`

**Interfaces:**
- Consumes: `standard::active` (Task 1).
- Produces:
  - `pub struct standard::Colour` (`Debug, Clone, Copy, PartialEq`) with public fields the GPU packs: `gain: f32, roll: (f32, f32), dark: (f32, f32), light: (f32, f32), skin: (f32, f32, f32), sky: (f32, f32, f32)`, plus the LMS matrices `to_lms`, `from_lms: [[f32; 3]; 3]`.
  - `standard::Colour::new() -> Colour` (from the constants below), and `fn apply(&self, p: [f32; 3]) -> [f32; 3]` on linear Rec.2020.
  - `cpu::Display.standard: Option<standard::Colour>`. It's Some for Standard on scene-referred sources. It sits in `Display` so every reader of the picture as shown has it (masks, AI finders, depth); it runs on scene values right after the colour matrix.
  - `pub fn cpu::scene_colour(d: &Display, colour: &[[f32; 3]; 3], p: [f32; 3]) -> [f32; 3]`: `mul3(colour, p)`, then Standard's colour if any.

Constants (start values, tuned in Task 10):

```rust
pub const GAIN: f32 = 1.5;               // chroma gain for muted colours
pub const ROLL: (f32, f32) = (0.15, 0.6); // relative chroma c/L where the gain rolls off to none
pub const DARK: (f32, f32) = (0.0, 0.25); // Oklab L: gain rises from black
pub const LIGHT: (f32, f32) = (0.9, 1.2); // Oklab L: gain falls to none towards and past white
pub const SKIN: (f32, f32, f32) = (58.0, 25.0, 0.4); // hue centre, half-width (Oklab °), gain kept
pub const SKY: (f32, f32, f32) = (235.0, 40.0, 5.0); // hue centre, half-width, turn towards blue (°)
```

`apply` (both pipes must do exactly this):

```text
lab = Oklab(p) (signed cbrt); L = lab.0; c = |ab|; h = atan2(b, a) in degrees
if c < 1e-7 or L <= 0: return p                       // greys exactly grey
rel      = c / max(L, 1e-4)
coloured = smoothstep(0, 0.08, rel)                    // hue terms fade at grey
window(h; centre, half) = 1 − smoothstep(0, half, |circular h − centre|)
muted    = 1 − smoothstep(ROLL.0, ROLL.1, rel)
tonal    = smoothstep(DARK.0, DARK.1, L) · (1 − smoothstep(LIGHT.0, LIGHT.1, L))
skinkeep = 1 − (1 − SKIN.2) · window(h; SKIN.0, SKIN.1)
c'       = c · (1 + (GAIN − 1) · muted · tonal · skinkeep)
h'       = h + SKY.2 · window(h; SKY.0, SKY.1) · coloured
out(k)   = Rec2020(Oklab(L, ab + k·(ab' − ab)))        // ab' from (c', h')
floor    = min(0, lowest channel of p)
if low(out(1)) >= floor: return out(1)
bisect k in [0, 1], look::GAMUT_STEPS steps, keeping low(out(k)) >= floor; return out(lo)
```

Calibration stays folded into the colour matrix, so it acts before Standard. That matches Adobe's apps, where Calibration adjusts the primaries the profile sees. Record this in DECISIONS in Task 11.

- [ ] **Step 1: Write the failing tests** in `tests/standard.rs`, on `standard::Colour::new()`:

```rust
#[test]
fn greys_stay_exactly_grey() {
    let c = Colour::new();
    for i in 0..200 {
        let v = 0.001 * 1.05f32.powi(i); // 0.001 … ~17
        let out = c.apply([v; 3]);
        let lab = oklab(out);
        assert!(lab[1].abs() < 1e-4 && lab[2].abs() < 1e-4, "{v}: {out:?}");
    }
}

#[test]
fn near_neutrals_barely_turn() {
    // Oklab chroma 0.005–0.02 at L 0.6, every 10° of hue: hue moves ≤ 2.5°.
}

#[test]
fn muted_colours_gain_and_vivid_ones_less() {
    // A muted green (rel ≈ 0.1) gains ≥ 1.35× chroma; a vivid red (rel ≈ 0.5) ≤ 1.15×.
}

#[test]
fn skin_gains_less_than_foliage() {
    // ColorChecker light and dark skin (sRGB 194,150,130 and 115,82,68, linearised,
    // lit and at −2 EV): chroma ratio ≤ 1.25 and hue moves ≤ 1°; foliage
    // (sRGB 87,108,67) gains more than either.
}

#[test]
fn skies_turn_a_little_towards_blue() {
    // An Oklab hue 235° sky: +3…+5°; hue 150° (green): unchanged within 0.1°.
}

#[test]
fn bright_scene_values_stay_finite_and_ungained() {
    // Review focus 3: colours at 1, 4 and 16× white: finite, and above LIGHT.1
    // the chroma ratio is 1 within 1e-3.
}

#[test]
fn no_new_negative_channels() {
    // Review focus 4: inputs with a channel at −0.02 … 0.0 and saturated
    // Rec.2020 primaries: no output channel below min(0, input's lowest) − 1e-6.
}

#[test]
fn the_frame_applies_standard_before_the_look() {
    // cpu::look_input on a Standard frame equals Colour::apply(mul3(colour, px))
    // (within 1e-6) for a scene-referred source with nothing else on; with
    // Profile::Matrix it equals mul3(colour, px).
}

#[test]
fn range_masks_read_standards_colour() {
    // cpu::layers::tone_of(p, &f.colour, &f.display) under Standard reports the
    // relative chroma of scene_colour(…), not of the bare matrix.
}
```

`oklab` is a small test helper (use `cpu::look::oklch` with a `Look::new(&Default::default(), …)`).

- [ ] **Step 2: Run and see them fail**

Run: `cargo test -p shoebox-develop --test standard`
Expected: FAIL (no `Colour`).

- [ ] **Step 3: Implement** `Colour` (lms matrices from `look::lms_matrices()`), `Display.standard` (set in `frame()` from `standard::active`; `None` in `Display::new` and `for_display_referred`), `scene_colour`, and:
  - `colour_input`: after the DCP stage, `if let Some(st) = &f.display.standard { lin = st.apply(lin) }`. Leave the defringe edge samples on `f.colour` alone.
  - `layers::tone_with` and `layers::shown_upright`: use `scene_colour(display, colour, p)` in place of `mul3(colour, p)`.
  - `auto.rs` and `lens_blur`'s depth picture use `shown_upright`/`scene_colour` through these, so they need no change here.

- [ ] **Step 4: Run and pass**

Run: `cargo test -p shoebox-develop --test standard --test cpu --test layers --test look`
Expected: PASS (Matrix stays the default, so the existing tests don't move).

- [ ] **Step 5: Commit** — `git commit -m "Develop: Standard's colour, in Oklab after the colour matrix"`

---

### Task 3: Standard on the GPU

**Files:**
- Modify: `crates/shoebox-develop/src/gpu/mod.rs` (`params`)
- Modify: `crates/shoebox-develop/src/gpu/develop.wgsl` (`Params`, `standard()`, main pass)
- Test: `crates/shoebox-develop/tests/gpu.rs`

**Interfaces:**
- Consumes: `cpu::Display.standard: Option<standard::Colour>` (Task 2).
- Produces: four vec4s appended to the end of `Params` (Rust and WGSL in the same order):
  - `std0`: on (0/1), gain, roll.0, roll.1
  - `std1`: dark.0, dark.1, light.0, light.1
  - `std2`: skin centre, half-width, gain kept, 0
  - `std3`: sky centre, half-width, turn, 0

- [ ] **Step 1: Add parity cases** to `gpu_matches_the_cpu_reference`'s `cases`: `("standard", Profile::Standard)`, `("standard, P3", Standard with `Target::DisplayP3`)`, `("standard, contrast −20", Standard with contrast −20)`, and `("matrix, explicit", Profile::Matrix)`. Add a new test `standard_keeps_greys_grey_on_the_gpu`: a source of random greys (0.0005–8.0), rendered with Standard on the GPU with display off; every output pixel has Oklab |a|, |b| < 1e-4.

- [ ] **Step 2: Run and see them fail**

Run: `cargo test -p shoebox-develop --test gpu`
Expected: FAIL. The "standard" cases differ by more than 1e-4, because the shader has no stage yet.

- [ ] **Step 3: Implement** `fn standard(px: vec3<f32>) -> vec3<f32>` in `develop.wgsl`, following Task 2's algorithm step for step. Use `p.lms0..2`, `p.inv0..2`, `cbrt`, `smooth01`, `rem360` and `grade_rgb`'s Oklab→Rec.2020, with the same bisection count (16 = `look::GAMUT_STEPS`). Call it right after `dcp_stage` when `p.std0.x > 0.5`. Update the shader's header comment (pipeline order) and `params()`.

- [ ] **Step 4: Run and pass**

Run: `cargo test -p shoebox-develop --test gpu`
Expected: PASS, max diff ≤ 1e-4.

- [ ] **Step 5: Commit** — `git commit -m "Develop: Standard's colour on the GPU"`

---

### Task 4: Output gamut compression (CPU and GPU)

**Files:**
- Create: `crates/shoebox-develop/src/cpu/gamut.rs`
- Modify: `crates/shoebox-develop/src/cpu/mod.rs` (`pub mod gamut;`, `Display.gamut`, `display_out`)
- Modify: `crates/shoebox-develop/src/gpu/mod.rs`, `crates/shoebox-develop/src/gpu/develop.wgsl` (`display()`)
- Test: `crates/shoebox-develop/tests/gamut.rs` (new), `crates/shoebox-develop/tests/gpu.rs`, `crates/shoebox-develop/tests/cpu.rs`

**Interfaces:**
- Produces:
  - `pub const KNEE: f32 = 0.9; pub const LIMIT: f32 = 1.5; pub const POWER: f32 = 1.2;` in `gamut.rs`.
  - `pub fn gamut::compress(rec: [f32; 3], to_space: &[[f32; 3]; 3], lms: &([[f32; 3]; 3], [[f32; 3]; 3])) -> ([f32; 3], f32)`: the colour, and `x = c / c_max` before compression (> 1: it was outside).
  - `cpu::Display.gamut: bool`, true from `Display::new` (scene-referred) and false from `for_display_referred`. One vec4 appended to `Params`: `gamut`: on, KNEE, LIMIT, POWER.

Algorithm (both pipes; ACES's reference gamut compression curve applied to Oklab chroma):

```text
lab = Oklab(rec); L, c, h; if c < 1e-6 or L <= 0: return (rec, 0)
upper = max(1, L³)
inside(cc) = rgb = to_space · Rec2020(Oklab(L, cc, h)); low(rgb) >= −1e-4 and high(rgb) <= upper + 1e-4
if inside(c / KNEE): return (rec, <≤ KNEE>)            // within 90% of the boundary: untouched
c_max = bisect in [0, c / KNEE], GAMUT_STEPS steps, largest cc with inside(cc)
x = c / c_max; d = x − KNEE
s = (LIMIT − KNEE) / (((1 − KNEE) / (LIMIT − KNEE))^(−POWER) − 1)^(1/POWER)
x' = KNEE + d / (1 + (d / s)^POWER)^(1/POWER)
return (Rec2020(Oklab(L, x'·c_max, h)), x)
```

Order in `display_out` (and the shader's `display()`), after the outset:
- with soft proofing on, compress to the proof space (`proof.to`). The gamut warning is now `x > 1 + GAMUT_SLACK` from that step, so it still means "this colour was changed". Then the existing proof clamp.
- then compress to the target (`to_target`), then the per-channel clamp as now.
- `Display.gamut == false` skips both compressions (finished images, Review focus 5).

- [ ] **Step 1: Write the failing tests** (`tests/gamut.rs`):

```rust
#[test]
fn colours_well_inside_are_untouched() { /* sRGB mid-saturation colours: output == input within 1e-6 */ }

#[test]
fn out_of_gamut_colours_come_inside_keeping_lightness_and_hue() {
    // Rec.2020 primaries scaled to L 0.5–0.8, compressed to sRGB: every
    // to_target channel in [−1e-4, 1+1e-4]; Oklab L within 1e-4, hue within 0.5°.
}

#[test]
fn a_saturated_sky_gradient_has_no_flat_runs_or_steps() {
    // 256 steps of a scene-referred blue (Oklab hue 255°, chroma 0 → 0.35) through a
    // Standard frame's display_out to 8-bit sRGB and to P3: hue monotone within 1°,
    // no run of > 8 identical 8-bit colours past the knee, and second differences
    // of each channel ≤ 3/255.
}

#[test]
fn a_sunset_orange_keeps_its_hue() {
    // A bright saturated orange (scene Oklab hue 55°, L 0.85): shown hue within 3°
    // of 55° in sRGB, and not blended to white (shown chroma ≥ 0.08).
}

#[test]
fn proofing_flags_only_what_compression_moved() {
    // An in-sRGB colour proofed to sRGB: no flag; a P3-only green: flagged.
}
```

In `tests/gpu.rs`, add cases: `("gamut, sRGB", Standard, saturated synthetic, Target::Srgb)`, `("gamut, proofed to sRGB on P3", …)`, `("matrix, gamut", Matrix, Target::Srgb)`.

- [ ] **Step 2: Run and see them fail**

Run: `cargo test -p shoebox-develop --test gamut --test gpu`
Expected: FAIL.

- [ ] **Step 3: Implement** `gamut.rs` (module doc: why constant Oklab L and h, ACES's curve, the knee), the `display_out` order, `params()` and the shader's matching function (same steps, same bisection count).

- [ ] **Step 4: Run and pass**

Run: `cargo test -p shoebox-develop --test gamut --test gpu --test cpu --test golden`
Expected: gamut, gpu and cpu PASS (`a_finished_image_is_unchanged_by_default` included). Golden renders may now differ where colours left sRGB: look at the failures. Re-bless only if the differences are saturated colours near the boundary (`SHOEBOX_GOLDEN_BLESS=1 cargo test -p shoebox-develop --test golden`), and say so in the commit message.

- [ ] **Step 5: Commit** — `git commit -m "Develop: soft gamut compression at the output, Oklab L and hue kept"`

---

### Task 5: Scene brightness and exposure compensation from EXIF

**Files:**
- Modify: `crates/shoebox-core/src/exif.rs` (`ExifInfo::ev100`, `exposure_bias`)
- Modify: `crates/shoebox-fixtures/src/lib.rs` (`Dng.bias`)
- Test: `crates/shoebox-core/src/exif.rs` (`light_tests`), `crates/shoebox-core/tests/` (a fixture DNG with a bias)

**Interfaces:**
- Produces:
  - `ExifInfo::ev100(&self) -> Option<f64>`: `log2(100) − captured_stops()`, so EV100 = log2(N²/t) − log2(ISO/100); None when any input is missing, zero or not finite.
  - `pub fn exif::exposure_bias(data: &[u8]) -> Option<f64>`: ExposureBiasValue (0x9204, SRational) in EV; None when absent or the denominator is 0.
  - `shoebox_fixtures::Dng.bias: Option<(i32, i32)>`, written as 0x9204 in the Exif IFD when `shot` is Some.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn ev100_of_known_exposures() {
    // f/16, 1/125 s, ISO 100 → log2(256·125) = 14.97 (±0.01); ISO 400 → 12.97.
}

#[test]
fn ev100_is_none_without_a_usable_aperture() {
    // fnumber Some(0.0), fnumber None, exposure "0", iso None: all None (Review focus 1).
}
```

In `crates/shoebox-core/tests/exif.rs` (or the existing EXIF test file):

```rust
#[test]
fn exposure_bias_is_read() {
    let bytes = Dng { bias: Some((-2, 3)), shot: Some(shot()), ..Dng::new(64, 48) }.write(|_, _| 1000);
    assert!((exif::exposure_bias(&bytes).unwrap() + 2.0 / 3.0).abs() < 1e-9);
    assert_eq!(exif::exposure_bias(&Dng { shot: Some(shot()), ..Dng::new(64, 48) }.write(|_, _| 1000)), None);
}
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p shoebox-core exif` (compile errors expected).

- [ ] **Step 3: Implement** both, in the style of `focus_distance`, plus the fixture field (defaults to None, so no existing fixture changes).

- [ ] **Step 4: Run and pass** — `cargo test -p shoebox-core && cargo test -p shoebox-fixtures`

- [ ] **Step 5: Commit** — `git commit -m "EXIF: EV100 and exposure compensation"`

---

### Task 6: Auto exposure from the photo

**Files:**
- Modify: `crates/shoebox-develop/src/auto.rs` (rewrite `Stats`, `measure`, `settings`; remove `profile_for` and the camera JPEG)
- Modify: `crates/shoebox-develop/src/profile.rs` (`jpeg_ev`)
- Modify: `crates/shoebox-develop/Cargo.toml` (dev-dependency `shoebox-core`, path `../shoebox-core`)
- Modify: `crates/shoebox-develop/examples/camera_match.rs`, `crates/shoebox-develop/examples/develop_probe.rs`
- Modify: `crates/shoebox-app/src/develop.rs` (where `auto::measure` is called: drop `camera_jpeg`, build `Shot`)
- Modify: `crates/shoebox-app/src/views/develop.rs` (`run_auto`: drop `profile_for` and the profile assignment)
- Test: `crates/shoebox-develop/tests/auto.rs` (rewrite), `crates/shoebox-develop/tests/merge.rs`

**Interfaces:**
- Consumes: `cpu::scene_colour`, `Display.standard`, `Curve::apply` (Tasks 1–2); `ExifInfo::ev100`, `exif::exposure_bias` (Task 5, app and examples only: shoebox-develop doesn't depend on shoebox-core).
- Produces:

```rust
/// How the photo was taken, from its EXIF (`Default`: nothing known).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shot { pub ev100: Option<f32>, pub compensation: f32 }

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub exposure_ev: f32,        // Auto's exposure (before clamping and rounding)
    pub smart_lighting: f32,     // 0–40 (Task 7; 0 until then)
    pub haze: f32,
    pub key_ev: f32,             // the exposure that puts the key at mid grey
    pub highlights_ev: f32,      // ev_hi: where the clipping budget is reached
    pub target_ev: f32,          // key_ev + brightness bias + compensation
    pub scene_ev100: Option<f32>,// the key's brightness, EV100 (ev100 − key_ev)
    pub dark_share: f32,         // (Task 7)
}
pub fn measure(raw: &RawImage, src: &Demosaiced, shot: &Shot) -> Stats;
pub fn settings(base: &Settings, s: &Stats, iso: Option<u32>, lens: bool, ai_from: Option<u32>) -> Settings; // same signature
pub fn profile::jpeg_ev(raw: &RawImage, src: &Demosaiced, s: &Settings, jpeg: &shoebox_decode::Rgb8) -> f32;
```

`profile::jpeg_ev` is the old `camera_ev` computation moved out of Auto. It takes `s` (with exposure 0) so the profile's curve is the one matched, and returns the exposure slider value at which the median of shown luminance equals the JPEG's median. Only `camera_match` and the yardstick call it.

The rule, in `measure`:
1. Frame from `Settings::default()` with lens corrections on and `profile = Standard` (written explicitly; harmless after Task 11). Read the proxy's small copy through the lens as now, then `scene_colour`.
2. **Key**: `y = luma(lin)`. Weight `w = 1 − 0.5·min(1, r²)` (`r²` = normalised squared distance from the centre; the edges' midpoints are r = 1). Take `log2(max(y, 2^−14))`, keep values between the unweighted 5th and 95th percentiles, and take their weighted mean `k`. `key_ev = log2(MID_GREY) − k`.
3. **Highlights**: `m = max channel of inset·lin`. `m99`, `m999` are the 99th and 99.9th percentiles. `ev_hi = min(solve(curve.apply(m99·2^ev) = CLIP_99), solve(curve.apply(m999·2^ev) = CLIP_999))` over −8…8, or 8 when `m99 ≤ 0`. Start with `CLIP_99 = 0.96`, `CLIP_999 = 0.99`.
4. **Brightness bias**: `scene_ev100 = shot.ev100.map(|e| e − key_ev)`. `dim = 1 − smoothstep(DIM_AT, DIM_FROM, k100)` and `bias = BRIGHT·smoothstep(BRIGHT_FROM, BRIGHT_AT, k100) − DIM·dim`. Both are 0 without EV100. Start with `BRIGHT = 1.0, BRIGHT_FROM = 14.5, BRIGHT_AT = 17.0, DIM = 1.0, DIM_AT = 2.0, DIM_FROM = 7.0`.
5. **Compensation**: weight `1 − EC_EASE_WHEN_DIM·dim` for negative compensation, else 1, with `EC_EASE_WHEN_DIM = 0.0` to start. `target_ev = key_ev + bias + weight·shot.compensation`.
6. **Soft cap**: `hold = min(MAX_HOLD, 0.5·max(0, target_ev − ev_hi))`, `MAX_HOLD = 1.5`; `exposure_ev = target_ev − hold`. The cap only ever lowers exposure.
7. `haze` as now (darkest channel's median against the 99.5th percentile of `y`).
8. Any non-finite result: `exposure_ev = 0`, `smart_lighting = 0`.

`settings`: `exposure.ev = round(clamp(exposure_ev, −3, 3), 0.05)`. `smart_lighting.strength = round(s.smart_lighting, 1)`. Noise reduction, sharpening, dehaze and lens stay as now. The `deep_shadows` rule goes, and `settings` never touches `input_colour`.

App: in the develop thread's prepare (the function that calls `auto::measure`), build the shot from the file's bytes before they're dropped:

```rust
let info = shoebox_core::exif::read(&bytes);
let shot = shoebox_develop::auto::Shot {
    ev100: info.ev100().map(|v| v as f32),
    compensation: shoebox_core::exif::exposure_bias(&bytes).unwrap_or(0.0) as f32,
};
```

Then delete the `camera_jpeg` decode and pass `&shot`. HDR merges carry their reference frame's EXIF, and their data is in the reference's units (`merge::hdr`'s doc), so they need no special case. In `run_auto`, delete `profile_for` and the block that sets `input_colour.profile`.

Examples: `camera_match.rs` uses `profile::jpeg_ev` with `profile = Matrix` set explicitly. `develop_probe.rs`'s `SHOEBOX_AUTO=1` builds `Shot` from the file's EXIF, as the app does, and sets `profile = Matrix` unless `SHOEBOX_EDIT` says otherwise.

- [ ] **Step 1: Write the failing tests** in `tests/auto.rs`. Helpers:
  - `scene(w, h, f: impl Fn(x, y) -> [f32; 3]) -> (RawImage, Demosaiced)`: the raw is `tests/cpu.rs`'s `grey_card(0.2)` (copy the helper); the source is `Demosaiced::new(img, demosaic(&raw, …).as_shot, Referred::Scene)`.
  - `grey() -> f32`: the balanced camera value whose luminance at slider 0 is `MID_GREY`, from `cpu::frame(…).colour` and `look.luma`. Scenes are written in multiples of `grey()`, so their correct exposure is known.

```rust
#[test] fn the_failure_case_sky_over_foliage()            // blue sky (1.4×grey) over green (0.6×grey), nothing near white, ev100 14: |exposure_ev| ≤ 0.3
#[test] fn a_little_white_cloud_doesnt_hold_daylight_dark() // + 2% at 2^2.8×grey: |exposure_ev| ≤ 0.3; with a 2% window at 2^4: ≥ −0.3
#[test] fn two_stops_under_comes_up_two()                   // the sky scene ×¼, ev100 16: 2 ± 0.3
#[test] fn snow_stays_white()                               // textured white at 1×grey in raw (metered grey), ev100 17: exposure_ev ≥ 0.6
#[test] fn night_stays_dark()                               // 99.6% at 0.5×grey, 0.4% lights at 16×grey, ev100 2: exposure_ev ≤ key_ev − 0.7
#[test] fn a_low_key_interior_stays_dark()                  // no highlights, ev100 5: exposure_ev ≤ key_ev − 0.2
#[test] fn a_blown_sky_holds_back_at_most_a_stop_and_a_half() // 40% sky at 8×grey over 60% at 0.25×grey: 0 < target_ev − exposure_ev ≤ 1.5
#[test] fn fog_goes_to_its_key()                            // all within ±0.3 stops of 2×grey, ev100 12: |exposure_ev − key_ev| ≤ 0.3, and settings' dehaze > 0
#[test] fn a_sky_land_sweep_is_continuous()                  // sky share 0…100% in 5% steps: neighbouring exposure_ev differ by ≤ 0.25
#[test] fn without_exif_the_key_goes_to_mid_grey()          // Shot::default(), no highlights: |exposure_ev − key_ev| ≤ 0.05
#[test] fn compensation_is_kept()                           // +1 on the sky scene: (with − without) = 1 ± 0.1; −3 on the night scene: darker than without
#[test] fn a_missing_aperture_falls_back_to_mid_grey()      // Shot { ev100: None, compensation: −0.67 }: |exposure_ev − (key_ev − 0.67)| ≤ 0.05
#[test] fn degenerate_frames_stay_finite()                  // all zeros, all at 64×grey, one NaN-free noise frame: every Stats field finite, settings' exposure within ±3
#[test] fn measured_through_the_lens_correction()            // keep the existing test, on `scene()` and `highlights_ev`
#[test] fn settings_follow_the_stats()                       // the_rules, rewritten: exposure rounded and clamped, smart from the stats, input_colour untouched
#[test] fn ai_denoise_from_iso()                             // unchanged apart from the new Stats
```

In `tests/merge.rs`, the HDR test calls `measure(&raw, &src, &Shot::default())`. Its window is far above white, so the cap still lowers exposure: keep the assertion `(-2.0..0.0)`. Widen it to `(-3.0..0.0)` only if the new rule's clamp makes that correct, and explain in a comment.

- [ ] **Step 2: Run and see them fail** — `cargo test -p shoebox-develop --test auto` (compile errors).

- [ ] **Step 3: Implement** `auto.rs` (rewrite its module doc to describe the new rule), `profile::jpeg_ev`, the examples, and the app's two call sites.

- [ ] **Step 4: Run and pass**

Run: `cargo test -p shoebox-develop --test auto --test merge && cargo build -p shoebox-develop --examples && cargo build -p shoebox-app`
Expected: PASS and builds clean.

- [ ] **Step 5: Commit** — `git commit -m "Develop: Auto exposure from the photo, its scene brightness and compensation"`

---

### Task 7: Smart Lighting where the scene needs it

**Files:**
- Modify: `crates/shoebox-develop/src/auto.rs`
- Test: `crates/shoebox-develop/tests/auto.rs`

**Interfaces:**
- Consumes: Task 6's `Stats`, `hold`, `dim`, `exposure_ev`.
- Produces: `Stats.dark_share` and `Stats.smart_lighting` filled in.

The rule (start constants in `auto.rs`):
- `dark_share`: the centre-weighted share (same weights as the key) of pixels with `curve.apply(y·2^exposure_ev) < DARK_SHOWN` (`0.18`, 2.2-encoded, about L\* 17).
- `smart = SL_MAX · max(smoothstep(0.25, 1.25, hold), smoothstep(0.2, 0.5, dark_share) · (1 − dim) · (1 − smoothstep(0.0, 1.5, −compensation)))`, with `SL_MAX = 40`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn smart_lighting_stays_off_for_an_ordinary_sky()   // the failure-case scene: ≤ 10
#[test] fn smart_lighting_lifts_a_backlit_scene()            // the blown-sky scene: ≥ 30
#[test] fn smart_lighting_leaves_night_alone()               // night scene: 0; and with −3 compensation: 0
#[test] fn smart_lighting_rises_with_deep_shadow_in_daylight() // 50% at 0.06×grey, ev100 13, no highlights: ≥ 20
```

- [ ] **Step 2: Run and see them fail** — `cargo test -p shoebox-develop --test auto smart_lighting`

- [ ] **Step 3: Implement.**

- [ ] **Step 4: Run and pass** — `cargo test -p shoebox-develop --test auto`

- [ ] **Step 5: Commit** — `git commit -m "Develop: Smart Lighting from the highlight hold-back and the dark share"`

---

### Task 8: Standard in the profile menu

**Files:**
- Modify: `crates/shoebox-app/src/views/develop.rs` (`ProfilePick`, `profile_choice`, the code that applies a pick)
- Test: `crates/shoebox-app/tests/ui.rs`

**Interfaces:**
- Consumes: `Profile::Standard` (Task 1).
- Produces: `ProfilePick::Standard`; the history label `"Profile Standard"`.

Menu order: Standard (hover: "Shoebox's own look, the same for every camera"), Matrix (hover: "The camera's colours as measured: neutral, flatter"), Camera match (when there's one), DCPs. The selected-text match gets explicit arms for every `Profile` value: `(Profile::Dcp, None)` shows "Matrix", since that's what renders. There is no `_` fallback.

- [ ] **Step 1: Write the failing UI test** (`tests/ui.rs`, using the helpers `auto_ai_denoise_from_iso` uses):

```rust
#[test]
fn the_profile_menu_offers_standard_for_raws_only() {
    // A fixture DNG and a JPEG. On the DNG: the menu lists "Standard" first;
    // picking Matrix then Standard gives history labels "Profile Matrix",
    // "Profile Standard" and profile == Standard; pressing Auto afterwards
    // leaves profile == Standard (Auto never sets the profile) and Exposure
    // is still dragged as its own step (as the Develop test checks).
    // On the JPEG: no "input-profile" combo box.
}
```

- [ ] **Step 2: Run and see it fail** — `cargo test -p shoebox-app --test ui the_profile_menu_offers_standard_for_raws_only`

- [ ] **Step 3: Implement.**

- [ ] **Step 4: Run and pass** — the same command, then `cargo test -p shoebox-app --test ui develop` (the existing Develop tests).

- [ ] **Step 5: Commit** — `git commit -m "Develop: Standard in the profile menu"`

---

### Task 9: The yardstick

**Files:**
- Create: `crates/shoebox-develop/examples/standard_probe.rs`
- Create (outside the repo): `~/repos/shoebox-tuning/styles.csv`

**Interfaces:**
- Consumes: `auto::measure`, `auto::Shot`, `profile::jpeg_ev`, `cpu::render_from`, `dng::{Converter, DngCache, needs_dng}` (as `camera_match.rs`), `shoebox_core::exif` (dev-dependency).
- Produces: `cargo run --release -p shoebox-develop --example standard_probe -- <folder> [--csv <file>] [--sheets <dir>]`.

Behaviour:
- Pairs: raw (NEF, ARW, DNG) + JPEG of the same stem, found recursively. HE NEFs go through `DngCache` in `std::env::temp_dir()/shoebox-standard-probe`.
- Styles: if `<folder>/styles.csv` exists (exiftool's `-csv` with SourceFile, PictureControlName, CreativeStyle, ActiveD-Lighting, DynamicRangeOptimizer), each pair gets its style. Group "target" is Nikon Standard/Auto and Sony Standard; "punchy" is Landscape; "gentle" is Portrait.
- Per pair:
  - Proxy at long edge 1024. The JPEG is decoded and resized to the proxy's size; the comparison uses the middle 70%.
  - The `Shot` comes from the raw's EXIF.
  - Standard at `jpeg_ev` (lens corrections on, `Target::Srgb`) and Matrix at its own `jpeg_ev`.
  - Auto's EV is `round(clamp(measure(…).exposure_ev))`, and Auto's error is `auto − jpeg_ev (Standard)`.
- Metrics, on paired pixels:
  - CIELAB L: the median difference and the 5–95% span ratio.
  - Per band, chosen by the JPEG pixel's Oklab colour: sky (h 200–275°, C ≥ 0.03, L ≥ 0.45), foliage (h 100–170°, C ≥ 0.03), skin (h 25–80°, 0.03 ≤ C ≤ 0.15, 0.45 ≤ L ≤ 0.9), other (C ≥ 0.02). Each band reports the median chroma ratio and the circular median hue offset.
  - The clipped share: any channel ≥ 254/255, ours and the JPEG's.
- Output:
  - One line per pair. Totals per camera model and per style group, then overall as the mean of per-camera medians (each camera counts equally).
  - Auto's share of pairs within ±0.5 EV, overall and for pairs with compensation ≠ 0.
  - Every total for Standard and for Matrix side by side.
- `--csv` writes the per-pair rows. `--sheets` writes ours | JPEG PNGs (512 px tall) for looking at.
- The module doc says: run on the tuning set or another APFS clone, never the library; camera JPEGs are a yardstick for development only.

- [ ] **Step 1: Make the styles file** (reads the clones only):

```bash
cd ~/repos/shoebox-tuning && exiftool -q -q -csv -PictureControlName -CreativeStyle -ActiveD-Lighting -DynamicRangeOptimizer -ExposureCompensation zf d3200 nex3 > styles.csv && wc -l styles.csv
```
Expected: 446 lines (a header and 445 raws; exiftool lists the JPEGs too, so filter to raws if needed).

- [ ] **Step 2: Write the example**, with a `#[cfg(test)]`-free self-check: `standard_probe --self-test` renders a synthetic pair from `shoebox_fixtures::Dng` and its own sRGB render as "JPEG". It asserts `jpeg_ev ≈ 0`, span ratio 1 ± 0.02 and chroma ratio 1 ± 0.02 for the Standard column.

- [ ] **Step 3: Run the self-check** — `cargo run --release -p shoebox-develop --example standard_probe -- --self-test`. Expected: `ok`.

- [ ] **Step 4: Run it on the tuning set and keep the baseline**

```bash
cargo run --release -p shoebox-develop --example standard_probe -- ~/repos/shoebox-tuning --csv /private/tmp/<scratch>/baseline.csv | tee /private/tmp/<scratch>/baseline.txt
```
Expected: every pair processed or listed as skipped with a reason. The Standard and Matrix totals are printed.

- [ ] **Step 5: Commit** (the example only) — `git commit -m "Develop: standard_probe, the yardstick against camera JPEGs"`

---

### Task 10: Tune Standard and Auto on the tuning set

**Files:**
- Modify: `crates/shoebox-develop/src/standard.rs`, `crates/shoebox-develop/src/auto.rs`, `crates/shoebox-develop/src/cpu/gamut.rs` (constants only)

The acceptance targets, from the spec's §5. Judge them on the "target" style group, overall and per camera:
- Auto's EV error within ±0.5 in at least 80% of pairs, also reported for the 99 pairs with compensation.
- The L span ratio median and the sky and foliage chroma ratio medians between 0.9 and 1.15.
- No camera model far off when the others are close (more than 0.15 outside the band).
- The sky's hue offset: a SKY turn > 0 stays only if both the Nikons and the Sony move towards the JPEG with it. The same rule decides a green nudge, which is added only if they agree.
- The Matrix column doesn't move, apart from the gamut step.

Remember that Active D-Lighting is on for 201 Z f pairs: their JPEGs' shadows are lifted, so judge the Z f's span on its ADL-off pairs.

- [ ] **Step 1:** Change one group of constants at a time, in this order: curve contrast, chroma gain and roll-offs, skin, sky; then Auto's clipping budget, brightness bias, compensation ease, and Smart Lighting. Re-run the probe after each change and keep a log of constant → totals in the scratch folder.
- [ ] **Step 2:** Look at `--sheets` for 20 pairs: 5 skies, 5 skin, 5 night or snow, 5 backlit. Note any casts, banding or flat blues.
- [ ] **Step 3:** Run `cargo test -p shoebox-develop --test standard --test auto --test gamut --test gpu`. Expected: PASS. If a test fails because a tuned constant moved a start-value expectation (rather than an outcome the spec fixes), change the test's number and give the reason in the commit message. Never change the spec's outcomes: greys grey, skin bounds, Auto's synthetic scenes.
- [ ] **Step 4:** Write the final totals into the commit message: Standard and Matrix, per camera, and Auto's share within ±0.5.
- [ ] **Step 5: Commit** — `git commit -m "Develop: Standard and Auto tuned on three cameras' pairs"`

If a target can't be met, stop after Step 4. Report which target is missed and by how much, and the best constants found. Don't push past the spec's anti-goals to hit a number.

---

### Task 11: Standard becomes the default; docs

**Files:**
- Modify: `crates/shoebox-develop/src/edit.rs` (`InputColour::default`: `Profile::Standard`)
- Modify: tests that assume Matrix: `crates/shoebox-develop/tests/dcp.rs` (`identity_tables_render_as_the_matrix`: its `matrix` baseline sets `Profile::Matrix`), and any others the full run shows
- Re-bless: `crates/shoebox-develop/tests/golden/`
- Modify: `docs/EDITING-SPEC.md`, `docs/DECISIONS.md`, `docs/OPEN-ITEMS.md`, `docs/MANUAL-CHECKS.md`, `CLAUDE.md`, `crates/shoebox-develop/src/profile.rs` (its look-slot wording)

- [ ] **Step 1: Write the failing test** (`tests/standard.rs`):

```rust
#[test]
fn raws_open_in_standard() {
    assert_eq!(Settings::default().modules.input_colour.profile, Profile::Standard);
    // Pruned settings leave it out, and the hash still carries STANDARD_VERSION.
    assert!(Settings::default().to_value().get("modules").is_none());
}
```

- [ ] **Step 2: Run and see it fail** — `cargo test -p shoebox-develop --test standard raws_open_in_standard`

- [ ] **Step 3: Flip the default** and run `cargo test --workspace`. For each failure, decide:
  - The test is about the matrix: set `Profile::Matrix` explicitly.
  - The test is about a default render: update the expectation and say why in a comment.
  - Goldens: re-bless (`SHOEBOX_GOLDEN_BLESS=1 cargo test -p shoebox-develop --test golden`) and look at every changed PNG.
  - UI snapshots aren't compared: look at Develop's with `SHOEBOX_UI_SNAPSHOTS=<scratch>`.
  - `tests/cpu.rs::a_finished_image_is_unchanged_by_default` must pass unchanged.

- [ ] **Step 4: Docs**
  - `EDITING-SPEC.md`:
    - Colour science: Standard is the default (shared, Adobe Color-like), Matrix the neutral option, Camera match optional; level 1's "base look curve" now means Standard.
    - Module table: row 2 adds Standard, row 3 is the new Auto rule, and the output row adds gamut compression.
    - Auto table: Input colour is left as it is; Exposure comes from the photo, how bright the scene was and the photographer's exposure compensation; Smart Lighting only where needed.
    - Say that this replaces the camera-JPEG nudge and the 99.5th-percentile rule.
  - `DECISIONS.md`, new entry "Standard look and Auto exposure from the photo (2026-12-09)":
    - the why and the measurements (from the spec), and the split: tone in the curve, colour scene-referred, gamut at the output;
    - calibration acting before Standard;
    - the default change re-rendering existing edits (one user, no migration), and exports and pushes of edited raws showing stale, as do JPEG edits (once);
    - AI masks re-run once, `.cube` looks stacking on Standard, and old presets carrying Matrix;
    - the tuned constants with Task 10's totals.
    - Amend "Camera match profiles" ("Auto picks it then" no longer holds), and fix its look-slot wording: the slot is before the outset, in the inset basis. Fix the same wording in `profile.rs`'s module doc.
  - `OPEN-ITEMS.md`:
    - Update "Auto's rules", "Baseline exposure" and the DCP note on Auto's tuning.
    - Add: face- or subject-aware exposure; an Amount for Standard if it's wanted; a green nudge if the cameras disagreed in Task 10; the compensation ease at night if Task 10 left it at 0.
  - `MANUAL-CHECKS.md`, Develop: colour: "Standard and Auto on varied raws": 30 varied raws from more than one camera, including snow or beach, a night scene, a backlit portrait and a clear sky. It passes when Auto needs only small exposure moves and Standard looks like a good camera JPEG, with no casts, banding or flat blues in an sRGB export.
  - `CLAUDE.md`, the shoebox-develop line: the `standard` module (Standard's curve and colour stage), `cpu::gamut` (output gamut compression), and `examples/standard_probe.rs`.

- [ ] **Step 5: Run everything**

Run: `cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test`
Expected: all PASS.

- [ ] **Step 6: Commit** — `git commit -m "Develop: raws open in Standard; docs"`

- [ ] **Step 7: Hand back.** Tell the person:
  - the final yardstick totals;
  - that the manual check is in MANUAL-CHECKS;
  - that main isn't fast-forwarded yet because the branch overlaps their uncommitted files. Ask how they want it brought in.
