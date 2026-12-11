//! AudioToolbox for real, on a Mac (the iPhone app's code, built for macOS). Nothing is played.

use super::super::audio::{AudioCodecs, AAC_FRAME};
use super::AudioToolbox;

#[test]
fn the_devices_codecs_open_and_encode_aac() {
    let (_dec, mut enc) = AudioToolbox.open(2, 160).expect("AudioToolbox opens");
    // One second of a 440 Hz tone, 10 ms at a time.
    let mut aac = Vec::new();
    for block in 0..100usize {
        let pcm: Vec<i16> = (0..480)
            .flat_map(|i| {
                let t = (block * 480 + i) as f64 / 48_000.0;
                let s = ((t * 440.0 * std::f64::consts::TAU).sin() * 12_000.0) as i16;
                [s, s]
            })
            .collect();
        enc.encode(&pcm, &mut aac).expect("encodes");
    }
    let expect = 48_000 / AAC_FRAME;
    assert!(
        aac.len() + 3 >= expect && aac.len() <= expect,
        "{} frames",
        aac.len()
    );
    assert!(aac.iter().all(|f| !f.is_empty() && f.len() < 2048));
    assert!(enc.delay() > 0, "AudioToolbox reports its priming");
}
