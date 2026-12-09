# Standard look and Auto exposure from the photo

Date: 2026-12-09. Status: design, awaiting approval. Reviewed once
(builder, codebase-fit and colour-science reviews); their findings and the
person's answers are folded in.

## Why

A Z f NEF opened in Develop looks washed out beside the camera's own JPEG
(which is what the library shows: the NEF's embedded preview). Measured on
one real Z f pair (a clear sky, f/16,
1/125 s, ISO 100), in CIELAB on the middle 70% of the frame:

| | Median L | L at 5% | L span 5–95% | Sky chroma | Foliage chroma |
|---|---|---|---|---|---|
| Camera JPEG | 51.6 | 25.8 | 41 | 52 | 24 |
| Auto today (+1.35 EV, Smart Lighting 25) | 60.8 | 42.6 | 31 | 35 | 18 |
| Matrix at +0.7 EV (no Auto) | 52.1 | 32.4 | 32 | 32 | 16 |

Two causes:

1. **Auto's exposure.** `auto::settings` goes halfway between the
   highlight rule (99.5th percentile at 0.95 shown: +2.68, clamped to +2.0)
   and the camera JPEG's median (+0.69). On a scene with nothing near white
   the highlight rule overshoots, and Smart Lighting 25 lifts the darks.
2. **The look.** The matrix plus the display transform is deliberately
   neutral: about 60% of the JPEG's chroma and about 75% of its contrast.
   The JPEG's sky is also bluer (14° in CIELAB, on one Nikon pair; partly
   Nikon's taste and partly CIELAB's bent blues, so it is a hint, not a
   target).

The person wants Auto to give the best result **from the photo alone**:
the camera JPEG may be wrong, and a new camera must not need changes to
Shoebox. They chose a punchy default, like Adobe Color: one shared look,
the same for every camera, with camera-JPEG matching (Camera match) left
as an option.

The commercial editors split it this way (from memory, not re-checked):
per-camera colorimetric calibration (Shoebox: rawler's matrices, i.e.
Adobe's), one shared look on top (Adobe Color, DxO Natural), camera-JPEG
looks as an option (Adobe's Camera Matching), exposure from the image.
Adobe's profiles put hue and saturation in scene-referred space (the DCP
LookTable) and contrast in the tone curve; Standard follows that split.

## Goals

- **Standard**, a built-in look: camera-JPEG-like punch (contrast,
  saturation, deep blue skies, rich greens), the same for every camera.
- Standard is the default for raw (scene-referred) photos, so the
  Original view, Auto, presets and the Auto-off setting all start from it.
- **Auto exposure from the photo**: its pixels, its recorded shutter,
  aperture and ISO (how bright the scene was), and the photographer's
  exposure compensation, kept as intent and left editable. Never the
  camera JPEG, never a per-camera constant.
- **Smart Lighting only where the scene needs it**, so ordinary scenes keep
  their contrast.
- **Colours that don't clip flat** on screen (P3) or in sRGB exports.
- A **yardstick tool** that measures Standard and Auto against camera JPEGs
  from any camera, used only during development, to tune and to catch
  regressions.

## Non-goals

- Per-camera tuning of Standard.
- A learned Auto (EDITING-SPEC's Phase 4 "learning your taste" stays the
  path to that; it may later replace the exposure rule).
- Face- or subject-aware exposure (OPEN-ITEMS).
- An Amount slider for Standard. Contrast at 0 means Standard's contrast;
  Vibrance and Saturation adjust on top.
- Standard for JPEG, HEIC and other display-referred photos: they're
  already rendered.

## Anti-goals (failures even if it "works")

- A look that only looks right on Nikon files.
- Any tint on neutrals, including greys between any sample points.
- Banding or posterisation in smooth skies; clipped, flat saturated blues,
  in sRGB exports as well as on screen.
- Orange or red skin, in light or shadow.
- Auto reading the camera JPEG, or any camera-specific constant.
- Night scenes brightened to grey; snow and white sand made grey; ordinary
  daylight scenes held dark by a few white clouds or a window.
- Frames of one burst getting exposures that jump.

## Constraints

- `docs/EDITING-SPEC.md` changes (Docs below): its Auto table says
  exposure is "nudged towards the camera JPEG's brightness" and input
  colour is "Camera match profile, falling back to the matrix"; the module
  table says the profile is "matrix or DCP" and Auto "targets the 99.5th
  percentile". This design replaces those, and says so.
- CPU and GPU must agree within 1e-4 (`tests/gpu.rs`). Standard adds GPU
  code (unlike the first draft, which had none).
- Edits store settings as differences from code defaults, so changing the
  default profile changes how existing edits render. One user, no
  migration (memory: sole user, no compat); record it in DECISIONS. Auto's
  numbers in old edits are kept as they are.
- Never test against licensed editors; judge by the camera JPEG as a
  yardstick, measurement and the person's eye.
- Real files only in scratch folders or the gitignored
  `tests/fixtures/real/`, via APFS clones. The tuning set (below) is in
  `~/repos/shoebox-tuning/`, outside the repo: `tests/real_fixtures.rs`
  scans `tests/fixtures/real/` recursively, so 900 more files there would
  slow every `cargo test`.

## Approaches

**The look** (chosen: A, parametric; its placement revised after review)

- **A. A parametric look (chosen).** A handful of named constants
  (contrast, chroma gain with roll-offs, skin protection, hue nudges).
  Few parameters can't learn one camera's quirks, and they're readable and
  tunable. The first draft baked them into a 3D table in Camera match's
  slot (after the display transform). Review showed why that's wrong:
  highlights compressed twice, Whites and Blacks pushing against a curve
  they can't reach, range masks reading brightness that isn't what's
  shown, the user's colour sliders boosted again after the fact, greys
  tinted between table nodes, and gamut handling in the wrong space. So
  the parameters go where each belongs: tone in the display transform's
  curve, colour in a scene-referred stage, gamut at the output.
- B. One table fitted from many cameras' raw+JPEG pairs with the existing
  `camera_match` fitter. Data-driven, but most pairs are Z f, so it would
  be a Nikon look by another name.
- C. An existing open look (darktable's colourfulness preset and similar).
  Cheap, but not built to Adobe Color's punch; same tuning anyway.

**Exposure** (chosen: 1)

- **1. A statistics rule (chosen):** the photo's typical brightness to a
  target that depends on how bright the scene really was, with a soft
  highlight cap.
- 2. A learned model (Lightroom's way): needs training data that doesn't
  exist yet (the person's own edits). Later, Phase 4.

## Design

### 1. Standard

`edit::Profile::Standard`, a new variant and the **code default** for
`InputColour::profile` (replacing `Matrix`). It applies to scene-referred
sources only. Matrix, Camera match and DCPs stay as alternatives, not
stacked on Standard.

**a. Tone, in the display transform's curve.** For Standard,
`Display::new` builds the curve with a steeper default midtone slope (the
measured span gap, 1.28×, is about Contrast +35, `2^(c/100)`), and if the
yardstick wants it a slightly deeper toe. The Contrast slider stays an
offset from that default (0 = Standard's contrast). Mid grey, the white
point, Whites/Blacks, range masks (which read `shape()`) and Auto's
`shown` all follow automatically. Constants in a new
`crates/shoebox-develop/src/standard.rs`.

**b. Colour, a scene-referred stage right after the colour matrix**,
before the person's colour tools (calibration, Vibrance/Saturation/HSL,
Point Color, grading), where a DCP's LookTable runs. Analytic in Oklab on
both pipes (the shader already does Oklab for HSL and grading), not a
table:

- a chroma gain (start near 1.5×), vibrance-like: rolled off for colours
  already near the gamut boundary (relative chroma, as `look.rs`'s HSL
  does) and towards black and white, with a gamut hold as `look.rs` has;
- less gain in skin hues, light and shadow;
- a blue–cyan nudge towards blue, starting near 5° in Oklab in a wide,
  smooth band, applied only if pairs from more than one camera agree (the
  same rule for greens);
- every hue-dependent term fades smoothly to nothing as chroma goes to 0
  (as `look.rs:451`, `smoothstep(0, 0.08, rel)`), so greys stay exactly
  grey and near-neutrals barely move.

Pickers and colour-range masks sample after this stage, so what they pick
matches what's shown.

**c. Gamut, at the output, for every render.** After the outset and before
the per-channel clamp (`display_out`, `develop.wgsl` at the matching
point), a soft chroma compression at constant Oklab L and hue towards the
**target's** gamut (P3 on screen, the chosen space on export). Matrix and
Camera match renders gain it too (only colours outside the target move).
The builder places it relative to soft proofing so the gamut warning still
means "this colour was changed".

### 2. Auto exposure (`crates/shoebox-develop/src/auto.rs`)

- `measure` drops the camera JPEG: no `camera_jpeg` argument and no
  `Stats::camera_ev`. The app's embedded-JPEG decode in `develop.rs`
  (~961–965) is only for Auto, so it goes; preview jobs get faster.
  Optionally measure only when preparing for Develop, not for preview
  jobs.
- Measured on the proxy as now (as-shot white balance, lens corrections
  on), through **Standard's curve** (the render Auto produces).
  `BASELINE_EV` stays for renders without Auto; Auto's numbers are
  relative to it.
- **Key:** a trimmed (5th–95th percentile), centre-weighted log-average of
  luminance (weights falling to about half at the edges). It moves smoothly
  where a median jumps between sky and land.
- **Highlights:** measured on the brightest channel after the inset (what
  the display transform compresses), not luminance, with a clipping
  budget (for example the 99th percentile at about 0.97 shown and the
  99.9th at 1.0). That gives `ev_hi`.
- **Target, by how bright the scene was:**
  the scene's absolute brightness, from shutter, aperture and ISO
  (EV100 = log2(N²/t) − log2(ISO/100); `exif.rs::captured_stops`
  already computes log2(t·ISO/N²)) plus where the key sits in the raw.
  Around ordinary daylight and lit interiors, the key goes to mid grey.
  Much brighter (sunlit snow or sand), the key goes brighter, towards
  `ev_hi`. Dim (blue hour, night, candlelight), the key goes darker. The
  mapping is smooth, with no thresholds that make bursts jump. The
  absolute estimate is off by up to about ±0.5–1 EV between cameras (ISO
  calibration). That's acceptable because the mapping is gentle; a DNG's
  BaselineExposure corrects it where present. Without EXIF (scans, files
  missing it), the target is mid grey.
- **Soft highlight cap:** `ev = ev_target − 0.5·max(0, ev_target − ev_hi)`,
  holding back at most about 1.5 EV. The rest is left to the shoulder and
  Smart Lighting. Never lift past `ev_hi`.
- Clamp to −3…+3 EV, rounded to 0.05 as now.
- Auto leaves `input_colour` alone. Standard is already the default, so a
  Matrix, Camera match or DCP choice stays. `auto::profile_for` goes, and
  Auto never picks Camera match.
- **The photographer's exposure compensation** (ExposureBiasValue) is
  kept as intent: added to the target, at full weight to start, before the
  highlight cap (so positive compensation never clips more than the cap
  allows). Missing tag: 0. In the tuning set, 99 of 275 Z f frames have
  it, from −5 to +2 EV. The large negative ones are mostly at night (−1⅔
  to −3 at EV100 about 1–2), which reads as "keep it dark"; the small ones
  (±⅓, ±⅔) are mostly daylight.
  - The risk is darkening night twice. The camera's matrix meter lifts
    night scenes and the photographer's −2 to −3 undoes that, but
    Standard's target already keeps dim scenes dark. The yardstick checks
    this on the 99 pairs; if full weight double-darkens, the weight eases
    off where the scene-brightness target already darkens, rather than
    dropping everywhere.
  - **Editable** (the person's condition): Auto's result, compensation
    included, lands in the Exposure slider as the one "Auto" history step,
    as now. The person moves it like any other value; nothing keeps
    re-applying the compensation, and Auto only runs again when asked.
  - Read from the file where the develop thread already reads the raw
    (rawler's EXIF or `shoebox-decode`'s TIFF reader: the builder's call),
    not a new cache column. Merges carry their reference frame's EXIF;
    the builder checks that it matches the merged data's scale (an HDR is
    normalised to its reference exposure) or treats merges as having no
    EXIF.

### 3. Smart Lighting (`auto.rs`)

Strength from two signals instead of a fixed 25:

- how much the highlight cap held exposure back
  (`max(0, ev_target − ev)`: the backlit signature);
- the centre-weighted share of the frame below a dark display level (about
  L* 15–20) at the final exposure through Standard, with statistics
  floored above the noise.

It stays 0 when neither is significant and rises to about 40 for backlit
or very wide scenes. The dark-share signal is weighed down for dim scenes
(by the same scene brightness as the target) and for negative exposure
compensation, so Smart Lighting doesn't lift a night scene or undo the
photographer's darkening. The clear-sky photo above must get 10 or less.

### 4. Library, caches and other consumers

- **render_hash**: add a `STANDARD_VERSION` to the hashed input when the
  effective profile is Standard. Edited raws' previews then refresh, and
  exports and Photos pushes of edited raws show as stale, which is true:
  they no longer match. Any later re-tune bumps the version the same way.
- Merge DNG previews and linear-DNG export thumbnails render at the
  defaults, so they get Standard. That's intended.
- AI finders, faces and Lens Blur's depth see the picture with Standard's
  colour. Their stored masks are keyed by that picture, so edits with AI
  parts re-run their models once. Record this in DECISIONS.
- `.cube` looks stack on Standard, as creative looks sit on a profile in
  Adobe's apps. For a LUT made for flat input, the person picks Matrix.
- Presets: the person has none yet. Presets saved with the Colour part
  carry their profile explicitly, so an old one would set Matrix. Note
  this in DECISIONS.
- The profile menu: Standard first, then Matrix, Camera match (when the
  camera has one) and DCPs. Replace the menu's `_ => "Matrix"` fallback
  (views/develop.rs ~696–701) with explicit arms, and add Standard to
  `ProfilePick`, the history labels and the apply code.
- Gate the whole look slot and the Standard stage on `Referred::Scene`
  (today the slot is set from the profile whatever the source is).

### 5. Yardstick (`crates/shoebox-develop/examples/standard_probe.rs`, new)

- `standard_probe <folder> [--csv <file>]`: raw+JPEG pairs by name (NEF,
  ARW, DNG; HE NEFs through the DNG converter, as the other probes).
- **The tuning set** (made 2026-12-09, APFS clones, read-only; see its
  `README.md` and `manifest.tsv`): `~/repos/shoebox-tuning/` with `zf/`
  (275 pairs: all 75 Lossless, the rest High efficiency★ spread over
  scene brightness from EV100 below 5 to above 14.5 and over 2024–2026,
  one frame a minute), `d3200/` (all 84) and `nex3/` (all 86). Two of the
  library's roots mirror each other, so the earlier counts (3,825, 168,
  172) were doubled.
- **What the JPEGs are.** Z f: Picture Control Auto on all 275, Active
  D-Lighting Auto on 201 (it lifts shadows, so the Z f's tone span reads
  flatter than its Standard would). D3200: Standard 29, Landscape 26,
  Portrait 29. NEX-3: Creative Style Standard, DRO Auto. The yardstick
  reads these from EXIF and reports by style; Standard and Auto styles
  are the target, Landscape and Portrait bracket it (more and less
  chroma). Totals weight each camera equally, not by pair count.
- **The look** is measured at the exposure whose median matches the JPEG's
  (computed here, only for the report), so exposure error doesn't leak
  into the look's constants. **Auto's exposure** error is reported
  separately: Auto's EV against that one.
- Pixels paired (same frame, downscaled, edges trimmed for the camera's
  distortion correction), bands (sky, foliage, skin, other) chosen by the
  JPEG pixel's hue, hue and chroma measured in Oklab, both images compared
  in sRGB after Shoebox's output stage.
- Per pair and in totals overall and per camera model: median ΔL, 5–95%
  span ratio, chroma ratio and hue offset per band, Auto's EV error, and
  the share of clipped pixels.
- Tuning targets (development only, never at run time): Auto's EV error
  within ±0.5 EV in at least 80% of pairs (against the JPEG, which
  includes the photographer's compensation, as Auto now does; reported
  separately for the 99 pairs with compensation); span and chroma ratios with
  medians between 0.9 and 1.15; no camera model far off when the others
  are close.
- `examples/camera_match.rs`, `develop_probe.rs` and the yardstick's
  Matrix column set `profile = Matrix` explicitly, rather than relying on
  the default.

### 6. Tests

Assert outcomes as shown (L\*, hue, clipping, EV), not internal constants.

- **Standard:**
  - random greys between any sample points stay neutral (Oklab |a|, |b| <
    1e-4) through the whole render, CPU and GPU;
  - near-neutrals (chroma 0.005–0.02) drift in hue by no more than a small
    bound;
  - skin patches (ColorChecker light and dark skin, lit and in shadow)
    stay within hue and chroma-ratio bounds;
  - a saturated sky gradient rendered to 8-bit sRGB and to P3 has no
    channel pinned at 0 or 255, a monotone hue and no steps;
  - a saturated orange sunset keeps its hue (it isn't blended to white);
  - mid grey is unchanged by Standard's curve, and the curve is monotone.
- **Auto**, on synthetic scene-linear scenes defined in raw units with
  `BASELINE_EV` accounted for, each with a known correct exposure:
  - **the failure case**: a saturated mid-blue sky over green foliage,
    nothing near white, correctly exposed: within ±0.3 EV;
  - a daylight scene with 1–2% white cloud (+2.8 EV) or a window: within
    ±0.3 EV;
  - the same scene 2 stops under: +2 ± 0.3;
  - snow in sun: within about 0.5 EV of correct (white, not grey);
  - night with lights under 0.5% of the frame, and a low-key interior
    with no highlights: stays dark;
  - a blown-sky backlit scene; fog;
  - a bimodal sky/land sweep across 50% area: EV continuous;
  - Smart Lighting: 10 or less on the sky scene, about 40 on the backlit
    one, 0 on the night scene;
  - exposure compensation: +1 on a daylight scene with headroom gives
    +1 ± 0.1 over the same scene without it; −3 on the night scene gives a
    darker result than without it, and Smart Lighting stays 0; no EXIF at
    all gives the mid-grey target and no compensation;
  - the Auto step leaves Exposure editable: a later slider change sticks
    and isn't recomputed (an app test).
- **Existing tests that change:**
  - `tests/auto.rs`: rewrite around the new `Stats`, using Scene sources
    and a raw with matrices (as `tests/cpu.rs`'s grey card).
  - `tests/dcp.rs:234`: its "matrix" baseline sets Matrix explicitly.
  - `tests/merge.rs:441`: review the EV range against the new rule.
  - `tests/gpu.rs`: add Standard, Matrix and output-gamut cases.
  - `tests/cpu.rs:286` (display-referred unchanged) guards the gate.
  - Goldens: re-bless and look at them. UI snapshots: look at them (they
    aren't compared).

### 7. Docs

- `EDITING-SPEC.md`:
  - Colour science: Standard as the default (shared, Adobe Color-like),
    Matrix as the neutral option, Camera match optional; level 1's "pair it
    with a base look curve" now means Standard.
  - Module table: row 2 adds Standard; row 3 becomes the new Auto rule; the
    output row adds gamut compression.
  - The Auto table: Input colour → left as is (Standard by default);
    Exposure → from the photo, how bright the scene was and the
    photographer's exposure compensation; Smart Lighting → where needed.
  - Keep "the camera JPEG makes a cheap check during development", now
    via the yardstick.
- `DECISIONS.md`: "Standard look and Auto exposure from the photo
  (2026-12-09)": the why, the measurements above, the split (tone in the
  curve, colour scene-referred, gamut at output), the default change
  re-rendering existing edits (one user, no migration), stale exports,
  AI masks re-run, `.cube` stacking, the tuned constants with the
  yardstick's numbers. Amend "Camera match profiles" ("Auto picks it
  then") and fix its loose wording of the look slot's space (it's before
  the outset, in the inset basis), in `profile.rs` too.
- `OPEN-ITEMS.md`: update "Auto's rules", "Baseline exposure" and the DCP
  note on Auto's tuning. Add face/subject-aware exposure, an Amount for
  Standard if wanted, and a green nudge if cameras disagree.
- `MANUAL-CHECKS.md`: "Standard and Auto on varied raws" (Develop:
  colour): 30 varied raws, including snow or beach, a night scene, a
  backlit portrait and a sky like the one above, from more than one
  camera. Passes when Auto needs only small exposure moves and Standard
  looks like a good camera JPEG, without casts, banding or flat blues in an
  sRGB export.
- `CLAUDE.md`: the `standard` module, and the output gamut step, in the
  shoebox-develop line.

## Left to the builder

- Exact constants: the curve's slope and toe, chroma gain and roll-offs,
  skin and hue bands, the target mapping from scene brightness, the
  clipping budget and the Smart Lighting signals. All are tuned with the
  yardstick and held to the tests.
- Where the output gamut step sits relative to soft proofing.
- Whether to skip `measure` for preview jobs.
- How exposure compensation is read, and its weight where the target
  already darkens (above).

## Decided with the person

- The look: A, one parametric Standard for every camera, punchy like
  Adobe Color; Camera match stays an option.
- Exposure: 1, a statistics rule from the photo.
- Auto may use the recorded shutter, aperture and ISO.
- Auto keeps the photographer's exposure compensation, as long as the
  result stays editable.
- Tuning is part of this build, on the tuning set above (copied
  2026-12-09).
