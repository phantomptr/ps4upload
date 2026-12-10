//! What the Play Together hub reads from strangers on the internet: an engine's room card (the
//! `host` message's body), a rooms list query, a STUN packet, the client header, a room name,
//! and the owner's control file and geo table (read from disk, but text all the same).
#![no_main]

use libfuzzer_sys::fuzz_target;
use ps4upload_hub::{client, geo, names, rooms, stun};

fuzz_target!(|data: &[u8]| {
    let _ = stun::parse_binding_request(data);
    let _ = stun::decode_xor_mapped_address(data);
    let text = String::from_utf8_lossy(data);
    let words = vec!["badword".to_string()];
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(data) {
        let _ = rooms::parse_card(&v, &words);
    }
    let _ = rooms::parse_list_query(&text);
    let _ = rooms::parse_control(&text);
    let _ = rooms::valid_ck(&text);
    let _ = rooms::valid_codec(&text);
    let _ = rooms::valid_net(&text);
    let _ = rooms::valid_console_pk(&text);
    let _ = rooms::has_address(&text);
    let _ = rooms::code_key(&text);
    let _ = names::clean_name(&text, 1, 24, &words);
    let _ = client::Gate::parse(&text);
    let _ = client::Version::parse(&text);
    let _ = geo::Region::parse(&text);
    let _ = geo::Geo::parse(&text);
});
