//! Text the engine reads from outside: an FTP server's directory listing, a source path, cheat
//! file names and a cheat repository's index, a payload repository link, the network settings'
//! allow lists, a schedule's time, a job id, a file mode.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ps4upload_engine::{
    cheat_repos, cheats, file_tools, net, payload_catalog, schedules, sources, transfers,
};

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let lines: Vec<String> = text.lines().take(256).map(String::from).collect();
    let _ = sources::ftp_fs::parse_listing(&lines, true);
    let _ = sources::ftp_fs::parse_listing(&lines, false);
    let _ = sources::path::parse(&text);
    let _ = cheats::parse_name(&text);
    for l in &lines {
        let _ = cheat_repos::parse_index_line(l);
    }
    let _ = cheat_repos::parse_filename(&text);
    let _ = payload_catalog::parse_repo_url(&text);
    let _ = net::parse_allow_ips(&text);
    let _ = net::AllowRule::parse(&text);
    let _ = net::HostRules::parse(&text);
    let _ = schedules::parse_time(&text);
    let _ = transfers::parse_job_id(&text);
    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(data) {
        let _ = file_tools::parse_mode(&v);
    }
});
