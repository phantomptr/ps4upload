//! The engine's own files in its data folder, as it reads them at start: the queue, schedules,
//! automatic save backups, the speed limit, experimental switches, Minion, the Collection's
//! settings, saved network sources and Remote Play pairings. A file can be damaged (a crash
//! mid-write, a disk error, a hand edit); reading one must never take the engine down. The
//! readers take the data folder, so each input is written into one scratch folder (reused) as
//! the file the first byte picks.
#![no_main]

use std::path::PathBuf;
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use ps4upload_engine::{
    collection, experimental, minion, queue, rp, saves_auto, schedules, sources, transfers,
};

fn scratch() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let d =
            std::env::temp_dir().join(format!("ps4upload-fuzz-settings-{}", std::process::id()));
        std::fs::create_dir_all(d.join("rp")).unwrap();
        d
    })
}

fuzz_target!(|data: &[u8]| {
    let Some((&sel, body)) = data.split_first() else {
        return;
    };
    let dir = scratch();
    let file = match sel % 9 {
        0 => queue::FILE,
        1 => schedules::FILE,
        2 => saves_auto::FILE,
        3 => transfers::SETTINGS_FILE,
        4 => "experimental.json",
        5 => "minion.json",
        6 => "collection.json",
        7 => "sources.json",
        _ => "rp/aabbccddeeff.json",
    };
    let path = dir.join(file);
    if std::fs::write(&path, body).is_err() {
        return;
    }
    match sel % 9 {
        0 => drop(queue::Queue::from_data_dir(Some(dir))),
        1 => drop(schedules::Schedules::from_data_dir(Some(dir))),
        2 => drop(saves_auto::AutoBackup::from_data_dir(Some(dir))),
        3 => drop(transfers::Transfers::default().with_settings_file(path.clone())),
        4 => drop(experimental::Experimental::load(Some(dir))),
        5 => drop(minion::Minion::load(Some(dir))),
        6 => drop(collection::load_settings(Some(dir))),
        7 => drop(sources::store::Store::open(dir)),
        _ => drop(rp::load(dir, "192.0.2.1")),
    }
    // A reader may move a damaged file aside: the next input starts clean.
    let _ = std::fs::remove_file(&path);
});
