//! The helper's C parsers (payload/src) for the helper_c target, with their host-test switches
//! (no Sony call, no console path), and csrc/helper_fuzz.c that drives them. Under `cargo fuzz`
//! (cfg `fuzzing`) the C gets the same coverage and AddressSanitizer as the Rust, when the C
//! compiler has them.
use std::path::PathBuf;

fn main() {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = here.join("../../payload/src");
    let mut b = cc::Build::new();
    for f in [
        "pkg_header.c",
        "zip_index.c",
        "text_name.c",
        "inflate.c",
        "apps_json.c",
        "plog.c",
        "notify_ring.c",
        "sys_log.c",
        "accounts.c",
        "usb_eject.c",
        "path_policy.c",
        "proc_rules.c",
        "reg_scan.c",
    ] {
        b.file(src.join(f));
        println!("cargo:rerun-if-changed={}", src.join(f).display());
    }
    b.file(here.join("csrc/helper_fuzz.c"))
        .include(&src)
        .define("SYS_LOG_HOST_TEST", None)
        .define("ACCOUNTS_HOST_TEST", None)
        .define("USB_EJECT_HOST_TEST", None)
        .define("PATH_POLICY_HOST_TEST", None)
        .define("REG_SCAN_HOST_TEST", None)
        .warnings(false);
    if std::env::var_os("CARGO_CFG_FUZZING").is_some() {
        // Coverage, so libFuzzer is guided through the C too.
        b.flag_if_supported("-fsanitize-coverage=inline-8bit-counters,pc-table,trace-cmp");
        // AddressSanitizer for the C only where its runtime is the one rustc links (LLVM's on
        // Linux, with CC=clang as the nightly workflow sets). Apple's clang checks for its own
        // runtime version and the link fails.
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
            && std::env::var("CC").is_ok_and(|c| c.contains("clang"))
        {
            b.flag("-fsanitize=address");
        }
    }
    b.compile("helperfuzz");
    println!("cargo:rerun-if-changed=csrc");
}
