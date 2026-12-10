# Manual checks

Checks that need real photos or a person's eye: everything the tests can't
judge. Every editing phase and library milestone is built (2026-10-22), so
they're run now, together, before the release. This file is the runbook.

**How to use it**

- Gather the photos and tools in [Before you start](#before-you-start)
  first, then work down the sections in order: later ones lean on what
  earlier ones set up (models downloaded, the 30 edited, exports made).
- Each check ends with *What this checks:*, the feature in plain words,
  what a failure looks like and why the tests can't judge it.
- Tick each box (`[x]`) as it's done, with the date and the result on the
  line after it, indented. Numbers asked for ("note the time") go there too.
- When a check fails, note the file and what's wrong, copy the file into
  `tests/fixtures/real/` (gitignored), and add the failure to
  `docs/OPEN-ITEMS.md` (a bug or missing piece) or `docs/DECISIONS.md` (a
  choice the result forces). Leave the box empty until it passes.
- **Never on the real library.** Work on an APFS clone (`cp -cR Photos
  Photos-test`) or copies, with a throwaway build that doesn't touch real
  settings: `SHOEBOX_DATA_DIR=<scratch dir>` (CLAUDE.md, "Building the
  app"). Real files never go into the repo.
- **Never judge against Lightroom or PhotoLab** (or any licensed editor):
  the camera's own JPEG and measurements (ΔE2000, timings) are the
  references. darktable, RawTherapee, Preview, Photos and Finder are fine
  where a check asks whether a file opens elsewhere.

**73 checks** (58 carried over, 2 gate verdicts added, 3 for iCloud Photos, 1 for cloud-only raws, 1 for Activity, 1 for Find dates, 3 for
more files, movies and duplicates, 2 for lens corrections, 1 for Standard
and Auto, 1 for Restart to update), plus two already done:

| Area | Checks |
| --- | --- |
| [1. Library and files](#1-library-and-files) | 11 |
| [2. Raw decode and colour](#2-raw-decode-and-colour) | 6 |
| [3. Develop: tone, colour and effects](#3-develop-tone-colour-and-effects) | 9 |
| [4. Noise and detail](#4-noise-and-detail) | 3 |
| [5. Local adjustments and masks](#5-local-adjustments-and-masks) | 11 |
| [6. Retouching and Lens Blur](#6-retouching-and-lens-blur) | 4 |
| [7. Lens and geometry](#7-lens-and-geometry) | 6 (+2 done) |
| [8. Merges](#8-merges) | 10 |
| [9. Export](#9-export) | 7 |
| [10. Last: the gate verdicts and goldens](#10-last-the-gate-verdicts-and-goldens) | 3 |
| [11. iCloud Photos (a test macOS account)](#11-icloud-photos-a-test-macos-account) | 3 |

## The gates

Each editing phase ends at a gate (EDITING-SPEC, "Performance, testing and
roadmap"). A photo gate may be deferred while the next phase starts, but no
release claims a phase is done until its gate passes. These decide that;
the other checks feed them.

| Gate | Passes when | Checks |
| --- | --- | --- |
| Phase 1: foundations | 30 NEFs clean; ColorChecker mean ΔE2000 ≤ 3 with the matrix profile | [30 NEFs render cleanly](#2-raw-decode-and-colour), [ColorChecker](#2-raw-decode-and-colour) |
| Phase 2: everyday editor | A daily driver for low-ISO shots | [Daily driver](#10-last-the-gate-verdicts-and-goldens), fed by sections 3, 4, 7 and 9 |
| Phase 3: replace PhotoLab | 27 of 30 pass the 30-NEF review, in each pass (EDITING-SPEC's definition of done) | [The 30-NEF review](#10-last-the-gate-verdicts-and-goldens), fed by sections 4–7 |

Phase 4 has no gate of its own: its checks just have to pass.

## Before you start

### What to shoot or gather

Shoot on the Z f in RAW + JPEG wherever a check compares with the camera
JPEG, with the Picture Control you use. Pick the 30 so they also cover as
many of the subjects below as they can (a backlit portrait, an interior
with a window, a sky): that saves shooting twice. Put everything in the
APFS clone, in folders by shoot.

| Shoot or gather | Notes | Used by |
| --- | --- | --- |
| **The 30-NEF set** | Low light, high ISO, backlit, landscape with sky, portrait, architecture, blown highlights; some High efficiency, some Lossless; each with its camera JPEG | 30 NEFs render cleanly, Auto on the 30, the 30-NEF review, Golden images |
| **The 10 highest-ISO NEFs** (of the 30, or more) | Including night shots with bright lights; an ISO series of one scene helps | Noise reduction, AI denoise, AI denoise per mask, AI denoise in Auto, Linear DNG exports, A Shoebox linear DNG reopened |
| **30 varied raws from more than one camera**, each with its camera JPEG | Snow or a beach, a night scene, a backlit portrait, a clear sky over land; ordinary daylight, interiors and dim scenes as well | Standard and Auto on varied raws |
| **A ColorChecker** (Classic, Passport or Nano: say which), in daylight and under tungsten | Lossless, base ISO, open shade or overcast, square on, white patch not clipped | ColorChecker, A ColorChecker DCP |
| **A few hundred varied NEF+JPEG pairs** (same names), from the clone | Your Picture Control; Active D-Lighting off if you can | Fit the camera match profile |
| **An evenly lit wall or sky** at the widest aperture | | Vignetting |
| **Portraits**: a flash portrait (and a pet photo), backlit portraits, a group, a profile view, a portrait with flyaway hair against a sky, skin with a blemish | | Red-eye, Smart Lighting (both), Face masks, Subject and People masks, AI mask edges, Spot removal, Sharpness per mask, Control points, Lens Blur |
| **Landscapes and skies**: a clear sky over a city, a cloudy sky behind bare trees, a sunset over the sea, a mountain lake, a forest path, a night sky, a bare tree against a bright sky, a red flower on green leaves, foliage | | Sky and landscape masks, AI mask edges, Smart Lighting, Point Color, Vignette and grain, Control points |
| **Very saturated photos**: flowers, neon, sunsets | | Soft proofing, AVIF exports |
| **Architecture**: a tall building shot looking up, an interior, a horizon over water; also photos without strong lines (a portrait, foliage) | | Auto-upright, Guided upright |
| **Wide-angle**: a 14–20 mm group with faces at the edges and corners, a 24 mm street scene with buildings at the sides, a portrait-orientation wide shot | | Volume deformation |
| **Mixed light**: an interior lit by tungsten lamps with daylight from a window; an LED-lit stage or street at night (deep blue or violet LEDs) | | Colour calibration (CAT16) |
| **Things to remove**: sensor dust in a sky, a small sign on a wall, a person walking across a beach or square, a power line across a sky, a sign or bin against a wall or hedge, a dust bunny in a clear sky, something on a pattern (tiles, a fence, a brick wall) | | Spot removal, Object removal |
| **Things to click**: a person, a car, a tree, a cup; a busy street; a landscape with no subject | | Object masks, Subject and People masks |
| **Depth**: a portrait, a street scene with depth, flowers close up, a night shot with point lights, ideally a foreground branch | | Lens Blur |
| **A bracketed set**, or a series shot in manual with changing light | The HDR brackets below do | Match Total Exposures |
| **HDR**: a hand-held 3-frame bracket (−2, 0, +2 EV, the Z f's AE bracketing) of a room with a bright window and a dark corner; a tripod bracket of five frames ±2 EV in 1 EV steps with branches moving in wind (a person walking through one frame if possible) | | Section 8, HDR |
| **Focus**: a macro stack of 10–30 frames (a flower or an insect, tripod, focus shift from nearest to farthest, wide open or near it); a landscape with near and far, 3–5 frames at f/8–f/11, one set hand-held | | Section 8, focus stacking |
| **Panorama**: a hand-held 5-frame row (the 40 mm, portrait orientation, about a third of a frame per turn, AE on, a horizon and sky); a two-row 360° (about ±20°, 16–24 frames, along one row and back along the other); a city street with people walking through the overlaps (3–4 frames); a mural or long poster shot walking along it (3 frames); a document scanned in overlapping parts; a row through an adapted manual lens (no EXIF lens) | | Section 8, panorama |
| **Other files**: a DNG from Adobe DNG Converter of a Z f NEF (default medium preview); a DNG from a phone or another camera (Pixel or iPhone ProRAW, Leica, Ricoh) with its JPEG if it has one; AVIFs from an iPhone (or Photoshop, Squoosh, a browser), one in Display P3 and one portrait | | A camera DNG from another app, An AVIF from an iPhone |
| **NEF+JPG stacks** among real photos | | Virtual copies as tiles |
| **A PNG logo** for the watermark | | Watermark and border |
| **`.cube` looks**: film-emulation packs with a 33³ and a 65³ Adobe cube, a Resolve cube with a shaper, a 1D curve | Keep the app each came from to compare | Looks |
| **Adobe Standard and Camera Standard** for the Z f | From Adobe DNG Converter's profiles folder | An Adobe profile |
| **An external display** beside the laptop's | | Text size and spacing |

### Tools

- **Adobe DNG Converter** (free): High efficiency NEFs, the DNG from
  another app, the ColorChecker DCP and the Adobe profiles.
- **dcamprof**: the ColorChecker DCP.
- **darktable and RawTherapee**: opening Shoebox's linear and merged DNGs
  elsewhere.
- **exiftool**: the merged DNG's XMP record.
- Built in: Preview, Photos, Finder's Get Info, Activity Monitor.
- **Not built yet: the ColorChecker measuring tool**
  (`examples/colorchecker.rs`). The two ColorChecker checks wait for it;
  shoot the chart anyway.
- **Models**, each downloaded once from its panel in the app: SAM 2.1
  (Object masks), AI denoise, the landscape model (Sky and landscape),
  object removal, the depth model (Lens Blur). Fetch them on a good
  connection before starting.

## 1. Library and files

- [ ] **Text size and spacing** (library and export, from 2026-10-21). At
  each Text size (Settings → Appearance, ⌘+ / ⌘−), look at the grid,
  Develop, the export dialog and Settings, on the laptop screen and an
  external one. Passes: nothing clipped or overlapping.

  *What this checks:* The Text size setting (Small, Medium, Large, Larger)
  scales every label, button and gap in the app together. Badges and labels
  painted on photos keep their own size. Look for a word cut short, text
  running into a neighbouring control, or a dialog that grows taller than
  the window so its buttons can't be reached. The automated tests draw the
  app off screen, so they can't tell whether text fits on a real laptop or
  external display.
- [ ] **Virtual copies as tiles** (library and export, from 2026-10-21), on
  a few real photos, NEF+JPG stacks too. Passes: S opens the stack with
  each copy showing its own edit; D on a copy opens that copy; Delete Copy
  from its menu leaves the file alone.

  *What this checks:* A virtual copy is a second edit of the same photo. No
  new image file is made: the copy is only an edit file in `.shoebox`. Each
  copy gets its own tile inside the photo's stack, which is the group of
  files from one shot, such as a NEF and its JPEG. A failure looks like a
  copy showing the master's edit, D opening the wrong copy, or Delete Copy
  touching the photo itself. Real NEF+JPG stacks are messier than the test
  files.
- [ ] **Sony ARW, PSD, WebP and MPG** (from 2026-10-25), on the
  library's own: the NEX-3 ARWs of 30 Jun 2018, the Photoshop documents
  of 23 Oct 2004 and 14 Aug 2010 (a panorama beside its frames), the WebPs
  of 2023 and the MPG clips of 28 Jul 2018. Passes:
  - each ARW shows the whole 3:2 frame (not the camera's 16:9 preview) and
    leads an `ARW+JPG` stack; Info shows the date, camera and lens; the
    loupe at 100% is sharp; Develop opens it as a raw and a default render
    looks like its JPEG; Lens corrections find the lens (or say they
    don't);
  - each PSD shows its flattened image at its full size and leads its
    stack over the JPEG of the same name; WebPs show like PNGs;
  - each MPG shows a poster frame, dated by its sidecar (28 Jul 2018, not
    when Drive wrote it), and opens in QuickTime Player;
  - Find duplicates includes them (an ARW and its JPEG are a stack, not
    duplicates).

  *What this checks:* Shoebox now reads Sony raws, Photoshop documents, WebP
  images and old MPEG camera clips. Older Sony bodies such as the NEX-3
  store a preview cropped to 16:9, so Shoebox renders those files from the
  raw data instead, to show the whole 3:2 frame. A wide, cropped picture
  means that went wrong. MPGs carry no recording date, so a date set in the
  sidecar (the `.xmp` file beside the photo) must win over the file's
  modified date. The tests only use made-up files, so your own files are the
  real proof.
- [ ] **Movies play in the loupe** (from 2026-10-26), on the library's
  own: an iPhone clip held upright, an iPhone HDR clip, a 4K one, a long
  one (over an hour if there is one), an MP4 from another app and an MPG
  of 28 Jul 2018. Passes: each plays smoothly with its sound, upright,
  its colours as in QuickTime Player (HDR ones not washed out); the
  scrubber and Space work; the sound button mutes it; moving to the next
  photo or back to the grid stops the sound at once; Open in QuickTime
  Player pauses it here. DECISIONS "Movies play in the loupe".

  *What this checks:* Movies now play inside the loupe through AVFoundation,
  the macOS framework QuickTime Player is built on, instead of opening
  another app. Look for a clip shown on its side, colours that differ from
  QuickTime's (HDR clips looking grey and flat), sound that carries on after
  you move away, or stuttering on 4K or very long files. The automated tests
  use short clips made by ffmpeg and can't watch the frames or hear the
  sound.
- [ ] **Duplicates beside other work** (from 2026-10-25), on the whole
  library with hashes not yet cached (a first run takes hours): while
  Finding duplicates runs, Move to Trash a photo (and ⌘Z it back), rename
  one and rate some; each happens at once, and Activity shows the search
  and the move as separate rows. When it finishes: matches show a
  percentage (100% only for identical files and the same image data);
  dragging Show matches ≥ narrows and widens the list at once, with no
  Find again; Auto-select at 100% marks only 100% copies to move, and
  lower with taken within the same moment leaves burst frames
  undecided. Note what Show matches ≥ needs to be to find the real
  copies without too many look-alikes (DECISIONS: the default).
  Portrait-mode iPhone JPGs show the photo in the grid and Duplicates,
  never their grey depth map.

  *What this checks:* Finding duplicates reads and hashes every photo, which
  takes hours the first time on a large library. It now runs on its own, so
  deleting, renaming and rating shouldn't wait for it. Each match shows how
  alike it is, and 100% means the same file or the same image data.
  Auto-select should mark only true copies and leave burst frames, which
  look alike but are different shots, for you to decide. Only your real
  library shows whether the 84% default suits it.
- [ ] **A camera DNG from another app** (from 2026-10-22): a DNG from Adobe
  DNG Converter (of a Z f NEF, with its default medium preview) and one
  from a phone or another camera (a Pixel or iPhone ProRAW, a Leica or
  Ricoh), each in a folder with its JPEG if it has one. Passes:
  - the grid shows each at once (from its preview), upright; the loupe at
    100% is sharp (rendered from the raw data where the preview is
    smaller), with colours like Preview's;
  - Info shows the date, camera, lens and the full size;
  - the converted DNG stacks under its NEF (NEF primary, `NEF+DNG`); the
    phone's makes a `DNG+JPG` stack;
  - Develop opens each as a raw (Raw section with Highlights and Demosaic,
    AI denoise offered); a default render looks like the NEF's. Note
    anything rawler refuses (the message in Develop);
  - duplicates: copy the DNG to another folder and change its rating in
    another app: found as the same image data.

  *What this checks:* DNG is Adobe's open raw format. Converters make DNGs,
  and so do some phones and cameras. Shoebox shows a DNG from the small JPEG
  previews stored inside it, and renders it from the raw data when those are
  too small. Look for a soft or sideways picture, wrong colours, missing
  details in Info, a DNG not stacked with its NEF, or Develop refusing the
  file. rawler, the raw decoder, has never been tested on real DNGs from
  these sources.
- [ ] **An AVIF from an iPhone or elsewhere** (from 2026-10-22): an AVIF
  from an iPhone (or one saved by Photoshop, Squoosh or a browser), one in
  Display P3 and one turned (portrait), and Shoebox's own AVIF export
  beside the original (made in [AVIF exports](#9-export)). Passes:
  - grid and loupe show them upright, with Preview's colours (the P3 one
    keeps its saturated reds and greens);
  - Info shows the date, camera and size;
  - Develop opens each as a finished image; an export from it matches.

  *What this checks:* AVIF is a newer compressed image format that iPhones,
  Photoshop and browsers can save. macOS's own decoder reads it, and its
  rotation comes from the file's own structure rather than its EXIF. Look
  for a photo on its side, dull colours in a wide-gamut (Display P3) file,
  or the wrong size in Info. Develop treats an AVIF as a finished image, not
  a raw. Each app records colour and rotation in its own way, which made-up
  test files can't cover.

- [ ] **Large raws in the cloud only** (from 2026-10-23): in a Google
  Drive streaming library, open a few NEFs that are in the cloud only
  (cloud badge) in the loupe and in Develop. Passes: each opens once it has
  downloaded (a large one may take a while; the log says "still
  downloading"), no "Operation timed out".

  *What this checks:* In a Google Drive library set to stream, a file can be
  a placeholder that has no data on the Mac until something reads it. Drive
  used to answer a slow read with "Operation timed out", so opening such a
  NEF failed. Shoebox now downloads the file first and keeps waiting for up
  to 10 minutes. A failure is that error message, or a photo that never
  opens. The tests can't make a real placeholder, so only a real Drive shows
  that it works.

- [ ] **Activity while a cloud drive is slow** (from 2026-10-23): in the
  Google Drive library, open a photo that's in the cloud only while Drive
  is busy (just after a large import, or with a big upload under way).
  Passes: Tasks → Activity lists it, and after 10 s it reads "Waiting for
  Google Drive" with the time going up (the status bar says the same);
  while it waits, marking, rejecting and undo still work, and grid
  thumbnails of other cloud-only photos show as in the cloud rather than
  waiting; the row goes once the photo opens.

  *What this checks:* Tasks → Activity lists what Shoebox is working on
  right now. It was added after a photo waited four minutes for a backed-up
  Google Drive with nothing saying why. After 10 seconds, a stuck download
  should say it is waiting for the drive, and other work such as marks, undo
  and other thumbnails should carry on rather than queue behind it. A
  failure is an app that freezes or waits without saying why. Tests can't
  reproduce a busy real drive.

- [ ] **Find dates on real undated photos** (from 2026-10-23), on an APFS
  clone of the library (`cp -cR`), not the library itself. Open Tasks →
  Find dates. Passes: nothing runs until Look for clues; it counts the
  undated photos as Grid's Undated does; the working panel shows each
  stage and photo as it goes (no long silent wait at the start), and Stop
  stops it; Find Date… on one photo looks at it alone;
  the clues arrive in Activity's "Finding dates" and the groups make sense
  (WhatsApp and screenshot names, `-photos` edits by their names, scans by
  their folders); spot-check ten suggestions against what you know; Accept
  on a group and a typed month on another write only `.xmp` files (the
  dry run lists them), the photos move to their place in Grid, the Info
  panel shows "March 2019 (approximate)" for the month, and ⌘Z puts both
  back. Run Tasks → Duplicates first once, so the same-picture clue has
  hashes to compare with; carved previews should then find their NEFs,
  `-photos` edits their originals, and frames between dated ones their
  day. *Show beside…* opens Grid at photos of that day. With Search and People
  on, scans with a date printed on them (a film camera's orange imprint)
  are read; look-alike and people hints look sensible and are never what
  Accept takes; scene hints (a Christmas tree) show beside their groups.
  Accept all sure ones lists only sure suggestions (spot-check a few) and
  writes them as one step; Move them… then lists the `_undated/` photos
  with their new places (exact dates named by the template, days in their
  day folder with their own names), and ⌘Z puts them back. Note clues that
  were wrong or missing, and how long the picture pass takes for the
  library's undated photos.

  *What this checks:* Find dates suggests dates for photos in `_undated/`
  from clues. It looks at other dates inside the file, dates in file and
  folder names, the same picture already dated elsewhere, neighbouring
  frames, and printed dates that Apple Vision reads in the picture. Accept
  writes only to each photo's `.xmp` sidecar, never to the image. Look for
  wrong suggestions, guesses treated as certain, or long silent waits. Only
  you know when your photos were really taken.
- [ ] **Restart to update** (from 2026-12-10), with the installed app when
  the next release after 0.4.2 comes out. Leave Shoebox open on a photo in
  Develop and change a slider; within a day (or at once with Shoebox →
  Check for Updates…) the top bar shows *Restart to update*. Click it.
  Passes: Shoebox quits, relaunches as the new version (Settings → Updates
  shows it), and the photo's last change is in its history. Then try once
  with an import copying: the button waits, and works when it finishes.

  *What this checks:* Sparkle downloads an update quietly and would install
  it only when Shoebox quits; the button installs it now and relaunches.
  It saves the edit being made and waits for the library worker to finish
  first. The tests stand in for Sparkle, so only a real update shows that
  Sparkle relaunches into the new version.

## 2. Raw decode and colour

- [ ] **30 NEFs render cleanly** (Phase 1 gate, deferred 2026-10-20). The
  30-NEF set: a mix of low light, high ISO, backlit, landscape with sky,
  portrait, architecture and blown highlights, some High efficiency and
  some Lossless. Each one passes:
  - it opens in about 1.5 s;
  - there are no demosaic artefacts at 100%;
  - blown highlights go neutral white;
  - "As shot" white balance matches the camera JPEG, and the eyedropper
    makes grey neutral;
  - colour and tone look plausible beside the camera JPEG;
  - the basic edits work and are still there on reopening;
  - JPEG and 16-bit TIFF exports match Develop.

  The same 30 serve [Auto on the 30](#3-develop-tone-colour-and-effects),
  [the 30-NEF review](#10-last-the-gate-verdicts-and-goldens) and the
  goldens.

  *What this checks:* This is the gate for Phase 1 of Develop, which turns a
  Nikon raw into a picture. The sensor records one colour per pixel, and
  demosaicing works out the other two. When it goes wrong it leaves mazes,
  zips or false colour along fine edges at 100%. Blown highlights should
  come out white, not pink or cyan, and the As shot white balance should
  match the camera's. A varied set of your own photos is the fair test,
  because made-up scenes are too tidy.
- [ ] **ColorChecker, mean ΔE2000 ≤ 3** with the matrix profile (Phase 1
  gate, deferred 2026-10-20; pick Matrix in Develop's profile menu, as
  raws open in Standard, which adds a look). Shoot it with RAW set to Lossless
  compression, at base ISO, in daylight (open shade or overcast), square
  on, with the white patch not clipped. Also take one shot under tungsten,
  for a custom profile later ([the DCP check](#2-raw-decode-and-colour)
  below uses both). Measuring needs `examples/colorchecker.rs`, which
  isn't built yet: say which chart you have (Classic, Passport or Nano).
  Passes: mean ΔE2000 ≤ 3.

  *What this checks:* A ColorChecker is a printed chart of colour patches
  whose true values are known. Comparing Shoebox's render of each patch with
  its true colour measures how accurate the camera's colour is. The matrix
  profile is built from the camera's own colour matrix; Standard, the
  default for raws, adds a look on top, so it isn't what's measured. ΔE2000
  is a standard measure of how different two colours look: about 1 is barely
  visible, and above 3 colours are noticeably off. It needs a real chart
  shot with your camera.
- [ ] **A ColorChecker DCP with dcamprof, mean ΔE2000 ≤ 3** (Phase 4; the
  spec's target with a custom DCP is ≤ 1.5). Use the chart shots from the
  check above (daylight and tungsten, Lossless, base ISO, white patch not
  clipped).
  1. Convert both NEFs to DNG (Adobe DNG Converter).
  2. Follow dcamprof's documentation: `make-target` from each shot's
     measured patches, `make-profile` for each, and `make-dcp` with both
     (daylight and tungsten, so the tables blend by temperature), naming
     the camera as its raw files do (`-n "Nikon Z f"`) and without a tone
     curve, so Shoebox's tone stays.
  3. Put the `.dcp` in the folder Develop's profile menu → "Show profiles
     folder" opens, choose "Read profiles again", and pick it on the chart
     photo.
  4. Measure ΔE2000 (the measuring tool isn't built yet).

  Passes: mean ΔE2000 ≤ 3 (aim for ≤ 1.5); the tungsten shot with As shot
  comes out neutral too.

  *What this checks:* A DCP (DNG camera profile) is a file that describes
  how one camera's colours should be rendered. dcamprof is a free tool that
  builds one from chart shots. Shoebox reads DCPs from its profiles folder.
  This check shows whether a profile made from your own chart is read and
  applied correctly, and brings colours closer than the matrix alone.
  Daylight and tungsten shots let it blend by light colour, so colours off
  under tungsten would mean a failure.
- [ ] **An Adobe profile** (Phase 4): Adobe Standard or Camera Standard for
  the Z f, from Adobe DNG Converter's profiles folder, copied into the
  profiles folder. Try it with and without "Profile's tone curve", beside
  the camera JPEG. Passes: plausible, no hue jumps in skies or skin, no
  banding in smooth gradients; a missing profile (move the file out, read
  again) shows the warning and renders as the matrix.

  *What this checks:* Adobe Standard and Camera Standard are DCPs (camera
  profiles) that come with Adobe DNG Converter, and Shoebox can use them in
  place of its own matrix. Their colour tables bend hues. Shoebox handles
  them a little differently from Adobe so they fit its own processing, so
  look for sudden hue jumps in skies or skin, or banding in smooth
  gradients. If the file goes missing, Develop should warn you and fall back
  to the matrix. Only your eye can judge whether the result looks plausible.
- [ ] **Fit the camera match profile** (Phase 2). On an APFS clone, collect
  a few hundred varied NEF+JPEG pairs (same names) in one folder, shot with
  the Picture Control you use, and with Active D-Lighting off if you can.
  Run
  `cargo run --release -p shoebox-develop --example camera_match -- <folder> NIKON_Z_f.json`.
  It prints the held-back pairs' mean ΔE2000 with the matrix and with the
  look. Copy the file into Shoebox's `profiles/` folder (beside
  `export-presets.json` in its Application Support folder), and "Camera
  match" appears beside Auto. Passes: the look's ΔE2000 is clearly lower
  than the matrix's, and by eye it matches the camera JPEGs on a few photos
  it wasn't fitted on.

  *What this checks:* A camera match profile is a colour table fitted from
  pairs of your raws and the JPEGs the camera made of them. It makes a raw's
  default render look like the camera's JPEG, in tone and colour. Once it's
  in place, "Camera match" appears beside Auto. The fitting tool keeps some
  pairs back and reports ΔE2000 on them, where lower means closer. The one
  real pair tried so far is only a smoke test, so a few hundred of your own
  pairs decide whether it works.
- [ ] **Colour calibration (CAT16) in mixed light** (Phase 4): an interior
  lit by tungsten lamps with daylight from a window, and an LED-lit stage
  or street at night. Turn on Colour calibration and pick the main light
  with the eyedropper; then add a radial or brush layer over the window
  with Temperature/Tint to take the second light out. Passes:
  - neutrals neutral, skin and saturated colours natural (compare with the
    same pick without it);
  - no hue shift at the mask's edge beyond the light's own;
  - deep blue or violet LEDs don't go to flat or negative-looking blotches.

  *What this checks:* Colour calibration is another way to set white
  balance, taken from darktable. The camera's colour is first rendered as
  for daylight, then CAT16, a model of how the eye adapts to a light's
  colour, makes the scene's light neutral. A masked layer can use it to take
  out a second light, such as window daylight in a tungsten-lit room. Look
  for a colour fringe at the mask's edge, or deep blue LEDs breaking into
  blotches, since darktable's protection for extreme colours wasn't ported.
  It needs real mixed-light scenes.

## 3. Develop: tone, colour and effects

- [ ] **Highlights, Shadows, Clarity, Dehaze** (Phase 2) on a few real
  scenes. Passes: no halos at hard edges at 100%.

  *What this checks:* These sliders change tone by area. Highlights and
  Shadows pull down bright areas and lift dark ones. Clarity adds midtone
  contrast, and Dehaze cuts haze using the darkest colour channel. Each one
  uses a smoothed copy of the photo to decide what counts as bright or dark.
  If that copy's edges spread, you get halos: bright or dark fringes along
  hard edges such as a roofline against the sky. They show best at 100%. The
  tests only check synthetic edges, so a person has to look at real scenes.
- [ ] **Auto on the 30** (Phase 2). Passes: rarely far from the camera
  JPEG's brightness. (Pass 1 of [the 30-NEF
  review](#10-last-the-gate-verdicts-and-goldens) judges the same
  renders more fully.)

  *What this checks:* Auto measures each raw as Develop prepares it and
  turns the measurements into ordinary slider values. It sets exposure from
  the photo: its own brightness, how bright the scene was (from shutter,
  aperture and ISO) and your exposure compensation, held back where
  highlights would clip. It never looks at the camera JPEG. It also sets
  noise reduction by ISO, plus sharpening, dehaze, Smart Lighting and lens
  corrections. Exposure was tuned on three cameras' raw + JPEG pairs (53%
  of them, cameras counted equally, land within half a stop of the JPEG's
  brightness); the rest of the rules by eye on a few files.
  A failure is a photo that comes out clearly darker or brighter than the
  camera's own JPEG. Only real photos across many scenes can show whether
  the rules hold.
- [ ] **Standard and Auto on varied raws** (2026-12-09). Open 30 varied
  raws from more than one camera, each with its camera JPEG, as Auto leaves
  them: snow or a beach, a night scene, a backlit portrait and a clear sky
  over land among them. Export each as an sRGB JPEG and look at it beside
  the camera's JPEG. Passes when:
  - Auto needs only small exposure moves (about half a stop or less) on
    most of them;
  - Standard looks like a good camera JPEG, with no casts, banding or flat
    blues in the sRGB export;
  - snow and sand stay white, the night stays night, and the backlit face
    isn't lost.

  Note the photos that needed more than half a stop, which way, and
  whether they're bright, high-contrast scenes (OPEN-ITEMS, "A gentler
  highlight shoulder in Standard"), very dark frames or Manual-mode frames
  with compensation. Also note skies that look cyan beside the JPEG and
  oranges that look yellow (OPEN-ITEMS, "Standard's skies and greens" and
  "Oranges render yellower than the Nikon JPEGs").

  *What this checks:* Raws now open in Standard, Shoebox's own look, the
  same for every camera: more contrast and colour than the neutral matrix,
  like a camera's JPEG. Auto's exposure now comes from the photo alone,
  never the camera JPEG. Both were tuned on three cameras' raw + JPEG pairs
  by measurement (`examples/standard_probe.rs`). Measurements can't say
  whether a photo looks right, or whether a camera the tune never saw
  comes out as well. A cast, steps in a smooth sky, or a deep blue that
  goes flat in sRGB would be failures, and so would a snow scene made
  grey, a night made day, or a backlit face left in the dark.
- [ ] **Smart Lighting** (Phase 3) on backlit portraits, interiors with
  windows and landscapes with bright skies. Passes: shadows open up and
  skies hold, without halos at the horizon or round people; Auto's slight
  setting doesn't look processed.

  *What this checks:* Smart Lighting brightens dark areas and holds bright
  ones across the whole frame, like a fill light. It compresses large
  differences in brightness but keeps small detail. The work is done on a
  small copy and mapped back to every pixel by an edge-aware filter. That
  can fail as halos, a glow or dark band along the horizon or round a
  person, or as a flat, over-processed look where Auto turns it on (only
  where the scene needs it, at most 25). Judging that is a matter of the
  eye, on difficult real light.
- [ ] **Smart Lighting, spot weighted** (Phase 3), on backlit portraits.
  Passes: Face puts the box on the largest face (also on a photo turned
  90°) and the face comes up towards a natural brightness while the bright
  background holds; a box dragged over a dark subject does the same; no
  halos round the subject, and the export matches Develop.

  *What this checks:* This mode lets you mark a box, usually a face, and
  Smart Lighting brings that area towards a natural brightness. The Face
  button asks Apple's Vision to find the largest face. The weighting works
  by tone, not by place, so it shouldn't leave a visible edge round the box.
  Possible failures are Face missing the face, especially on a photo turned
  90°, a face left too dark, a background blown out, or an export that
  differs from Develop. Synthetic tests can't judge any of these.
- [ ] **Match Total Exposures** (Phase 3) on a bracketed set or a series
  shot in manual with changing light (the [HDR brackets](#8-merges) do).
  Passes: matched photos look equally bright beside the one matched to.
  **Reference view** (same check): edit one photo beside another from the
  same shoot. Passes: the two halves don't flicker or lag.

  *What this checks:* Match Total Exposures evens out brightness across
  several selected photos. It reads each photo's shutter speed, ISO and
  aperture from EXIF and moves its Exposure slider by the difference from
  the current photo. It doesn't look at the pixels. So a wrong reading, or
  light that changed during the shoot, can leave photos that still look
  mismatched. Reference view shows another photo, as the library shows it,
  in the left half while you edit in the right. A flicker would come from
  its picture reloading as the edit redraws.
- [ ] **Colour grading** (Phase 3): a classic teal-shadows/orange-highlights
  grade and a split-toned black and white. Passes: smooth, with no banding
  at the ranges' joins, and black stays black. Show range on each of
  Shadows, Midtones and Highlights at Blending 0 and 100: each covers the
  tones it should, midtones never vanish. A full-saturation tint on a
  saturated subject: no neon or clipped patches. Shift-drag on the wheel
  moves the point finely.

  *What this checks:* Colour grading tints shadows, midtones and highlights
  separately, using colour wheels. It works in Oklab, a colour space where
  equal steps look roughly equal to the eye. On 2026-11-07 it was revised to
  use darktable's soft range masks. 0° on the wheel is now red, and strong
  tints are pulled back to stay inside the colour range. Show range greys
  out the tones a wheel doesn't reach. Possible failures are banding
  (visible steps where the ranges meet), tinted blacks, a midtones range
  that does nothing, and neon or clipped patches. Smoothness is judged by
  eye.
- [ ] **Looks (`.cube`)** (Phase 4): a few film-emulation packs (a 33³ and
  a 65³ Adobe cube, a Resolve cube with a shaper, a 1D curve) in the looks
  folder. Passes: each reads (nothing in the log), looks as it does in the
  app it came from on the same JPEG, Amount at 50% and 150% behave, a
  smooth sky shows no banding, and a full-size export matches Develop.

  *What this checks:* A look is a colour table in a `.cube` file, often film
  emulation, that you put in the looks folder. Shoebox applies it after the
  main colour rendering, and Amount blends it in or pushes it past 100%. The
  file doesn't say which colour space it expects, so Shoebox assumes
  standard sRGB. A file in another space would look wrong compared with its
  own app. A table with coarse steps can band in a smooth sky. Only real
  packs from other apps can show whether they read and match.
- [ ] **Vignette and grain** (Phase 3): a darkening vignette on a cropped
  photo, and grain at 100% against a full-size export, on a sky. Passes:
  the vignette follows the crop; the grain is the same size and strength
  in both, with no pattern visible.

  *What this checks:* Vignette darkens or lightens the edges. It is placed
  by the cropped frame, so it should follow your crop. Grain adds film-like
  noise, sized in the full photo's pixels and toned down on the smaller
  preview, so the preview should match the export. Possible failures are a
  vignette that ignores the crop, grain coarser or stronger in one than the
  other, and a visible repeating pattern in the grain. A smooth sky shows
  these best, and the eye is the only judge of a pattern.

## 4. Noise and detail

Downloads the AI denoise model once. Use the 10 highest-ISO NEFs for all
three.

- [ ] **Noise reduction** (Phase 2), the classic one, on the 10
  highest-ISO files. Passes: noise clearly lower, detail (hair, foliage,
  text) kept, no blotches.

  *What this checks:* This is the standard (classic) noise reduction. It
  splits the image into detail sizes, estimates the photo's noise level, and
  removes small variations below that level, with separate controls for
  brightness noise and colour noise. If it is too weak, noise stays. If it
  is too strong, fine texture such as hair, leaves and small text turns
  smooth or waxy. Uneven colour noise can be left as blotches, soft patches
  of colour. Tests use synthetic noise, so real high-ISO files are the only
  true check.
- [ ] **AI denoise** (Phase 3) on the 10 highest-ISO NEFs (Detail → AI
  denoise, download the model once). Look at bright lights in night shots
  for coloured edges; note the time per photo; export one. Passes: noise
  clearly lower than the classic noise reduction (check above), detail
  (hair, foliage, text) kept, colours unchanged, no tile seams, no
  coloured edges round lights; the export matches Develop.

  *What this checks:* AI denoise runs a downloaded neural network (RawNIND)
  on the raw sensor data in place of the usual demosaic (RCD), the step that
  rebuilds full colour from the sensor's single-colour pixels. It works in
  512-pixel tiles, so a bad blend would show as seams in a grid. The
  developers saw coloured fringes round small bright lights in night shots,
  a known limit of the model. Possible failures are shifted colours, smeared
  detail and an export that differs from the preview. It needs real noisy
  raws to judge.
- [ ] **AI denoise in Auto** (Phase 3; Settings → Raw, "AI denoise in Auto
  from ISO"). Pick the ISO where the classic noise reduction stops being
  enough on the Z f's files (the two checks above show where). On an APFS
  clone, open a NEF above it for the first time. Passes: AI denoise turns
  on, and the result isn't smeared by the classic luminance noise
  reduction left under it (10).

  *What this checks:* With the setting "AI denoise in Auto from ISO" ticked,
  Auto turns on AI denoise for raws at or above that ISO. It also caps the
  classic brightness noise reduction at 10, so the two don't double up. The
  check is whether your chosen ISO is right for your camera. It also checks
  that the cap works, since full classic noise reduction on top of the AI
  result would smear detail. Picking the ISO is a judgement only you can
  make from your own files.

Per-mask AI denoise and sharpening are in
[section 5](#5-local-adjustments-and-masks).

## 5. Local adjustments and masks

Downloads SAM 2.1 and the landscape model once each.

- [ ] **Local adjustments** (Phase 3) on a few real photos: a graduated
  sky (linear, exposure −1), a vignette-like ellipse on a face, a
  brushed-in dodge on a NEF, at 100% and in a full-size export. Passes:
  the masks stay put after rotating 90°, cropping and with lens corrections
  on; the exported JPEG matches Develop; brush strokes feel responsive with
  a large brush; O shows the mask where expected.

  *What this checks:* A local adjustment applies sliders to only part of the
  photo, through a mask: a map of where the edit applies and how strongly.
  Masks are saved as shapes in the photo's own coordinates, not as pixels,
  so they should stay on the same thing when you turn, crop or lens-correct
  the photo. A failure looks like a gradient or ellipse that drifts off its
  subject, an export that differs from Develop, or a brush that lags. The
  tests use drawn images, so how it feels and looks on real photos needs
  your eye.
- [ ] **Point Color** (Phase 3) on a few real photos (a sky, skin,
  foliage). Passes: a picked colour shifts smoothly with no hard edges or
  speckle where it fades out; Show affected matches what changes; skin
  picked with a narrow range leaves similar backgrounds alone.

  *What this checks:* Point Color lets you pick a colour on the photo, such
  as a sky blue or a skin tone, and shift its hue, saturation and brightness
  wherever that colour appears. The effect is full inside the chosen range
  and fades out to nothing beyond it. If that fade is too abrupt you get
  hard edges or speckled pixels where similar colours sit side by side.
  Whether the fade looks natural, and whether a narrow range really spares
  similar backgrounds, can only be judged on real colours.
- [ ] **Control points** (Phase 4; K) on landscapes and portraits. Passes:
  - a point on a blue sky darkens the sky round it without reaching into
    trees, roofs or a face of a similar brightness;
  - a point on a face warms the skin without the background;
  - a point on a white wall or grey cloud (no colour part) still takes it;
  - the default size and softness feel like PhotoLab's U Point as you
    remember it (don't open PhotoLab; or say which way they should go);
  - the edge of the effect isn't visible as a circle.

  *What this checks:* A control point is Shoebox's version of DxO PhotoLab's
  U Point: one click makes a soft circle that only affects pixels whose
  colour and brightness match what you clicked. Near-grey spots like a white
  wall get no colour test, otherwise they would select nothing. Failures are
  an effect that leaks into trees or faces of similar brightness, or a
  visible circular edge. The default size and softness were set from the
  spec, not tested against PhotoLab, so only you can say whether they feel
  right.
- [ ] **Subject and People masks** (Phase 3) on real photos (a portrait, a
  pet, a group, a busy street, a landscape with no subject). Passes: the
  mask follows the subject's outline (hair is the hard part), arrives
  within a second or so, stays right after rotating 90°, and the export
  matches Develop. (Edges at full size: [AI mask edges](#5-local-adjustments-and-masks) below.)

  *What this checks:* These masks are found automatically by Apple's Vision
  framework, which outlines the main subject or the people in a photo. The
  search runs in the background, on the photo turned upright, and the mask
  is turned back to match the file. Failures are a mask that misses hair or
  limbs, sits in the wrong place after a 90° turn, or takes a long time to
  arrive. The automated tests use a fake finder, so only real photos show
  how well Vision itself does.
- [ ] **Face masks** (Phase 3; Face skin, Eyes, Eyebrows, Lips, Teeth) on
  portraits, a group and a profile view. Passes: each lands on its part,
  follows a turned photo, and skin smoothing through Face skin leaves the
  eyes sharp. **Background** is the subject's inverse.

  *What this checks:* Face masks use Vision's face landmarks (the points it
  finds round the eyes, brows, lips and face outline) to build separate
  masks for skin, eyes, eyebrows, lips and teeth, sized to each face.
  Background is simply the Subject mask inverted. Failures are a part that
  lands beside its target, misses a turned or profile face, or a skin mask
  that spills over the eyes so smoothing softens them. Landmarks only behave
  like this on real faces, so it needs your eye.
- [ ] **Object masks (SAM 2.1)** (Phase 3). Download the model from the
  panel once; on real photos click a person, a car, a tree, a cup. Note how
  long the first click and later clicks take. Passes: the mask takes the
  object, ⌥-clicks trim it, and a photo turned 90° still works.

  *What this checks:* SAM 2.1 is Meta's Segment Anything model, which turns
  a click on an object into a mask of that object; Option-clicks mark areas
  to take away. The first click on a photo encodes the whole picture, which
  takes about a second, and later clicks should be much faster. Failures are
  a mask that takes only part of the object or spills onto its neighbours,
  or clicks that miss on a turned photo. The real model only runs in ignored
  tests on drawn shapes, so real objects need checking.
- [ ] **Sky and landscape masks** (from 2026-10-22; download the landscape
  model from the panel once), on real photos: a clear sky over a city, a
  cloudy sky behind bare trees, a sunset over the sea, a mountain lake, a
  forest path, a night sky, an interior with a window, a portrait with no
  sky. Note the time to the first part on a new photo. Passes:
  - Sky takes the whole sky (clouds and the sun's glow included) and stops
    at the horizon, roofs and branches without a halo when darkened by 2
    stops, at fit, at 100% and in a full-size export;
  - Vegetation, Water, Mountains, Buildings and Ground each take what they
    name and little else (note where a lake's reflection of the sky goes,
    whether snow lands in Mountains or Ground, and whether Buildings taking
    indoor walls is a nuisance);
  - a photo with no sky gets an empty Sky mask; a photo turned 90° works;
  - a second part of the same photo is immediate.

  *What this checks:* A scene model trained on landscape photos (UperNet on
  ConvNeXt) labels each area as sky, vegetation, water, mountains, buildings
  or ground. Its map is coarse, so Shoebox refines the edges using the
  photo's own colours. Failures are a halo along the horizon or branches
  when the sky is darkened, parts grabbing the wrong things, or a sky mask
  on a photo with no sky. The model was only tried on a drawn landscape and
  three photos, so how it handles real skies needs your judgement.
- [ ] **AI mask edges at full size** (guided upsampling, from 2026-10-22): a
  portrait with flyaway hair against a sky, a bare tree against a bright
  sky, and a red flower on green leaves (an edge between two colours
  equally bright), each with a Subject (or People) mask and a strong
  adjustment (exposure −2 on the background). Note the export's time
  against the same photo without the mask. Passes: at 100% and in a
  full-size export, the edge follows the hair, twigs and petals rather than
  going blocky or haloed, and fine strands aren't lost; the export doesn't
  differ visibly from Develop at fit.

  *What this checks:* AI masks are found on an image of at most 2560 pixels.
  For exports and 100% views they are scaled up with guided upsampling,
  which uses the full-size photo's colours to put the edge where the photo
  has one rather than enlarging blocky pixels. Failures are stair-stepped or
  haloed edges, lost fine hair or twigs, or an edge that blurs where two
  colours are equally bright. The tests measure drawn discs; real hair and
  branches are the hard case and only show to the eye.
- [ ] **AI masks kept on disk** (Phase 3): open a photo with Subject and
  Object masks, close the app, open it again. Passes: the masks are there
  at once ("Finding it…" no more than flickers), and `<cache>/ai-masks`
  holds a PNG per mask. After a macOS update, Subject and People are found
  again (once): tick this part when the next update comes.

  *What this checks:* What Vision and SAM find is saved as a PNG in
  `<cache>/ai-masks`, so reopening a photo shows its masks at once instead
  of searching again. Each file is keyed to the exact picture and to the
  macOS version, because Vision's models come with the system. A failure is
  a long "Finding it…" after a restart, or masks that are never found again
  after a macOS update. The update part can only be checked when an update
  actually arrives.
- [ ] **AI denoise per mask** (Phase 3) on high-ISO NEFs. Passes:
  - with the global AI denoise off, a brushed mask at +100 denoises only
    where brushed, with no seam along a hard or feathered edge;
  - with the global at 100, a mask at −100 over a face brings back RCD's
    grain there and nowhere else;
  - with a spot healed inside the mask, the spot still looks healed;
  - the 100% view and a full-size export match Develop.

  *What this checks:* This lets a mask raise or lower AI raw denoise (the
  RawNIND model that removes noise from raw files) in one area, for example
  clean only the background or keep natural grain on a face. Shoebox blends
  between fully denoised and undenoised versions of the photo by the mask.
  Failures are a visible seam along the mask edge, a healed spot coming
  back, or an export that differs from Develop. The real model only runs in
  ignored tests, so real high-ISO files need your eye.
- [ ] **Sharpness per mask** (Phase 3) on a few real photos (eyes in a
  portrait, foliage, a building). Passes:
  - a mask at +60 looks like the global Sharpening at 60 inside it
    (compare with the mask off and the global at 60), at the fitted view,
    at 100% and in a full-size export alike, with no halo or step along a
    feathered edge;
  - −100 over skin softens it about as much in all three without smearing
    larger features;
  - the global Sharpening's radius, detail and masking change the mask's
    sharpening too.

  *What this checks:* A mask's Sharpness slider adds or removes sharpening
  in one area. Positive values reuse the global Sharpening module's
  settings, so +60 in a mask should look like the global slider at 60.
  Negative values soften fine detail, such as skin, while leaving larger
  shapes alone. Failures are a halo or step along a feathered edge, a
  different look at fit, 100% and in export, or smeared features. The tests
  measure numbers on synthetic texture; whether it looks the same as the
  global module is a matter of the eye.

## 6. Retouching and Lens Blur

Downloads the object removal and depth models once each.

- [ ] **Spot removal** (Phase 3) on real blemishes (sensor dust in a sky, a
  spot on skin, a small sign on a wall). Passes: heal leaves no visible
  edge or colour shift at 100% and in a full-size export; the automatic
  source picks a sensible place; clone copies texture exactly.

  *What this checks:* Spot removal covers a small blemish with a circle
  copied from elsewhere in the photo. Clone copies the source exactly; heal
  copies its texture but adjusts the colour and brightness so the edge
  blends into the surroundings. Shoebox picks a source whose surroundings
  look most like the spot's. Failures are a visible ring or colour shift, a
  source taken from an unsuitable area, or clone that softens the texture.
  The tests use drawn gradients, so real dust and skin need your eye.
- [ ] **Red-eye** (Phase 3) on a flash portrait (and a pet photo if there's
  one). Passes: the pupil loses its red without a ring, the iris and skin
  around it stay as they were, and pet eye covers the glow.

  *What this checks:* Red eye finds the red pupil inside the circle you
  place by how red it is compared with its brightness, then removes the red
  and darkens it. Skin is less red, so it should be left alone. Pet eye
  turns the whole circle dark grey, because animals' eye glow is green,
  yellow or white rather than red. Failures are a red ring left behind, a
  tinted iris or skin, or glow showing past the circle. Real flash photos
  are the only fair test.
- [ ] **Object removal** (from 2026-10-22; Spot removal → Remove, download
  the model from the panel once). On real photos, paint over: a person
  walking across a beach or a square, a power line across a sky (one long
  stroke, and in several), a sign or bin against a wall or hedge, a dust
  bunny in a clear sky, and something on a pattern (tiles, a fence, a
  brick wall). Passes:
  - the fill continues what's around it without a visible patch at fit,
    and at 100% the grain matches (a high-ISO raw especially: no smooth
    band, no speckle that's finer or more colourful than the photo's);
  - a full-size export matches what the proxy showed (same fill, sharper
    or not softer than the surroundings);
  - Feather and Opacity behave; Option-drag erases part of a removal and
    the rest is filled again; moving a removal moves its strokes;
  - reopening the photo shows the fills at once (from disk), and dragging
    other sliders never re-runs the model;
  - the panel's "Removing…" clears within about a second per removal.

  Note where it fails (regular patterns through wide holes are its weak
  spot) and how big an object can go before the fill looks smeared.

  *What this checks:* Object removal is inpainting: you paint over something
  and an AI model (MI-GAN) invents what was behind it from the surroundings.
  Shoebox adds grain to the fill so it matches the photo, and redoes the
  fill at full size for exports. Failures are a smooth or smeared patch,
  grain that doesn't match, regular patterns that don't line up, or an
  export fill that differs from the preview. The real model was only checked
  on drawn shapes and one photo, so real scenes need judging.
- [ ] **Lens Blur on real photos** (from 2026-10-22). Download the depth
  model from the Lens Blur section, then use a portrait, a street scene
  with depth, a close-up of flowers and a night shot with point lights.
  Passes:
  - Show depth: near things light, far dark, edges of people, hair and
    branches following the photo; the focus range tinted where clicked;
  - Set focus on the subject: it stays exactly as sharp as with Lens Blur
    off; the background blurs more the farther it is; no bright or
    coloured outline round the subject, and no sharp "cut-out" edge
    against the blur (look at hair and shoulders at 100%);
  - something nearer than the focus (a foreground branch) blurs over
    what's behind it, softly;
  - Highlight boost makes the night lights' bokeh discs brighter and
    rounder; Six blades makes them hexagons;
  - a mask over a wrongly placed part (a hand the model put too far, say)
    with Depth +30 brings it into focus;
  - drag Amount and Focus range: the view keeps up (expected about 10 ms a
    frame on the GPU, 10–20 under load); note the time to the first blur
    after opening a photo;
  - a full-size export compared with Develop at 100%: the same blur.

  *What this checks:* Lens Blur fakes a shallow depth of field. A depth
  model (Depth Anything V2) estimates how far away each part of the photo
  is, giving a depth map, and areas outside the focus range are blurred more
  the farther they are. Bokeh is the shape of out-of-focus lights, round or
  six-sided. Failures are a halo or cut-out edge round the subject, a
  wrongly judged depth, or a slow view. The tests use a fake depth model, so
  real scenes need your eye.

## 7. Lens and geometry

- [x] **Nikon's distortion convention** (lens corrections, 2026-10-21):
  confirmed on a NIKKOR Z 24-70mm f/2.8 S frame at 51 mm against the
  camera's own corrected JPEG: 2.5 px RMS with Shoebox's reading, against
  12.2 px for the reverse (DECISIONS, 2026-10-21).

  *What this checks:* Lens corrections bend the raw so that straight lines
  come out straight, using numbers the camera stores in each NEF (distortion
  coefficients, which say how far a point near the edge has to move). The
  open question was which way round Nikon means them: read the wrong way,
  they double the distortion instead of removing it. This was settled by
  matching a real 51 mm frame against the camera's own corrected JPEG.
  Shoebox's reading fitted to 2.5 px, against 12.2 px for the reverse.
- [x] **Distortion across the zoom range** (lens corrections, 2026-12-09):
  32 NEF + JPEG pairs from the 24-70 at 24 to 70 mm, from the tuning set,
  run through `examples/lens_probe.rs --compare`. With Lensfun applied the
  right way round (it had been backwards), its distortion fits the
  camera's JPEG on 25 of 30 frames: 2.7 px off on average, against 12.1 px
  for the NEF's coefficients. So the 24-70 takes Lensfun's distortion
  first (DECISIONS "Lens corrections: Lensfun the right way round").

  *What this checks:* A zoom distorts differently at each focal length:
  barrel (lines bow outwards) at the wide end, often pincushion (lines bow
  inwards) at the long end. At the wide end the NEF's own coefficients
  turned out to be wrong: they describe pincushion where the camera corrects
  barrel. Lensfun, a public database of lens profiles, fits everywhere.
- [ ] **Lens corrections against the camera's JPEG** (from 2026-12-09).
  Two parts:
  1. Open a few raws from each lens in Develop. Passes: each opens framed
     like its camera's JPEG (Compare with the JPEG, or the split's
     Original with lens corrections off), and Auto doesn't change the
     framing.
  2. For each lens other than the 24-70, shoot more NEF + JPG pairs (a
     scene with detail out to the corners, in focus, ISO ≤ 800) at a few
     focal lengths. Run `examples/lens_probe.rs --compare` on them, on APFS
     clones. Passes: the source Shoebox uses for that lens's distortion (the
     camera's numbers, or Lensfun's for lenses in `lens::LENSFUN_DISTORTION`)
     is the one closer to the JPEG. The 40mm f/2 and 85mm f/1.8 S have only
     two pairs each; other lenses have none.

  *What this checks:* Lens corrections are now on when a raw opens. A raw
  is meant to open framed like the camera's JPEG, so pressing Auto never
  makes it jump. Distortion comes either from numbers the camera writes
  into each NEF or from Lensfun's profile of the lens. Each lens has to be
  measured to know which fits better. For the 24-70 it's Lensfun's; for
  the 85mm the camera's, from two frames only.
- [ ] **Vignetting from the camera's data** (lens corrections, from
  2026-10-20), on an evenly lit wall or sky at the widest aperture.
  Passes: the corners match the centre with the correction on.

  *What this checks:* Vignetting is the darkening towards the corners that
  most lenses show, worst wide open. Shoebox brightens the corners by a gain
  read from the NEF's own lens data (Lensfun's where the camera gives none).
  Too little gain leaves dark corners. Too much leaves bright corners or a
  lighter ring. The tests can only check the maths on made-up numbers. Only
  a real, evenly lit frame from your lens shows whether the camera's figures
  really flatten it.
- [ ] **Sharp resampling** (lens corrections, 2026-11-07): export a NEF
  with lens corrections on (JPEG, full size) and view it at 100% beside
  the camera's JPEG and a 100% region in Develop. Passes: fine detail
  (foliage, text, fabric) as crisp as the camera's, no halos or ringing at
  hard edges (a bright window frame), and the region matches the export.

  *What this checks:* Correcting distortion moves every pixel slightly, so
  each one has to be worked out from its neighbours (resampling). Exports
  and 100% views use Catmull–Rom, a sharper method than the live view's
  plain blending. Done badly, this softens fine detail, or it adds halos and
  ringing: thin light or dark echoes beside hard edges. Shoebox holds each
  value within its four nearest pixels to stop that. Whether real foliage
  and text look as crisp as the camera's JPEG is something you have to judge
  by eye.
- [ ] **Auto-upright** (Phase 3) on real architecture (a tall building shot
  looking up, an interior, a horizon over water) and on photos without
  strong lines (a portrait, foliage). Passes: Auto straightens the first
  kind without looking stretched and leaves the second nearly alone; Level
  levels the horizon.

  *What this checks:* Auto-upright finds straight lines in the photo and
  turns and tilts the picture so that verticals stand up and horizons are
  level. What can go wrong: it can over-correct and make buildings look
  stretched or squashed. It can be fooled by stray lines and twist a
  portrait or foliage shot that had no real lines. Or it can miss a tilted
  horizon. The tests use drawn grids with known tilts. Real buildings,
  interiors and water have messier lines that only a person can judge.
- [ ] **Guided upright** (Phase 3) on real architecture. Passes: two guides
  along a tall building's edges make them vertical; a third along a
  roofline or horizon levels it too; the guides land where drawn on a NEF
  turned 90° and on one with lens corrections on; Escape shows the
  corrected photo and turning Guided on again shows the guides to move.

  *What this checks:* In Guided upright you draw two to four lines along
  edges that should be vertical or level, and Shoebox straightens the photo
  so that those lines are. While you draw, the photo is shown without its
  rotation and perspective, so the guides must land exactly where you put
  them. A failure looks like this: the guides sit off the edge you drew on,
  especially on a turned NEF or with lens corrections on, or the edges you
  traced still lean afterwards. The tests use synthetic lines. Real
  architecture needs your eye.
- [ ] **Volume deformation** (wide-angle face fix, from 2026-10-22) on real
  wide photos: a 14–20 mm group photo with faces at the edges and corners,
  a 24 mm street scene with buildings at the sides, and a
  portrait-orientation wide shot. Compare with the camera's or ViewPoint's
  output if there is one (no licensed editors needed: judge against the
  subject). Passes:
  - Spherical at 100% makes corner faces and round things round without
    the centre changing;
  - Cylindrical (horizontal) keeps the buildings' verticals straight;
  - Fix faces finds every face (note any missed or false ones), makes edge
    faces look natural, and leaves door frames, horizons and walls away
    from faces straight (note any bend where a line passes near a face);
  - the zoom it takes to stay filled is acceptable, a 100% region and a
    full-size export match the view, and the field of view shown matches
    the lens.

  *What this checks:* Wide-angle lenses stretch things near the edges, so
  faces in the corners look wide and egg-shaped. Volume deformation reshapes
  the frame. Spherical keeps round things round. Cylindrical keeps verticals
  straight. Fix faces corrects each face it finds and leaves the rest alone.
  The risks: faces that are missed or invented, lines bending where they
  pass near a face, too much zoom needed to fill the frame, or the export
  differing from the view. Whether a face looks natural can only be judged
  on real wide photos.

## 8. Merges

The library has no brackets, focus stacks or panoramas yet: shoot them (see
[Before you start](#before-you-start)). Work in an APFS clone of the
library, never the library itself. The merged DNGs are checked in other
raw editors here too.

### HDR merge

- [ ] **A hand-held 3-frame bracket of a window-lit interior** (from
  2026-10-22): −2, 0, +2 EV (the Z f's AE bracketing), hand-held, a room
  with a bright window and something dark in a corner. Select the three,
  Merge to HDR… (Ctrl+H), defaults. Passes:
  - the dialog lists the three with their exposures, the 0 EV one as the
    reference, and names `<first>-HDR.dng` beside the first;
  - note the time from Merge to the new photo selected (expected about 3 s
    for 3 × 24 MP on an idle M2 Max);
  - at 100%: no double edges anywhere, corners included (alignment); the
    window's view outside holds detail where the 0 EV NEF clipped; the
    dark corner is cleaner than the 0 EV NEF's (compare at the same
    exposure); no banding or seams where the frames hand over (the window
    frame, a lamp's falloff);
  - at the defaults it renders like the 0 EV NEF, the window rolled off;
    Auto brings the window down (exposure no lower than −2) and Highlights
    −100 shows the view outside;
  - the three NEFs are unchanged (Finder dates, and duplicate review
    doesn't pair the DNG with them); the DNG isn't stacked with them; Info
    lists them; ⌘Z sends it to the Trash.

  *What this checks:* Merge to HDR combines several exposures into one DNG
  that holds the window's bright view and the room's dark corners together.
  The frames are lined up first, because a hand-held camera moves between
  shots. A failure shows as double edges (misalignment), a clipped window,
  noisy shadows, or bands and seams where the merge switches from one frame
  to another. It also checks the merge only adds a file and leaves the NEFs
  alone. The tests use synthetic brackets, so real hand-held shots and a
  real window are needed.
- [ ] **A tripod bracket with a moving tree** (from 2026-10-22): five frames
  ±2 EV in steps of 1 EV on a tripod, branches moving in wind, a person
  walking through one frame if possible. Merge with Align off, then again
  with Align on (both Deghost Medium), and once with Deghost Off. Passes:
  - Deghost Medium: the branches and the person come out once, from the
    reference, without semi-transparent copies; the edge of the deghosted
    area isn't visible (feathered). Off shows the ghosts (the check
    works). Note any ghost left where the reference was clipped (the sky
    behind the branches): the basic deghosting doesn't look there;
  - Align on doesn't move a tripod bracket (no softening against Align off
    at 100%).

  *What this checks:* Things that move between frames, such as branches or a
  passer-by, show as faint see-through copies called ghosts. Deghosting
  finds the areas that changed and takes them from one frame only, the
  reference. The check looks for ghosts that are left, a visible edge round
  the deghosted area, and softening when Align is on for a tripod shot that
  did not move. Deghosting has nothing to compare against where the
  reference is blown out, such as bright sky behind branches. Real wind and
  real people show where that matters.
- [ ] **The DNG in another raw editor** (from 2026-10-22): open a merged DNG
  in darktable and in RawTherapee (never Lightroom or PhotoLab). Passes:
  - it opens as a linear raw, upright, with the reference's camera and lens
    in its metadata and colours like Shoebox's at the defaults;
  - the window's highlights are there (lower exposure by 2–3 EV): note
    whether either editor clips values above 1.0 before its own highlight
    tools (darktable's highlight reconstruction should be off for it);
  - `exiftool -XMP-shoebox:all` lists the sources and their BLAKE3s.

  (Shoebox's linear DNG export gets the same treatment in
  [Linear DNG exports](#9-export).)

  *What this checks:* The merged file is a linear DNG: a raw already turned
  into full colour but not yet given a look, stored as floating-point
  numbers so that values brighter than the sensor's white survive. Other
  editors must read it correctly. A failure looks like this: it opens
  rotated, with the wrong colours, without the camera and lens details, or
  with the window's extra highlights cut off at white. Only darktable and
  RawTherapee themselves can show how they read it.

### Focus stacking

- [ ] **A macro stack of 10–30 frames** (from 2026-10-22): a flower or an
  insect at close range on a tripod, focus shift shooting (or focusing by
  hand) from the nearest point to the farthest, wide open or near it.
  Select them all, Merge to Focus Stack…, Pyramid, Align on; then again
  with Depth map. Passes:
  - the dialog lists them with the middle one as the reference and names
    `<first>-Focus.dng` beside the first;
  - note the time from Merge to the new photo selected (expected about
    0.8 s a frame for 24 MP on an idle M2 Max, so 10–25 s) and the app's
    memory in Activity Monitor (expected to level off near 8 GB, not to
    grow with the frame count);
  - at 100%: sharp from the nearest petal to the farthest, no double edges
    anywhere (alignment through the breathing; check the corners); no
    bright or dark rims along edges between near and far (petal against
    background: the halos focus stacks are known for); no flicker of noise
    in the out-of-focus background (it should be as clean as a single
    frame's, or cleaner); fine hairs or bristles crossing something
    farther (Pyramid should keep them, Depth map may lose or ghost them:
    note which);
  - Pyramid against Depth map: colour and contrast of large smooth areas
    (Depth map should match a frame's exactly; note any shift with
    Pyramid), and which looks better where hairs overlap;
  - the edges: the result is a little smaller than a frame (cut to what
    every frame covers): note how much against the breathing between the
    first and last frames;
  - the frames are unchanged and not stacked with the DNG; Info lists them;
    ⌘Z sends it to the Trash.

  *What this checks:* Focus stacking combines frames focused at different
  distances into one that is sharp throughout. Pyramid mixes fine and coarse
  detail separately. Depth map picks whole pixels from the sharpest frame.
  Failure looks like double edges from focus breathing (the slight zoom as
  focus changes), bright or dark halos around petals, extra noise in the
  background, or lost or ghosted fine hairs. The result is also cropped
  slightly. The tests use a synthetic stack, so real insects, flowers and
  real memory use need checking by you.
- [ ] **A landscape with near and far** (from 2026-10-22): 3–5 frames
  hand-held or on a tripod, focused on a foreground rock or flowers, the
  middle distance and the horizon, at f/8–f/11. Passes:
  - merged with defaults: the foreground and the horizon both sharp; the
    sky smooth (no noise added, no blotches where frames hand over); the
    edge of the foreground against the distance without a halo;
  - hand-held: no doubled detail at the corners; a frame that couldn't be
    aligned is named in the notice;
  - a frame that's mostly sharp (the reference sharp nearly everywhere)
    doesn't make the stack softer than it: compare the stack with the
    sharpest frame at 100% in the middle distance (the noise estimate
    comes from the reference; note if fine texture is lost).

  *What this checks:* This is a short stack: a few frames focused on the
  foreground, the middle and the horizon. It checks that both ends come out
  sharp, that the sky is not given blotches or extra noise where frames hand
  over, and that there is no halo at the edge of the foreground. Hand-held,
  the corners must not double, and a frame that cannot be aligned should be
  named. A stack should never be softer than its sharpest frame. Real scenes
  test this in ways the synthetic stacks do not.

### Panorama

- [ ] **A hand-held 5-frame landscape row** (from 2026-10-22): the Z f and a
  lens Lensfun or the NEF knows (the 40 mm), portrait orientation, turning
  about a third of a frame each time, AE on so exposures differ a little, a
  horizon and some sky. Select the five, Merge to Panorama… (Ctrl+M),
  defaults. Passes:
  - the dialog lists the five and names `<first>-Pano.dng` beside the
    first. Note the time from Merge to the new photo selected (expected
    about 7–10 s for 6 × 24 MP on an idle M2 Max) and the size;
  - at 100% along every seam: no double edges, no step in brightness or
    colour (the sky especially: vignetting and exposure), no soft band;
  - the horizon is level and straight (Auto chose Cylindrical); the crop
    leaves no black corner. Try Spherical and Perspective (refused if it's
    wider than 120°) and Crop off (black outside the boundary);
  - the NEFs are unchanged, the DNG isn't stacked with them, Info lists
    them, Develop opens it without lens corrections offered for a lens, ⌘Z
    sends it to the Trash.

  *What this checks:* Merge to Panorama corrects each frame's lens, works
  out how the camera turned, and joins the frames along seams (the lines
  where one frame hands over to the next), blending across them. The
  projection decides how the curved view is laid flat: Cylindrical keeps
  verticals straight for a row. What can go wrong: double edges or
  brightness steps at the seams (exposure and vignetting differences show
  most in sky), a bent or tilted horizon, or black corners. The tests use
  synthetic frames, so a real hand-held row is needed.
- [ ] **A two-row 360°** (from 2026-10-22): hand-held or on a tripod head,
  two rows (about +20° and −20°) all the way round, 16–24 frames, in the
  order a person shoots them (along one row, back along the other).
  Passes:
  - it joins as one (no frame named as overlapping nothing), Auto chooses
    Spherical, the two ends meet at the back (the left and right edges
    continue each other, though they're not blended across), the horizon
    is level all round, no frame upside down or tilted;
  - note the time and the size (scaled to 150 MP if it would be larger:
    the notice says so) and the memory the app reaches (Activity Monitor).

  *What this checks:* This is a full circle in two rows, the hardest case
  for working out where every frame sits. Every frame has to find its place,
  and the two ends have to meet at the back. Failure looks like a frame
  refused as overlapping nothing, a frame upside down or tilted, a wavy
  horizon, or ends that do not line up. Spherical projection is needed for a
  view this large, and the result may be scaled down to the 150 MP limit.
  Only a real set shows the time and memory it needs.
- [ ] **A city scene with people moving** (from 2026-10-22): 3–4 frames of a
  street with people walking through the overlaps. Passes: no half people,
  no ghosts: each person comes out whole from one frame or not at all (the
  seams go round them). Note any cut through someone (the seams are found
  on a canvas of about a megapixel, so small figures in a huge panorama
  may still be cut).

  *What this checks:* People who walk between frames can come out cut in
  half or as ghosts if a seam passes through them. Shoebox places its seams
  where neighbouring frames agree (a graph cut), so they should run round a
  moving person and take them whole from one frame. The seams are worked out
  on a picture of about a megapixel, so small figures in a big panorama may
  still be cut. The test has one synthetic person. A real street shows how
  well this works.
- [ ] **A flat thing from several places** (from 2026-10-22): a mural or a
  long poster shot walking along it (3 frames), and a document scanned in
  overlapping parts. Passes: the notice says it was laid flat; straight
  edges stay straight; no seams.

  *What this checks:* When you walk along a mural or scan a document in
  parts, the camera moves sideways rather than turning, so a turning-camera
  model does not fit. Shoebox notices this and lays the frames flat on one
  plane instead (a homography, a mapping that keeps straight lines
  straight). Failure looks like bent edges, mismatched seams, or no notice
  that it was laid flat. The test uses a synthetic wall, so real murals and
  paper with their own texture and lighting are needed.
- [ ] **A lens Lensfun doesn't know** (from 2026-10-22): a row through an
  adapted manual lens (no EXIF lens). Passes: it still stitches (the
  notice says no lens profile was found). Note any vignetting banding at
  the seams and how far edges miss (no distortion correction).

  *What this checks:* Each panorama frame is normally lens-corrected first,
  using the NEF's data or a Lensfun profile. An adapted manual lens has
  neither, so the frames are joined uncorrected. They should still join,
  with a notice saying no profile was found. Without correction, uncorrected
  vignetting can show as darker bands at the seams, and uncorrected
  distortion as edges that do not quite meet. This records how bad that is
  in practice, to decide whether Shoebox should estimate the lens itself.

## 9. Export

Most checks above already compare an export with Develop; these cover
export itself.

- [ ] **Exports beside the original** (library and export, from
  2026-10-21). Export a NEF as JPEG beside the original; change the edit;
  Re-export; ⌘Z. Passes: the export lands in the NEF's folder, joins its
  stack (S), and shows in the Info panel; changing the edit makes it
  stale; Re-export puts the new one in place and the old one in the Trash;
  ⌘Z brings the old one back; the export opens in Preview with the right
  colours and metadata.

  *What this checks:* An export can go into the photo's own folder, where it
  joins the photo's stack as a variant and is tracked against the edit it
  came from. If you change the edit afterwards, the export is marked stale.
  Re-export writes the new file in the cache first, then in one undoable
  step moves the old one to the Trash and puts the new one in its place. A
  failure here would be an export that lands in the wrong place, doesn't
  join the stack, never goes stale, or can't be brought back with ⌘Z, or a
  file that shows wrong colours or is missing its camera details in Preview.
  The tests check this on synthetic files, so you need to see it work on a
  real NEF.
- [ ] **Exports outside the library** (library and export, from
  2026-10-21). Passes: they aren't listed in the Info panel, and a preset
  pointed at a folder inside the library is refused with a clear message.

  *What this checks:* A preset can instead send files to a folder outside
  the library (by default `~/Pictures/Shoebox Exports/<preset name>/`), for
  using elsewhere. Shoebox doesn't keep track of those files, so they
  shouldn't appear in the Info panel or ever go stale. A preset pointed at a
  folder inside the library is refused, because "beside the original" is the
  supported way to put exports in the library. A failure would be outside
  exports listed as if they were tracked, or a library folder quietly
  accepted, or refused with a message you can't follow. Only you can judge
  whether that message is clear.
- [ ] **Watermark and border** exports (Phase 2): a text and a PNG-logo
  watermark, in a full-size JPEG and a Web 2048 export. Passes: both look
  crisp at 100%.

  *What this checks:* Export presets can add a border round the photo and a
  watermark on it: a line of text drawn from a font, or a PNG logo that
  keeps its transparency. Both are placed after the photo is resized, so a
  Web 2048 export should be as sharp as a full-size one. A failure would be
  soft or jagged text, a logo with a rough edge or a box behind it, or a
  watermark that looks blurred in the smaller export. The tests can confirm
  the pixels are placed, but whether they look crisp at 100% is for your
  eye.
- [ ] **Soft proofing** (Phase 2) on a few very saturated photos (flowers,
  neon, sunsets), with S on and sRGB chosen. Passes: the preview matches an
  sRGB JPEG export of the same edit opened in Preview, and Gamut marks the
  colours that changed.

  *What this checks:* Soft proofing (S in Develop) previews how the edit
  will look once it's exported into a smaller colour space such as sRGB.
  Very saturated colours that sRGB can't hold get clipped, and the Gamut
  option paints those areas magenta. You're checking that the preview tells
  the truth. A failure is a preview whose colours differ from the real sRGB
  JPEG opened in Preview, or a Gamut overlay that marks the wrong areas or
  misses some. The tests compare the code with itself, so only a real
  saturated photo seen beside a real export shows whether they match.
- [ ] **AVIF exports** (from 2026-10-22). Export a saturated photo (flowers,
  a sunset) as Display P3 and as sRGB AVIF at the defaults (quality 85,
  10-bit, speed 6). Passes:
  - both open in Preview and Photos with Develop's colours, matching a P3
    JPEG of the same edit;
  - at 100%, skies show no banding and detail holds up close to JPEG 92;
  - note the time per 24 MP photo on an idle Mac (expected 2–3 s with the
    render);
  - with "All" metadata, Finder's Get Info shows the camera, lens and date.

  Export one beside the original too, for
  [An AVIF from an iPhone](#1-library-and-files).

  *What this checks:* AVIF is a newer image format that holds more colour
  depth (10 bits here) than JPEG in a smaller file. Shoebox writes it in
  sRGB or Display P3 (the wider colour space of Mac screens) and labels
  which one it used. Failures would be colours that look wrong in Preview or
  Photos because the file is mislabelled, banding (visible steps) in smooth
  skies, detail smeared at the default quality, a slow export, or camera
  details missing in Finder. Synthetic tests check the file's structure and
  colour codes, but banding, detail and how the colours look need a real
  photo and your eye.
- [ ] **Linear DNG exports** (from 2026-10-22). Export a high-ISO NEF twice,
  once with AI denoise at Strength 100 and once without it. Open both in
  Preview and in darktable or RawTherapee (never Lightroom or PhotoLab).
  Passes:
  - white balance and colours look like that editor's rendering of the NEF
    itself;
  - the AI one is clean at 100%, with no smearing or colour blotches;
  - the editor finds the lens from EXIF (darktable's lens correction
    module);
  - a photo shot in portrait orientation comes out upright;
  - Finder shows a thumbnail.

  Note the file size, and how bright it looks next to the NEF in each
  editor (no BaselineExposure is written).

  *What this checks:* A linear DNG is a raw-like file that stores the photo
  after demosaicing (turning the sensor's single-colour pixels into full
  colour) and AI denoise, but before any other part of the edit. It's meant
  as an archive copy that keeps Shoebox's noise reduction, which other raw
  editors such as darktable can then develop from scratch. Failures would be
  wrong white balance or colours in another editor, smearing or colour
  blotches from the denoise, a missing lens profile, a sideways portrait, or
  no Finder thumbnail. No brightness hint is written, so the note on how
  bright it looks records how far other editors' defaults drift. Only real
  files in other editors can show this.
- [ ] **A Shoebox linear DNG reopened** (from 2026-10-22). Export a
  high-ISO NEF as a linear DNG beside the original, once with AI denoise at
  100 and once at 40. Passes:
  - each joins the NEF's stack as a variant, listed in the Info panel;
    changing the edit flags it stale, and Re-export replaces it (⌘Z brings
    the old one back), as in [Exports beside the original](#9-export);
  - its thumbnail and loupe look like the NEF's default rendering;
  - in Develop it renders like the NEF at the same settings, the noise as
    clean as the NEF's with AI denoise; Detail says "AI denoise: in this
    linear DNG (100%)" (or 40%), and Raw offers only the levels;
  - exported again (JPEG, and linear DNG), the files match a JPEG exported
    from the NEF with AI denoise at the same strength.

  *What this checks:* A linear DNG exported beside its NEF becomes a library
  photo itself, and Develop opens it as a raw that has already been
  demosaiced and denoised. So the raw settings that no longer apply are
  hidden (Raw offers only the levels), and Detail says how much AI denoise
  is already baked in. Failures would be a DNG that doesn't stack or go
  stale like other exports, renders brighter, darker or in different colours
  from its NEF, or gets denoised a second time. Exports made from it should
  match exports made from the NEF. This needs a real high-ISO raw and your
  eye on the noise.

## 10. Last: the gate verdicts and goldens

Once everything above is done and the 30 are edited.

- [ ] **Daily driver for low-ISO shots** (Phase 2 gate; added 2026-10-22
  from EDITING-SPEC's roadmap). Take a real low-ISO shoot through Shoebox
  start to finish: cull, edit, export. Passes: nothing missing or broken
  sends you to another editor. The spec gives no number: note what you
  judged on and anything that got in the way.

  *What this checks:* Photo editing was built in four phases, each ending at
  a gate: a test on real photos that must pass before a release can say that
  phase is done (EDITING-SPEC, "Performance, testing and roadmap"). This is
  the gate for Phase 2, the everyday editor. Its verdict decides whether
  Shoebox can be your normal editor for well-lit, low-ISO photos, from
  culling through editing to export. A failure is anything that sends you to
  another program because something is missing, broken or too slow. The spec
  gives no number, so only your own use of a real shoot can decide it.
- [ ] **The 30-NEF review** (Phase 3 gate, EDITING-SPEC's definition of
  done; added 2026-10-22). Review the 30 at 100% and at fit-to-screen, in
  two passes: Pass 1 judges Shoebox's Auto rendering with no manual edits;
  Pass 2 judges each photo edited normally. The camera's own JPEG of each
  frame is the only outside reference. Passes: acceptable on at least 27
  of 30 in each pass. Note the ones that fail and why.

  *What this checks:* This is the gate for Phase 3, and the spec's
  definition of done for the editor as a whole: whether Shoebox can replace
  PhotoLab. Its verdict decides whether Phase 3 can be called finished. You
  judge 30 chosen NEFs twice. First you judge what Auto gives with no help,
  then what a normal edit gives, using the camera's own JPEG as the only
  outside reference. A photo fails if its colour, tone, noise or detail
  isn't acceptable to you, and at least 27 of the 30 must pass each time.
  Whether a photo looks acceptable is a matter of the eye that no test can
  settle.
- [ ] **Golden images of the 30** (Phase 1, deferred 2026-10-20). Once
  they're edited, put the NEFs and their edit files
  (`.shoebox/edits/<name>.NEF.json`) in one folder, then store the
  goldens:
  `SHOEBOX_GOLDEN_DIR=<folder> SHOEBOX_GOLDEN_BLESS=1 cargo test -p shoebox-develop --test golden real_goldens`.
  From then on, the same command without `SHOEBOX_GOLDEN_BLESS` catches
  any change to the renders.

  *What this checks:* Golden images are stored reference renders of your 30
  edited NEFs. Later test runs render the same files and edits again and
  compare them with the goldens using ΔE2000, a standard measure of how far
  apart two colours look. The run fails if the average difference is above
  0.5 or any one pixel's is above 3. This catches code changes that alter
  your photos without anyone noticing. Saving them ("blessing") records
  whatever renders today, so do it only once the 30 look right to you. The
  real files never go into git, so only you can store them.

## 11. iCloud Photos (a test macOS account)

Independent of the others: PhotoKit only opens the Mac's own Photos
library, so these run in a separate macOS user account whose Photos
library is a test library (CLAUDE.md, safety rule 9), never in yours.

- [ ] **The Photos probe** (PHOTOS-SPEC Phases 0 and 3; added 2026-10-23).
  Set up once:
  1. System Settings → Users & Groups: add a standard user, "Shoebox Test".
     Log in to it. For the iCloud facts, sign it in to a throwaway Apple ID
     with iCloud Photos on; without one the probe still runs, but no asset
     has a cloud id (fact 2) and nothing downloads from iCloud.
  2. In its Photos: import `cargo run -p shoebox-fixtures -- <empty
     folder>`'s photos, a few screenshots (no EXIF date) and a short movie;
     make an album **Shoebox test library** and one inside a folder
     (`Trips › Japan`); favourite two photos, hide one, and edit one in
     Photos (Adjust, then Done).
  3. Build the bundle in your own account (`scripts/bundle-macos.sh`), copy
     `target/release/bundle/Shoebox.app` to `/Users/Shared`, and in the test
     account run
     `/Users/Shared/Shoebox.app/Contents/MacOS/Shoebox --photos-probe /Users/Shared/probe`
     (a new folder). Allow Photos access when asked.

  Passes: `report.txt` says fact 1 "same bytes" for every sample, fact 2
  names how many assets have cloud ids (all of them with iCloud on), the
  edit shows under "Edits by who made them" as Photos', the albums are
  listed with their folders; the sync copies every planned asset (hidden and
  untouched burst frames left out, the screenshots "dated by Photos"), "Sync
  again" has 0 new, and "Undone" leaves 0 records. Then run it again into
  another new folder with `--keep` after the folder, and look at
  `<folder>/library`: day folders named as card imports are, each Live
  Photo's movie beside its photo, the edited photo's `-photos` copy beside
  it and dated as it is (in its day, not under Undated), the favourites rated ★5 and the album photos in its event (open the
  folder in Shoebox in the test account to see). Copy `report.txt` into
  DECISIONS ("iCloud Photos: PhotoKit").

  *What this checks:* PhotoKit is Apple's framework for reading and writing
  the Photos library. It can only open the Mac's own library, so it runs in
  a separate macOS user account with a throwaway test library. The probe is
  a hidden mode of the app. It refuses any library without a `Shoebox test
  library` album, then checks what the iCloud design relies on and writes
  the results to `report.txt`. It checks that an original downloaded twice
  comes back with the same bytes, so repeats can be spotted, and how many
  photos have a cloud id (a lasting iCloud identity for each photo). It also
  checks whether edits made in Photos are recognised as Photos'. It then
  copies the library in and undoes the copy. Failures are different bytes,
  missing cloud ids, photos left out or wrongly dated, a second sync finding
  new photos, or an undo that leaves records behind. The automated tests use
  only a fake Photos library.
- [ ] **Import from iCloud Photos in the app** (PHOTOS-SPEC Phase 4; added
  2026-10-23), in the test account, after the probe. Open
  `/Users/Shared/Shoebox.app` with `SHOEBOX_DATA_DIR` pointing at a scratch
  folder, add an empty library folder, then Tasks › Import › iCloud
  Photos › Find photos. Passes: the counts match the probe's plan; the
  album table shows the albums with their folders; Import copies them with
  progress and a speed; Stop part-way keeps what's copied and the next
  Find photos offers only the rest; quitting mid-copy asks first; the Info
  panel says "From iCloud Photos" on a copy; favourites have ★5, the
  album's photos are in its event; History's Undo takes the copies back.

  *What this checks:* This is the same copy as the probe's, done through the
  Import screen. It lists what's in Photos, shows each album and what it
  will become (an event by default), then downloads the originals and copies
  them into the library with progress. Each copied photo is recorded, so the
  next run offers only what's new. A failure would be counts that differ
  from the probe's, Stop or Quit losing or repeating photos, missing ★5
  ratings for favourites or album events, or an Undo in History that doesn't
  take the copies back out. The tests run this against a fake library, so
  real PhotoKit behaviour needs the test account.
- [ ] **Send to Photos** (PHOTOS-SPEC Phase 5; added 2026-10-23), in the
  test account, after the import. Edit a photo that came from Photos and
  one of the library's own (a fixture NEF) in Develop; select both, Send to
  Photos…. Passes: the table says "An edit of its photo in Photos" and "A
  new photo in Photos"; macOS asks to allow the change; in Photos the
  edited one shows the edit and Image › Revert to Original brings the
  original back; the NEF is a new JPEG with its date; with "Add to the
  album" it's in that album. Sending again: "up to date"; change the edit
  and send: "Updates what was sent before", and Photos has no second copy.
  Find photos in Import: nothing new. ⌘Z: macOS asks to delete the new one
  (Recently Deleted) and the edit is reverted. Also edit the photo edited
  earlier in Photos and send it: the table warns its Photos edit is
  replaced and names the `-photos` copy.

  *What this checks:* Send to Photos (a "push") is the only way Shoebox
  changes your Photos library. A photo that came from Photos gets Shoebox's
  edit applied as an edit Photos can revert. A photo of the library's own
  goes in as a new JPEG. The dialog's table says which will happen before
  anything is sent. You're checking that sending again updates rather than
  duplicates, that ⌘Z removes or reverts in Photos, and that a later import
  doesn't bring sent photos back. When the photo already had an edit made in
  Photos, the table should warn that the edit will be replaced and name the
  `-photos` copy, the library's saved copy of how Photos rendered it. Real
  PhotoKit writes, and macOS's own permission prompts, only happen in the
  test account.

