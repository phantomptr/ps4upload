//! What arrives from a PS4 over AVA1: a frame header, every core AVA1 message, and every one of
//! PS4Upload's own (the generated `ps4upload_ava1::gen` codecs), decoded from arbitrary bytes;
//! what decodes is encoded again and must decode to the same value.
#![no_main]

use ava1::wire::Message;
use libfuzzer_sys::fuzz_target;
use ps4upload_ava1::app_gen as app;

/// Decodes `T` and, when it decodes, checks that its encoding decodes to the same value.
fn round<T: Message + PartialEq + std::fmt::Debug>(b: &[u8]) {
    if let Ok(m) = T::decode(b) {
        if let Ok(again) = m.to_bytes() {
            let back = T::decode(&again).expect("an encoded message decodes");
            assert_eq!(back, m, "decode(encode(m)) != m");
        }
    }
}

fuzz_target!(|data: &[u8]| {
    if let Some(h) = data.get(..ava1::frame::HEADER_LEN) {
        let _ = ava1::frame::Header::decode(h.try_into().unwrap());
    }
    let (sel, b) = match data.split_first() {
        Some((s, b)) => (*s, b),
        None => return,
    };
    use ava1::gen as g;
    match sel % 40 {
        0 => round::<app::NodeStatus>(b),
        1 => round::<app::FsList>(b),
        2 => round::<app::FsEntry>(b),
        3 => round::<app::FsListResult>(b),
        4 => round::<app::FsPath>(b),
        5 => round::<app::FsStat>(b),
        6 => round::<app::FsFreeSpace>(b),
        7 => round::<app::FsMkdir>(b),
        8 => round::<app::FsRename>(b),
        9 => round::<app::FsChmod>(b),
        10 => round::<app::FsRead>(b),
        11 => round::<app::FsReadResult>(b),
        12 => round::<app::FsWrite>(b),
        13 => round::<g::Welcome>(b),
        14 => round::<g::RpcRequest>(b),
        15 => round::<g::RpcResponse>(b),
        16 => round::<g::JobOpen>(b),
        17 => round::<g::JobOpenAck>(b),
        18 => round::<g::ManifestPage>(b),
        19 => round::<g::Status>(b),
        20 => round::<g::JobRun>(b),
        21 => round::<g::JobEntry>(b),
        22 => round::<g::JobListResult>(b),
        23 => round::<g::JobCopy>(b),
        24 => round::<g::JobRef>(b),
        25 => round::<g::NodeInfo>(b),
        26 => round::<g::Error>(b),
        27 => round::<g::Chunk>(b),
        28 => round::<g::Durable>(b),
        29 => round::<g::Credit>(b),
        30 => round::<g::JobDone>(b),
        31 => round::<g::Resume>(b),
        32 => round::<g::JobMap>(b),
        33 => round::<g::Join>(b),
        34 => round::<g::JoinAck>(b),
        35 => round::<g::PairResult>(b),
        36 => round::<g::MgmtText>(b),
        37 => round::<g::ManifestEntry>(b),
        38 => round::<g::JobParkedResult>(b),
        _ => round::<g::ServerInfo>(b),
    }
});
