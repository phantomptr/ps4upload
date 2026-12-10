//! Remote Play packets from a PS4 (or anything on the network posing as one): the session's
//! protobuf messages (`proto::decode`), Takion A/V packets (`parse_av_v9`) fed on into the video
//! and audio assemblers, the audio header, keyboard events, the registration answer and a typed
//! PIN; and what the app's own page sends the engine over its WebSocket (`rp_ws`).
#![no_main]

use libfuzzer_sys::fuzz_target;
use ps4upload_engine::rp_ws;
use ps4upload_rp::rp_regist;
use ps4upload_rp::rp_stream::crypto::KeyState;
use ps4upload_rp::rp_stream::{audio, keyboard, proto, takion, AudioAssembler, FrameAssembler};

fuzz_target!(|data: &[u8]| {
    let _ = proto::decode(data);
    let _ = audio::AudioHeader::parse(data);
    if data.len() >= 2 {
        let _ = keyboard::parse(u16::from_le_bytes([data[0], data[1]]), &data[2..]);
    }
    let _ = rp_regist::parse_registration(data);
    let text = String::from_utf8_lossy(data);
    let _ = rp_regist::parse_manual_pin(&text);
    let _ = rp_ws::parse_client_text(&text);
    let _ = rp_ws::parse_pad_binary(data);

    // A run of A/V packets: the input split on 0xFF 0xFE into packets, as a stream delivers them.
    let mut keys = KeyState::default();
    let mut video = FrameAssembler::new();
    let mut sound = AudioAssembler::default();
    for pkt in data.split(|&b| b == 0xFE).take(64) {
        if let Some(p) = takion::parse_av_v9(pkt, &mut keys) {
            let _ = video.push(&p);
            let _ = sound.push(&p);
        }
    }
});
