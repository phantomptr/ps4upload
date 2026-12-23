//! Builds the PS4 helper's C for this computer so `cargo test` can drive it with the engine's own
//! Rust client over 127.0.0.1: the AVA1 library (`third_party/ava1/c`, its POSIX platform file),
//! the helper's sources (`payload/src`, `payload/gen`) and the fake PS4 under them (`csrc/`).
//!
//! - Every helper source gets `csrc/host_config.h` forced in front: the helper's folder
//!   (/data/ps4upload) becomes `ps4upload-root` in the test's working folder.
//! - The sources that use the PS4 kernel's FreeBSD-only calls (sysctl process tables, getmntinfo,
//!   unmount, kern.msgbuf, kill) see `csrc/bsd/` first: those calls go to the fake PS4.
//! - `ava1_glue.c`'s server start goes through `csrc/start.c` (127.0.0.1, a free port).
//! - `path_policy.c` keeps the console's paths and gets its host-test root.
//!
//! `AVA1_CTEST_SANITIZE=1` builds all of it with ASan + UBSan (the weekly soak).
use std::path::{Path, PathBuf};

fn sanitize() -> bool {
    std::env::var("AVA1_CTEST_SANITIZE").as_deref() == Ok("1")
}

fn build() -> cc::Build {
    let mut b = cc::Build::new();
    if sanitize() {
        b.flag("-fsanitize=address,undefined")
            .flag("-fno-sanitize-recover=undefined")
            .flag("-fno-omit-frame-pointer")
            .debug(true);
    }
    b
}

/// The no-SIMD BLAKE3 configuration both the library and ava1_b3.c must agree on.
fn blake3_portable(b: &mut cc::Build) {
    b.define("BLAKE3_NO_SSE2", None)
        .define("BLAKE3_NO_SSE41", None)
        .define("BLAKE3_NO_AVX2", None)
        .define("BLAKE3_NO_AVX512", None)
        .define("BLAKE3_USE_NEON", "0");
}

fn main() {
    println!("cargo:rerun-if-env-changed=AVA1_CTEST_SANITIZE");
    if sanitize() {
        println!("cargo:rustc-link-arg=-fsanitize=address,undefined");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        return; // POSIX C; the crate is #![cfg(unix)].
    }
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = here.join("../../..");
    let p = root.join("payload");
    let ava1 = root.join("third_party/ava1/c");
    if !ava1.join("ava1_server.c").exists() {
        panic!(
            "third_party/ava1 is empty: run `git submodule update --init third_party/ava1` first"
        );
    }
    let mono = ava1.join("third_party/monocypher");
    let b3 = ava1.join("third_party/blake3");
    let csrc = here.join("csrc");
    let version = std::fs::read_to_string(root.join("VERSION"))
        .unwrap_or_else(|_| "0.0.0".into())
        .trim()
        .to_string();

    build()
        .file(mono.join("monocypher.c"))
        .include(&mono)
        .warnings(false)
        .compile("ctmono");
    let mut b = build();
    b.files([
        b3.join("blake3.c"),
        b3.join("blake3_dispatch.c"),
        b3.join("blake3_portable.c"),
    ])
    .include(&b3)
    .opt_level(2)
    .warnings(false);
    blake3_portable(&mut b);
    b.compile("ctb3");

    // The AVA1 library, as the payload Makefile lists it, on the POSIX platform file.
    let lib = [
        "ava1_wire.c",
        "ava1_frame.c",
        "ava1_keys.c",
        "ava1_noise.c",
        "ava1_conn.c",
        "ava1_store.c",
        "ava1_pairlimit.c",
        "ava1_server.c",
        "ava1_trust.c",
        "ava1_aead.c",
        "ava1_b3.c",
        "ava1_ranges.c",
        "ava1_journal.c",
        "ava1_tune.c",
        "ava1_thread.c",
        "ava1_manifest.c",
        "ava1_job.c",
        "ava1_data.c",
        "ava1_apply.c",
        "ava1_recv.c",
        "ava1_send.c",
        "ava1_copy.c",
        "ava1_calibrate.c",
        "ava1_op.c",
        "ava1_parked.c",
        "ava1_events.c",
        "platform_posix.c",
        "gen/ava1_gen.c",
    ];
    let mut b = build();
    b.files(lib.iter().map(|f| ava1.join(f)))
        .include(&ava1)
        .include(ava1.join("gen"))
        .include(&mono)
        .include(&b3)
        .opt_level(2)
        .warnings(false);
    blake3_portable(&mut b);
    b.compile("ctava1");
    let mut avx2 = build();
    avx2.file(ava1.join("ava1_chacha_avx2.c"))
        .include(&ava1)
        .warnings(false);
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") {
        avx2.flag("-mavx2");
    }
    avx2.compile("ctava1avx2");

    // The helper. Not built here: main.c (the process's own start), elevate.c (the console's
    // kernel), takeover.c and life_port.c (another helper's process), platform_ps4.c (the
    // library's PS4 platform file: this computer uses the POSIX one), vpad_ps4.c (the console's
    // virtual controllers; payload/tests/vpad_ps4_selftest.c tests its rules, fake_ps4.c answers
    // for it here), cheats_mem.c (a running game's memory) and rp_pair.c (a program for the
    // console's loader), both the same way with their own selftests, tailnet_node.c (the console's Tailscale node, which links ../tailnet;
    // payload/tests/tailnet_node_selftest.c tests it), console_hw.c (the console's network list, clock and
    // ICC calls; its rules have payload/tests/console_hw_selftest.c, and fake_ps4.c answers for it).
    let bsd = [
        "apps.c",
        "usb_eject.c",
        "mounts.c",
        "sys_log.c",
        "proc_list.c",
        "proc_self.c",
        "shell.c",
    ];
    let skip = [
        "main.c",
        "elevate.c",
        "takeover.c",
        "life_port.c",
        "platform_ps4.c",
        "vpad_ps4.c",
        "cheats_mem.c",
        "rp_pair.c",
        "tailnet_node.c",
        "path_policy.c",
        "ava1_glue.c",
        "console_hw.c",
    ];
    let mut plain = Vec::new();
    let mut bsd_files = Vec::new();
    for e in std::fs::read_dir(p.join("src")).expect("payload/src") {
        let path = e.expect("payload/src entry").path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".c") || skip.contains(&name.as_str()) {
            continue;
        }
        if bsd.contains(&name.as_str()) {
            bsd_files.push(path);
        } else {
            plain.push(path);
        }
    }
    plain.sort();
    bsd_files.sort();
    plain.push(p.join("gen/ava1_app_gen.c"));
    plain.push(p.join("gen/minion_strings.c"));
    plain.push(p.join("gen/minion_assets.c"));

    let helper = |files: &[PathBuf], extra: &dyn Fn(&mut cc::Build), name: &str| {
        let mut b = build();
        extra(&mut b);
        b.files(files)
            .include(p.join("src"))
            .include(p.join("gen"))
            .include(&ava1)
            .include(ava1.join("gen"))
            .include(&mono)
            .include(&b3)
            .flag(format!("-include{}", csrc.join("host_config.h").display()))
            .define("PS4UPLOAD_VERSION", Some(format!("\"{version}\"").as_str()))
            .warnings(true)
            .extra_warnings(true)
            // The SDK build holds the helper to -Werror; here a host compiler's extra opinion
            // about console code should not stop the tests.
            .flag_if_supported("-Wno-unused-parameter")
            .flag_if_supported("-Wno-format-truncation")
            .flag_if_supported("-Wno-stringop-truncation");
        blake3_portable(&mut b);
        b.compile(name);
    };
    // Minion's shares (minion_smb.c) and downloads (net_fetch.c) build as the payload's own host
    // tests build them (Makefile minion-harness): no libsmb2, no TLS, no console sysctl.
    helper(
        &plain,
        &|b: &mut cc::Build| {
            b.define("MINION_SMB_HOST_TEST", None)
                .define("NET_FETCH_HOST_TEST", None)
                // Packages in parts are served on any free port here.
                .define("PKG_SERVE_HOST_TEST", None)
                .define("PS4UPLOAD_PARTS_SERVE_PORT", "0");
        },
        "cthelper",
    );
    helper(
        &bsd_files,
        &|b: &mut cc::Build| {
            b.include(csrc.join("bsd"));
        },
        "cthelperbsd",
    );
    helper(
        &[p.join("src/ava1_glue.c")],
        &|b: &mut cc::Build| {
            b.define("ava1_server_start", "ctest_ava1_server_start");
        },
        "ctglue",
    );
    build()
        .file(p.join("src/path_policy.c"))
        .include(p.join("src"))
        .define("PATH_POLICY_HOST_TEST", None)
        .warnings(true)
        .compile("ctpolicy");
    build()
        .files([csrc.join("fake_ps4.c"), csrc.join("start.c")])
        .include(&csrc)
        .include(p.join("src"))
        .include(&ava1)
        .include(ava1.join("gen"))
        .include(&mono)
        .warnings(true)
        .compile("ctfake");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-lib=pthread");
    }
    for d in [&p.join("src"), &p.join("gen"), &ava1, &csrc] {
        rerun(d);
    }
    println!("cargo:rerun-if-changed={}", root.join("VERSION").display());
}

fn rerun(d: &Path) {
    println!("cargo:rerun-if-changed={}", d.display());
}
