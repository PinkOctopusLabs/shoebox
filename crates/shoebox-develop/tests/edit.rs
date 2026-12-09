//! The edit document: defaults left out, unknown modules kept, history.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use serde_json::json;
use shoebox_develop::cpu::gamut;
use shoebox_develop::edit::{
    EditDoc, EditError, FileRef, PROCESS_VERSION, Profile, SCHEMA, Settings, Source, WbMode,
};
use shoebox_develop::lens::VERSION as LENS_VERSION;
use shoebox_develop::standard::STANDARD_VERSION;

/// The render hash of `s` as `hash_of` builds it, with the output gamut
/// step's version `gamut` (None: left out), Standard's `standard` and lens
/// corrections' `lens`.
fn hash_with(s: &Settings, gamut: Option<u32>, standard: Option<u32>, lens: Option<u32>) -> String {
    let mut v = json!({ "process_version": PROCESS_VERSION, "settings": s.to_value() });
    if let Some(g) = gamut {
        v["gamut"] = json!(g);
    }
    if let Some(k) = standard {
        v["standard"] = json!(k);
    }
    if let Some(l) = lens {
        v["lens"] = json!(l);
    }
    blake3::hash(&serde_json::to_vec(&v).unwrap())
        .to_hex()
        .to_string()
}

#[test]
fn standard_carries_its_version_into_the_hash() {
    let mut s = Settings::default();
    s.modules.input_colour.profile = Profile::Standard;
    let got = EditDoc::settings_hash(&s);
    assert_eq!(
        got,
        hash_with(
            &s,
            Some(gamut::VERSION),
            Some(STANDARD_VERSION),
            Some(LENS_VERSION)
        )
    );
    assert_ne!(
        got,
        hash_with(&s, Some(gamut::VERSION), None, Some(LENS_VERSION))
    );
    // A bump of Standard's version changes the hash.
    assert_ne!(
        got,
        hash_with(
            &s,
            Some(gamut::VERSION),
            Some(STANDARD_VERSION + 1),
            Some(LENS_VERSION)
        )
    );
    let mut m = s.clone();
    m.modules.input_colour.profile = Profile::Matrix;
    assert_ne!(got, EditDoc::settings_hash(&m));
}

/// Lens corrections are on by default (a raw opens framed as its camera's
/// JPEG is). Settings are hashed as differences from the defaults, so the
/// hash carries lens corrections' version while they're on: an edit that
/// never touched them still goes stale when what they do changes.
#[test]
fn lens_corrections_are_on_and_carry_their_version() {
    let s = Settings::default();
    assert!(s.modules.lens.enabled);
    let got = EditDoc::settings_hash(&s);
    let standard = Some(STANDARD_VERSION);
    assert_eq!(
        got,
        hash_with(&s, Some(gamut::VERSION), standard, Some(LENS_VERSION))
    );
    assert_ne!(got, hash_with(&s, Some(gamut::VERSION), standard, None));
    assert_ne!(
        got,
        hash_with(&s, Some(gamut::VERSION), standard, Some(LENS_VERSION + 1))
    );
    // Off: no version, and a hash of its own.
    let mut off = s.clone();
    off.modules.lens.enabled = false;
    assert_eq!(
        EditDoc::settings_hash(&off),
        hash_with(&off, Some(gamut::VERSION), standard, None)
    );
    assert_ne!(EditDoc::settings_hash(&off), got);
}

/// The output gamut step changes every raw render, whatever the profile,
/// so every edit's hash carries its version, and a bump changes it.
#[test]
fn every_profile_carries_the_output_gamut_version() {
    let mut camera_match = Settings::default();
    camera_match.modules.input_colour.profile = Profile::CameraMatch;
    let mut dcp = Settings::default();
    dcp.modules.input_colour.profile = Profile::Dcp;
    dcp.modules.input_colour.dcp = Some(FileRef {
        name: "Test Sensor Landscape.dcp".into(),
        blake3: "ab".repeat(32),
    });
    let mut matrix = Settings::default();
    matrix.modules.input_colour.profile = Profile::Matrix;
    for (name, s) in [
        ("camera match", &camera_match),
        ("dcp", &dcp),
        ("matrix", &matrix),
    ] {
        let got = EditDoc::settings_hash(s);
        assert_eq!(
            got,
            hash_with(s, Some(gamut::VERSION), None, Some(LENS_VERSION)),
            "{name}"
        );
        assert_ne!(got, hash_with(s, None, None, Some(LENS_VERSION)), "{name}");
        assert_ne!(
            got,
            hash_with(s, Some(gamut::VERSION + 1), None, Some(LENS_VERSION)),
            "{name}: a bump must change the hash"
        );
    }
    // Two edits differing only in profile hash apart.
    assert_ne!(
        EditDoc::settings_hash(&camera_match),
        EditDoc::settings_hash(&dcp)
    );
}

fn doc() -> EditDoc {
    EditDoc::new(Source {
        path: "2026/2026-10/DSC_1234.NEF".into(),
        blake3: "9f2c".into(),
        size: None,
        camera: Some("NIKON Z f".into()),
        lens: None,
    })
}

fn parsed(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn an_untouched_edit_stores_no_settings() {
    let d = doc();
    let v = parsed(&d.to_json());
    assert_eq!(
        v,
        json!({
            "schema": 1,
            "process_version": 1,
            "source": { "path": "2026/2026-10/DSC_1234.NEF", "blake3": "9f2c", "camera": "NIKON Z f" },
            "copy": { "id": "main", "name": "Master" }
        })
    );
    assert!(d.settings().is_default());
    assert_eq!(EditDoc::from_json(&d.to_json()).unwrap(), d);
}

#[test]
fn only_changed_values_are_written() {
    let mut d = doc();
    assert!(d.change("Exposure +0.70", |s| s.modules.exposure.ev = 0.7));
    assert!(d.change("Crop", |s| s.geometry.crop = [0.0, 0.0, 1.0, 0.5]));
    let v = parsed(&d.to_json());
    assert_eq!(v["modules"], json!({ "exposure": { "ev": 0.7 } }));
    assert_eq!(v["geometry"], json!({ "crop": [0.0, 0.0, 1.0, 0.5] }));
    assert_eq!(v["history"].as_array().unwrap().len(), 2);
    assert_eq!(v["history"][0]["label"], "Exposure +0.70");
    let back = EditDoc::from_json(&d.to_json()).unwrap();
    assert_eq!(back, d);
    assert_eq!(back.render_hash(), d.render_hash());
}

#[test]
fn a_change_that_changes_nothing_is_no_step() {
    let mut d = doc();
    assert!(!d.change("Nothing", |s| s.modules.exposure.ev = 0.0));
    assert!(!d.can_undo());
}

#[test]
fn undo_redo_jump_and_branching() {
    let mut d = doc();
    d.change("A", |s| s.modules.exposure.ev = 1.0);
    d.change("B", |s| s.modules.white_balance.mode = WbMode::Daylight);
    d.change("C", |s| s.geometry.rotate = -0.8);
    let hash_c = d.render_hash();
    assert!(d.undo());
    assert_eq!(d.settings().geometry.rotate, 0.0);
    assert_eq!(d.settings().modules.white_balance.mode, WbMode::Daylight);
    assert!(d.undo() && d.undo() && !d.undo());
    assert!(d.settings().is_default());
    assert_eq!(d.render_hash(), doc().render_hash());
    assert!(d.jump(3));
    assert_eq!(d.render_hash(), hash_c);
    assert!(!d.redo());

    // Undo twice, then a new change drops B and C.
    d.jump(1);
    d.snapshot("after A");
    let saved = EditDoc::from_json(&d.to_json()).unwrap();
    assert_eq!(saved.at(), 1);
    assert!(saved.can_redo());
    assert_eq!(saved.settings(), d.settings());
    d.change("D", |s| s.modules.exposure.ev = 2.0);
    let labels: Vec<_> = d.history().iter().map(|s| s.label.as_str()).collect();
    assert_eq!(labels, ["A", "D"]);
    assert!(!d.can_redo());
    assert_eq!(d.snapshots.len(), 1);
}

#[test]
fn snapshots_outlive_the_history_they_were_taken_in() {
    let mut d = doc();
    d.change("A", |s| s.modules.exposure.ev = 1.0);
    d.change("B", |s| s.modules.white_balance.mode = WbMode::Daylight);
    d.snapshot("A and B");
    let ab = d.settings().clone();
    // Back to A and a different B: the snapshot's steps are gone, its
    // settings aren't.
    d.undo();
    d.change("B'", |s| s.geometry.rotate = 2.0);
    assert_eq!(d.history().len(), 2);
    assert_eq!(d.snapshot_settings(0).as_ref(), Some(&ab));
    let saved = EditDoc::from_json(&d.to_json()).unwrap();
    assert_eq!(saved.snapshot_settings(0).as_ref(), Some(&ab));
    // Restoring is a step of its own, so it can be undone.
    assert!(d.restore(0));
    assert_eq!(d.settings(), &ab);
    assert_eq!(d.history().last().unwrap().label, "Snapshot: A and B");
    assert!(!d.restore(0), "already there");
    assert!(d.undo());
    assert_eq!(d.settings().geometry.rotate, 2.0);

    d.rename_snapshot(0, "Warm");
    assert_eq!(d.snapshots[0].name, "Warm");
    d.remove_snapshot(0);
    assert!(d.snapshots.is_empty());
}

#[test]
fn a_drag_after_a_snapshot_is_a_new_step() {
    let mut d = doc();
    d.change("Exposure", |s| s.modules.exposure.ev = 0.1);
    d.snapshot("one");
    d.amend("Exposure", |s| s.modules.exposure.ev = 0.4);
    assert_eq!(d.history().len(), 2);
    assert_eq!(d.snapshot_settings(0).unwrap().modules.exposure.ev, 0.1);
}

#[test]
fn a_drag_is_one_step() {
    let mut d = doc();
    d.change("Exposure", |s| s.modules.exposure.ev = 0.1);
    for ev in [0.2, 0.3, 0.5] {
        d.amend(&format!("Exposure {ev:+.2}"), |s| {
            s.modules.exposure.ev = ev
        });
    }
    assert_eq!(d.history().len(), 1);
    assert_eq!(d.history()[0].label, "Exposure +0.50");
    assert!(d.undo());
    assert!(d.settings().is_default());
    assert!(d.redo());
    assert_eq!(d.settings().modules.exposure.ev, 0.5);
    // Dragged back to where it started: the step goes away.
    d.amend("Exposure", |s| s.modules.exposure.ev = 0.0);
    assert!(d.history().is_empty());
}

#[test]
fn modules_from_a_newer_build_are_kept() {
    let text = json!({
        "schema": 1,
        "process_version": 1,
        "source": { "path": "a.NEF", "blake3": "00" },
        "modules": {
            "exposure": { "ev": 0.5 },
            "a_later_module": { "focus": 20 }
        },
        "geometry": { "rotate": 1.5 }
    })
    .to_string();
    let mut d = EditDoc::from_json(&text).unwrap();
    assert_eq!(d.settings().modules.exposure.ev, 0.5);
    assert!(d.settings().modules.exposure.enabled);
    assert_eq!(d.settings().geometry.crop, [0.0, 0.0, 1.0, 1.0]);
    d.change("More", |s| s.modules.exposure.ev = 1.0);
    let v = parsed(&d.to_json());
    assert_eq!(v["modules"]["a_later_module"], json!({ "focus": 20 }));
    assert_eq!(v["copy"]["id"], "main");
}

#[test]
fn newer_schemas_and_junk_are_refused() {
    let newer = json!({ "schema": SCHEMA + 1, "process_version": 9, "source": {} }).to_string();
    assert!(matches!(
        EditDoc::from_json(&newer),
        Err(EditError::Newer(_))
    ));
    assert!(EditDoc::from_json("{").is_err());
}

#[test]
fn history_that_disagrees_with_the_settings_is_dropped() {
    let mut d = doc();
    d.change("A", |s| s.modules.exposure.ev = 1.0);
    let mut v = parsed(&d.to_json());
    v["modules"]["exposure"]["ev"] = json!(3.0);
    let back = EditDoc::from_json(&v.to_string()).unwrap();
    assert_eq!(back.settings().modules.exposure.ev, 3.0);
    assert!(back.history().is_empty());
}

#[test]
fn render_hash_ignores_history_and_names() {
    let mut a = doc();
    a.change("one", |s| s.modules.exposure.ev = 1.0);
    let mut b = doc();
    b.change("x", |s| s.modules.exposure.ev = 0.5);
    b.change("y", |s| s.modules.exposure.ev = 1.0);
    b.copy.name = "Other".into();
    assert_eq!(a.render_hash(), b.render_hash());
    b.change("z", |s| s.geometry.aspect = "3:2".into());
    assert_ne!(a.render_hash(), b.render_hash());
    assert_eq!(Settings::default().to_value(), json!({}));
}

#[test]
fn copy_operations_are_not_replayed() {
    // Each step would double the document; replay refuses, history goes.
    let mut d = doc();
    d.change("A", |s| s.modules.exposure.ev = 1.0);
    let mut v = parsed(&d.to_json());
    let bomb = json!([{ "op": "copy", "from": "/modules", "path": "/modules/x" }]);
    let mut steps = v["history"].as_array().unwrap().clone();
    for _ in 0..64 {
        steps.push(json!({ "t": "", "label": "x", "patch": bomb }));
    }
    v["history"] = json!(steps);
    let back = EditDoc::from_json(&v.to_string()).unwrap();
    assert!(back.history().is_empty());
    assert_eq!(back.settings().modules.exposure.ev, 1.0);
}

/// A copy's history starts from where it was copied: it replays to its
/// settings, so it survives being written and read back.
#[test]
fn a_copys_history_starts_where_it_was_copied() {
    let mut master = doc();
    master.change("Exposure +1.00", |s| s.modules.exposure.ev = 1.0);
    let mut copy = master.copy_of("copy-1", "Copy 1");
    assert_eq!(copy.history().len(), 1);
    assert_eq!(copy.history()[0].label, "Copied from Master");
    copy.change("Rotate right", |s| s.geometry.quarter = 1);
    let back = EditDoc::from_json(&copy.to_json()).unwrap();
    assert_eq!(back.history().len(), 2, "kept on reading back");
    assert_eq!(back.settings(), copy.settings());
    // A copy of an untouched edit starts with no history.
    assert!(doc().copy_of("copy-2", "Copy 2").history().is_empty());
}
