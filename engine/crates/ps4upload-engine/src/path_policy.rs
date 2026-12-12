//! The helper's path rules (payload/src/path_policy.c), the same here, so the engine never even
//! asks for what the helper would refuse, and says why in its own words. The helper still checks
//! every path itself (it also resolves links, which the engine cannot see).
//!
//! * Writable roots: `/data` (and its real spelling `/user/data`), `/mnt/usb0..7`, `/mnt/ext0..1`.
//!   Not the folders themselves: a write names something inside one.
//! * Never: the key folders and anything inside them: the helper's trust store
//!   (`/data/ps4upload/ava`), the PlayStation Network sign-in backup (`/data/ps4upload/np-backup`:
//!   account ids and the sign-in files) and PS4Upload Play's folder (`/data/ps4upload-play`: its
//!   room key); a tree operation (delete, move) on one of them or any folder above it. The
//!   helper deletes the last two only as a whole, which only "Remove PS4Upload from this PS4"
//!   and PS4Upload Play's uninstall ask for ([`whole_delete_ok`]).
//! * The Files operations never touch save data (`/user/home/<user>/savedata/...`).
//! * Screenshots and clips in the PS4's own storage: a file inside `/user/av_contents/photo`,
//!   `/user/av_contents/video` or `/user/av_contents/thumbnails` may be deleted (never a folder;
//!   the helper checks that). Nothing there is writable otherwise ([`capture_delete_ok`]).

/// The key folders as written and as the kernel spells them.
const STORE: [&str; 6] = [
    "/data/ps4upload/ava",
    "/user/data/ps4upload/ava",
    "/data/ps4upload/np-backup",
    "/user/data/ps4upload/np-backup",
    "/data/ps4upload-play",
    "/user/data/ps4upload-play",
];

const WRITE_ROOTS: &[&str] = &[
    "/data",
    "/user/data",
    "/mnt/usb0",
    "/mnt/usb1",
    "/mnt/usb2",
    "/mnt/usb3",
    "/mnt/usb4",
    "/mnt/usb5",
    "/mnt/usb6",
    "/mnt/usb7",
    "/mnt/ext0",
    "/mnt/ext1",
];

/// Where the PS4 keeps screenshots, clips and its small pictures of them.
const CAPTURE_ROOTS: [&str; 3] = [
    "/user/av_contents/photo",
    "/user/av_contents/video",
    "/user/av_contents/thumbnails",
];

/// `p` is `root` or below it, compared on whole names (trailing slashes of `p` ignored);
/// `strictly`: below it only.
pub fn under(p: &str, root: &str, strictly: bool) -> bool {
    let Some(rest) = p.strip_prefix(root) else {
        return false;
    };
    if rest.is_empty() {
        return !strictly;
    }
    if !rest.starts_with('/') {
        return false;
    }
    !rest.trim_start_matches('/').is_empty() || !strictly
}

/// Absolute, with no `.` or `..` name, no empty name (`//`) and no NUL.
pub fn is_clean(p: &str) -> bool {
    p.starts_with('/')
        && !p.contains("//")
        && !p.contains('\0')
        && !p.split('/').any(|seg| seg == "." || seg == "..")
}

/// Inside a key folder, or one itself.
pub fn in_protected(p: &str) -> bool {
    STORE.iter().any(|s| under(p, s, false))
}

/// The sign-in backup or PS4Upload Play's folder itself: what the helper's delete takes as a
/// whole. Never the trust store, never a name inside.
pub fn whole_delete_ok(p: &str) -> bool {
    STORE[2..].contains(&p)
}

/// A tree operation on `p` would take the trust store with it: `p` is in the store, or one of
/// the folders above it (`/`, `/data`, `/data/ps4upload`, `/user`, ...).
pub fn tree_op_refused(p: &str) -> bool {
    if !p.starts_with('/') || in_protected(p) {
        return true;
    }
    let trimmed = p.trim_end_matches('/');
    if trimmed.is_empty() {
        return true;
    }
    STORE
        .iter()
        .any(|s| s.strip_prefix(trimmed).is_some_and(|r| r.starts_with('/')))
}

/// Anything under a user's save data.
pub fn in_saves(p: &str) -> bool {
    p.starts_with("/user/home/") && p.contains("/savedata")
}

/// Strictly inside one of the writable roots, and not in the trust store.
pub fn may_write(p: &str) -> bool {
    is_clean(p) && !in_protected(p) && WRITE_ROOTS.iter().any(|r| under(p, r, true))
}

/// What the helper's delete takes: writable, no tree operation on the store, not save data.
pub fn may_delete(p: &str) -> bool {
    may_write(p) && !tree_op_refused(p) && !in_saves(p)
}

/// The helper deletes it as a capture in the PS4's own storage (payload
/// `path_capture_delete_ok`): a clean path strictly inside one of the capture folders.
pub fn capture_delete_ok(p: &str) -> bool {
    is_clean(p) && !in_protected(p) && CAPTURE_ROOTS.iter().any(|r| under(p, r, true))
}

/// Cleanup's own rules, on top of [`may_delete`]: only inside the data folder, never the
/// helper's own folder there. So never `/system*`, installed games (`/user/app`, `/user/patch`,
/// `/user/addcont`) or save data either: they are not in /data.
pub fn cleanup_may_delete(p: &str) -> bool {
    may_delete(p)
        && (under(p, "/data", true) || under(p, "/user/data", true))
        && !under(p, "/data/ps4upload", false)
        && !under(p, "/user/data/ps4upload", false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_compares_whole_names() {
        assert!(under("/data/x", "/data", true));
        assert!(under("/data", "/data", false));
        assert!(!under("/data", "/data", true));
        assert!(!under("/data/", "/data", true));
        assert!(!under("/database", "/data", false));
        assert!(under("/data//x", "/data", true));
    }

    #[test]
    fn captures_in_the_ps4s_storage_may_be_deleted_and_nothing_else_there() {
        for ok in [
            "/user/av_contents/photo/CUSA00001/CUSA00001/1/20261212.jpg",
            "/user/av_contents/photo/CUSA00001/CUSA00001/1/20261212.dat",
            "/user/av_contents/thumbnails/photo/CUSA00001/CUSA00001/1/20261212.jpg.jpg",
            "/user/av_contents/video/CUSA00001/clip.mp4",
        ] {
            assert!(capture_delete_ok(ok), "{ok}");
            assert!(!may_write(ok) && !may_delete(ok), "{ok}");
        }
        for no in [
            "/user/av_contents/photo",
            "/user/av_contents/thumbnails",
            "/user/av_contents",
            "/user/av_contents/other/a.jpg",
            "/user/av_contents/photos/a.jpg",
            "/user/av_contents/photo/../../system/a.jpg",
            "/user/av_contents/photo//a.jpg",
            "/system_data/priv/mms/av_content_bg.db",
            "user/av_contents/photo/a.jpg",
        ] {
            assert!(!capture_delete_ok(no), "{no}");
        }
    }

    #[test]
    fn clean_paths_only() {
        assert!(is_clean("/data/a b/c.pkg"));
        assert!(!is_clean("data/x"));
        assert!(!is_clean("/data/../system"));
        assert!(!is_clean("/data/./x"));
        assert!(!is_clean("/data//x"));
        assert!(!is_clean("/data/x\0"));
    }

    #[test]
    fn writes_go_inside_the_writable_roots_only() {
        for ok in [
            "/data/pkg/a.pkg",
            "/user/data/x",
            "/mnt/usb0/PS4/SHARE/Screenshots/a.jpg",
            "/mnt/usb7/x",
            "/mnt/ext1/x",
        ] {
            assert!(may_write(ok), "{ok}");
            assert!(may_delete(ok), "{ok}");
        }
        for no in [
            "/data",
            "/data/",
            "/mnt/usb0",
            "/mnt/usb8/x",
            "/user/av_contents/photo/a.jpg",
            "/user/app/CUSA00001",
            "/user/patch/CUSA00001",
            "/user/addcont/CUSA00001",
            "/system/common",
            "/system_data/priv",
            "/system_ex/app",
            "/user/home/10c8cf6e/savedata/CUSA00001/sdimg_x",
            "/data/ps4upload/ava",
            "/data/ps4upload/ava/jobs/x",
            "/user/data/ps4upload/ava/identity",
            "/data/../system",
            "relative",
        ] {
            assert!(!may_delete(no), "{no}");
        }
    }

    #[test]
    fn the_sign_in_backup_and_the_play_folder_are_key_folders() {
        for no in [
            "/data/ps4upload/np-backup",
            "/data/ps4upload/np-backup/0x10000001.txt",
            "/user/data/ps4upload/np-backup/0x10000001.txt",
            "/data/ps4upload-play",
            "/data/ps4upload-play/room.txt",
            "/user/data/ps4upload-play/app_id",
        ] {
            assert!(in_protected(no), "{no}");
            assert!(!may_write(no), "{no}");
            assert!(!may_delete(no), "{no}");
            assert!(tree_op_refused(no), "{no}");
            assert!(!cleanup_may_delete(no), "{no}");
        }
        for ok in ["/data/ps4upload/np-backup2", "/data/ps4upload-player/x"] {
            assert!(!in_protected(ok), "{ok}");
        }
        assert!(may_write(
            "/data/ps4upload/avatar-stage/0x10000001/avatar.png"
        ));
        // As a whole only, and never the trust store.
        assert!(whole_delete_ok("/data/ps4upload/np-backup"));
        assert!(whole_delete_ok("/user/data/ps4upload-play"));
        assert!(!whole_delete_ok("/data/ps4upload/np-backup/0x10000001.txt"));
        assert!(!whole_delete_ok("/data/ps4upload/ava"));
        assert!(!whole_delete_ok("/data/ps4upload"));
    }

    #[test]
    fn nothing_above_the_trust_store_goes() {
        for no in [
            "/",
            "/data",
            "/data/ps4upload",
            "/data/ps4upload/",
            "/user",
            "/user/data",
            "/user/data/ps4upload",
        ] {
            assert!(tree_op_refused(no), "{no}");
            assert!(!may_delete(no), "{no}");
        }
        // The helper's logs beside the store are its own files, not the store.
        assert!(!tree_op_refused("/data/ps4upload/startup.log"));
        assert!(!tree_op_refused("/data/ps4upload2"));
    }

    #[test]
    fn cleanup_stays_in_the_data_folder() {
        for ok in [
            "/data/pkg/game.pkg",
            "/data/x.ava-part",
            "/data/empty",
            "/user/data/old.pkg",
            "/data/ps4uploader/x",
        ] {
            assert!(cleanup_may_delete(ok), "{ok}");
        }
        for no in [
            "/data",
            "/data/ps4upload",
            "/data/ps4upload/startup.log",
            "/data/ps4upload/ava/identity",
            "/data/ps4upload/ava/tailnet/tailnet-state.json",
            "/user/data/ps4upload/x",
            "/mnt/usb0/game.pkg",
            "/mnt/ext0/x",
            "/system/common/lib",
            "/system_data/priv/mms/app.db",
            "/system_ex/app/NPXS20001",
            "/user/app/CUSA00001/app.pkg",
            "/user/patch/CUSA00001/patch.pkg",
            "/user/addcont/CUSA00001/x/ac.pkg",
            "/user/home/10c8cf6e/savedata/CUSA00001/sdimg_x",
            "/user/av_contents/photo/a.jpg",
            "/data/../user/app/CUSA00001",
            "/data//x",
            "data/x",
        ] {
            assert!(!cleanup_may_delete(no), "{no}");
        }
    }

    #[test]
    fn save_data_is_never_a_files_operation() {
        assert!(in_saves("/user/home/10c8cf6e/savedata/CUSA00001"));
        assert!(!in_saves("/user/home/10c8cf6e/trophy"));
    }
}
