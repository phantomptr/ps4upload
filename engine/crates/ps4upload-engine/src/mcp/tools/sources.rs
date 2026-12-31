//! Saved network sources (SMB, FTP, SFTP, WebDAV, NFS, cloud drives) packages can come from: `sources_list`,
//! `sources_test`, `sources_browse`, `sources_fetch`. Adding one takes a password, which belongs
//! in the app.

use serde_json::json;

use super::route::{route, text};
use super::{object, Kind, ToolDef};

const REMOTE_PATH: &str =
    "The path on a source, as remote://<source id>/<path>; remote://<source id>/ is its root.";

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "sources_list",
            title: "Saved sources",
            description: "The network sources (NAS, servers) saved in this engine, with their \
                          ids. Never their passwords: `has_secret` says whether one is saved. \
                          The user adds a source in the app. A cloud drive (`cloud`) is read \
                          only, and signed in to there too: `sign_in` is `ok`, `none` or `again`.",
            kind: Kind::Read,
            schema: object(json!({}), &[]),
            run: route!(path: "/api/sources", done: "The saved sources."),
        },
        ToolDef {
            name: "sources_test",
            title: "Test a saved source",
            description: "Tries to sign in to a saved source and list its start folder, and \
                          says how that went.",
            kind: Kind::Read,
            schema: object(
                json!({ "id": text("The source's id, from sources_list.") }),
                &["id"],
            ),
            run: route!(
                method: "POST",
                path: "/api/sources/{id}/test",
                done: "Tried the source.",
            ),
        },
        ToolDef {
            name: "sources_browse",
            title: "List a source's folder",
            description: "One page of a folder on a saved source. `cursor` from an answer asks \
                          for the next page. A .pkg found here can be installed with \
                          install_pkg (src is its remote:// path) or scanned with library_scan. \
                          Baidu allows an app few requests an hour (10 for one it has not \
                          reviewed): open only the folders you need there.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "path": text(REMOTE_PATH),
                    "cursor": text("Where to go on from, from the page before."),
                }),
                &["path"],
            ),
            run: route!(method: "POST", path: "/api/sources/browse", done: "The folder's entries."),
        },
        ToolDef {
            name: "sources_fetch",
            title: "Fetch from a source",
            description: "Copies a file or folder from a saved source to the computer the engine \
                          runs on (to upload it to a PS4 next, say). Answers with an `id`; \
                          GET /api/sources/fetch/{id} (api_request) follows it.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "path": text(REMOTE_PATH),
                    "dest_dir": text(
                        "A folder on the engine's computer. Left out, one of the engine's own.",
                    ),
                }),
                &["path"],
            ),
            run: route!(method: "POST", path: "/api/sources/fetch", done: "The fetch started."),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::super::find;

    #[test]
    fn the_source_tools_are_there_and_only_fetch_writes() {
        for (name, read_only) in [
            ("sources_list", true),
            ("sources_test", true),
            ("sources_browse", true),
            ("sources_fetch", false),
        ] {
            let v = find(name).unwrap().kind.annotations();
            assert_eq!(v["readOnlyHint"].as_bool(), Some(read_only), "{name}");
            assert_eq!(v["destructiveHint"].as_bool(), Some(false), "{name}");
        }
    }
}
