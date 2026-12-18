//! Files and folders on a PS4: `files_list`, `files_stat`, `files_read`, `files_free_space`,
//! `files_volumes`, `files_mkdir`, `files_rename`, `files_delete`, `files_download`.

use std::path::Path;

use serde_json::{json, Value};

use super::route::{route, text, whole};
use super::{
    console, engine_failure, object, Args, Kind, ToolCtx, ToolDef, ToolOutput, ToolResult,
};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "files_list",
            title: "List a PS4 folder",
            description: "One page of a folder on a PS4: each entry's name, kind (file, dir, \
                          link), size and change time. `more: true` means there is another page: \
                          call again with `offset` past what came.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The folder on the PS4, absolute, like /data."),
                    "offset": whole("Entries to skip, for the next page. Default 0."),
                    "limit": whole("Entries on this page, at most. Default: the helper's own."),
                }),
                &["console", "path"],
            ),
            run: route!(path: "/api/ps4/fs/list", done: "The folder's entries."),
        },
        ToolDef {
            name: "files_stat",
            title: "Look at one PS4 path",
            description: "Whether a path exists on a PS4, and its kind, size and change time.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The path on the PS4, absolute."),
                }),
                &["console", "path"],
            ),
            run: route!(path: "/api/ps4/fs/stat", done: "The path's details."),
        },
        ToolDef {
            name: "files_read",
            title: "Read a PS4 file",
            description: "Reads up to 256 KiB of a PS4 file: as text when it is text, as base64 \
                          otherwise. `offset` reads further on, to page through a longer file or \
                          read a log's tail. It reads what files_download can.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The file on the PS4, absolute."),
                    "offset": whole("Where to start, in bytes. Default 0."),
                    "max_bytes": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 262144,
                        "description": "How much to read. Default and maximum 262144 (256 KiB).",
                    },
                }),
                &["console", "path"],
            ),
            run: |ctx, args| Box::pin(read(ctx, args)),
        },
        ToolDef {
            name: "files_free_space",
            title: "Free space on a PS4 drive",
            description: "Free and total bytes of the drive a PS4 path is on.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "path": text("A path on the drive, like /data or /mnt/usb0."),
                }),
                &["console", "path"],
            ),
            run: route!(path: "/api/ps4/fs/freespace", done: "The drive's space."),
        },
        ToolDef {
            name: "files_volumes",
            title: "List a PS4's drives",
            description: "The PS4's drives (internal, USB, extended storage): each one's path, \
                          size, free space and whether it can be written.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/volumes", done: "The PS4's drives."),
        },
        ToolDef {
            name: "files_mkdir",
            title: "Make a PS4 folder",
            description: "Makes a folder on a PS4, and the folders above it that are missing.",
            kind: Kind::Write { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The new folder on the PS4, absolute."),
                }),
                &["console", "path"],
            ),
            run: route!(method: "POST", path: "/api/ps4/fs/mkdir", done: "Folder made."),
        },
        ToolDef {
            name: "files_rename",
            title: "Rename or move on a PS4",
            description: "Renames or moves a file or folder within one PS4 drive. It never \
                          replaces something already at `to` (`exists`), and does not move \
                          across drives (`cross_device`).",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "from": text("The file or folder now, absolute."),
                    "to": text("Its new path, absolute."),
                }),
                &["console", "from", "to"],
            ),
            run: route!(method: "POST", path: "/api/ps4/fs/rename", done: "Renamed."),
        },
        ToolDef {
            name: "files_delete",
            title: "Delete on a PS4",
            description: "Deletes a file or a whole folder on a PS4. It cannot be undone: say \
                          what will go and wait for the user's yes. It runs as a job on the PS4: \
                          jobs_wait follows the `job` it answers with.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The file or folder on the PS4, absolute."),
                }),
                &["console", "path"],
            ),
            run: |ctx, args| Box::pin(delete(ctx, args)),
        },
        ToolDef {
            name: "files_download",
            title: "Download a file from a PS4",
            description: "Copies one file from a PS4 to the computer the engine runs on, as \
                          `dest_file`. It never replaces a file already there. Large files take \
                          as long as the network needs: the call answers when it is whole.",
            kind: Kind::Write { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "path": text("The file on the PS4, absolute."),
                    "dest_file": text(
                        "Where it goes on the engine's computer: a full path, file name \
                         included, in a folder that exists.",
                    ),
                }),
                &["console", "path", "dest_file"],
            ),
            run: |ctx, args| Box::pin(download(ctx, args)),
        },
    ]
}

async fn delete(ctx: ToolCtx, args: Args) -> ToolResult {
    let body = json!({ "addr": args.required("console")?, "path": args.required("path")? });
    let answer = ctx.post("/api/ps4/fs/delete", &body).await?;
    let summary = match answer.get("job").and_then(Value::as_str) {
        Some(job) => format!("Deleting runs on the PS4 as job {job}: jobs_wait follows it."),
        None => "Deleting started.".to_string(),
    };
    Ok(ToolOutput::ok(summary, answer))
}

async fn read(ctx: ToolCtx, args: Args) -> ToolResult {
    use base64::Engine as _;
    let path = args.required("path")?.to_string();
    let offset = args.number("offset").unwrap_or(0);
    let mut body = json!({
        "addr": args.required("console")?,
        "path": path,
        "offset": offset,
    });
    if let Some(max) = args.number("max_bytes") {
        body["max_bytes"] = json!(max);
    }
    let answer = ctx.post("/api/ps4/fs/read-preview", &body).await?;
    let encoded = answer
        .get("base64")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
        return Err(ToolOutput::error(
            "The engine's answer for that file could not be read.",
        ));
    };
    let eof = answer.get("eof").cloned().unwrap_or(Value::Null);
    let read = bytes.len();
    Ok(match text_of(bytes) {
        // `size` is what the text covers, so `offset + size` is where the next read goes, even
        // when this read stopped inside a character.
        Some(text) => ToolOutput::ok(
            format!(
                "{} bytes of {path} from offset {offset}, as text.",
                text.len()
            ),
            json!({
                "path": path,
                "offset": offset,
                "size": text.len(),
                "eof": eof,
                "encoding": "utf-8",
                "text": text,
            }),
        ),
        None => ToolOutput::ok(
            format!("{read} bytes of {path} from offset {offset}, as base64: it is not text."),
            json!({
                "path": path,
                "offset": offset,
                "size": read,
                "eof": eof,
                "encoding": "base64",
                "base64": encoded,
            }),
        ),
    })
}

/// Bytes as text, when that is what they are. A read can stop inside a multi-byte character: that
/// is still text.
fn text_of(bytes: Vec<u8>) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    match String::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(e) => {
            let valid = e.utf8_error().valid_up_to();
            let incomplete_end = e.utf8_error().error_len().is_none();
            let bytes = e.into_bytes();
            incomplete_end
                .then(|| {
                    std::str::from_utf8(&bytes[..valid])
                        .ok()
                        .map(str::to_string)
                })
                .flatten()
        }
    }
}

/// Why `dest` cannot be written as a new file, if it cannot.
fn dest_problem(dest: &Path) -> Option<String> {
    if !dest.is_absolute() {
        return Some(format!(
            "`dest_file` must be a full path on the engine's computer, but it is {}.",
            dest.display()
        ));
    }
    if dest.file_name().is_none() {
        return Some("`dest_file` must end with a file name.".to_string());
    }
    if dest.exists() {
        return Some(format!(
            "{} is already there: nothing was replaced. Pick another name, or ask the user to \
             move that file first.",
            dest.display()
        ));
    }
    match dest.parent() {
        Some(dir) if dir.is_dir() => None,
        _ => Some(format!(
            "The folder for {} does not exist on the engine's computer.",
            dest.display()
        )),
    }
}

async fn download(ctx: ToolCtx, args: Args) -> ToolResult {
    let console = args.required("console")?.to_string();
    let path = args.required("path")?.to_string();
    let dest = Path::new(args.required("dest_file")?).to_path_buf();
    if let Some(problem) = dest_problem(&dest) {
        return Err(ToolOutput::error(problem));
    }
    let query = [("addr", console), ("path", path.clone())];
    let (reply, bytes) = ctx
        .state
        .api_download(&ctx.caller, "/api/ps4/fs/download", &query, &dest)
        .await
        .map_err(ToolOutput::error)?;
    if !reply.is_success() {
        return Err(engine_failure("GET /api/ps4/fs/download", &reply));
    }
    Ok(ToolOutput::ok(
        format!("Downloaded {path} ({bytes} bytes) to {}.", dest.display()),
        json!({ "path": path, "dest_file": dest.display().to_string(), "bytes": bytes }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_text_even_cut_inside_a_character() {
        assert_eq!(text_of(b"hello".to_vec()).as_deref(), Some("hello"));
        // "é" is two bytes: the read stopped after the first.
        assert_eq!(text_of(vec![b'a', 0xC3]).as_deref(), Some("a"));
        assert_eq!(text_of(vec![b'a', 0, b'b']), None);
        assert_eq!(text_of(vec![0xFF, 0xFE, b'a']), None);
    }

    #[test]
    fn a_download_needs_a_new_file_in_a_folder_that_exists() {
        assert!(dest_problem(Path::new("relative/file"))
            .unwrap()
            .contains("full path"));
        let here = std::env::temp_dir();
        assert!(dest_problem(&here.join("no-such-folder-ps4upload/x"))
            .unwrap()
            .contains("does not exist"));
        // The folder itself is there already.
        assert!(dest_problem(&here).unwrap().contains("already there"));
        assert_eq!(
            dest_problem(&here.join(format!("ps4upload-new-{}", std::process::id()))),
            None
        );
    }
}
