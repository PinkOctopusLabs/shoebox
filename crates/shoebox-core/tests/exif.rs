use shoebox_core::exif;
use shoebox_fixtures::{Dng, Shot};

fn shot() -> Shot {
    Shot {
        datetime: "2026:05:01 20:30:02",
        subsec: "65",
        orientation: 1,
        serial: "1234567",
    }
}

#[test]
fn exposure_bias_is_read() {
    let bytes = Dng {
        bias: Some((-2, 3)),
        shot: Some(shot()),
        ..Dng::new(64, 48)
    }
    .write(|_, _| 1000);
    assert!((exif::exposure_bias(&bytes).unwrap() + 2.0 / 3.0).abs() < 1e-9);
    let none = Dng {
        shot: Some(shot()),
        ..Dng::new(64, 48)
    }
    .write(|_, _| 1000);
    assert_eq!(exif::exposure_bias(&none), None);
}
