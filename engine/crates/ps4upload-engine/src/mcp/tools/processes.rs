//! The PS4's processes and ports: `processes_list`, `processes_kill`, `net_ports`; and
//! `install_cancel_on_console` and `files_eject`; `logs_kernel` and `hw_clock`; and `shell_run`.

use serde_json::json;

use super::route::{route, text, whole};
use super::{console, object, Kind, ToolDef};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "processes_list",
            title: "List a PS4's processes",
            description: "Every process on the PS4: pid, name, title id and app id for a game, \
                          memory in MiB, threads, kind (app, payload or system), and `protected` \
                          when the helper never stops it: everything but games, apps and homebrew \
                          payloads (the helper itself, the kernel's and every system process).",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/process/list", done: "The PS4's processes."),
        },
        ToolDef {
            name: "processes_kill",
            title: "Stop a process on a PS4",
            description: "Stops (SIGKILL) one game, app or homebrew payload on the PS4; anything \
                          unsaved in it is lost. Every other process (the helper, the kernel's, all \
                          of the PS4's own services) is refused. Give the name the list showed: if \
                          the pid now belongs to another process nothing is stopped. Confirm with \
                          the user first, naming the process.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "pid": whole("The process number, from processes_list."),
                    "name": text("The process's name as processes_list showed it."),
                }),
                &["console", "pid", "name"],
            ),
            run: route!(method: "POST", path: "/api/ps4/process/kill", done: "The process was stopped."),
        },
        ToolDef {
            name: "shell_run",
            title: "Run a command on a PS4",
            description: "Runs one command of the PS4Upload helper's built-in shell on a PS4 \
                          (`help` lists them). It can change and delete files in /data and on the \
                          drives, which cannot be undone, and read almost any file there: only \
                          what the user asked for, and show them the command first. Only from the \
                          computer the engine runs on. Not tested on a PS4 yet.",
            kind: Kind::Destructive { idempotent: false },
            schema: object(
                json!({
                    "console": console(),
                    "cmd": text("The command."),
                    "cwd": text("The folder to run it in (default /)."),
                    "session_id": text("Keeps `cd` across calls."),
                    "timeout_s": whole("Longest to wait for it, in seconds (default 30)."),
                }),
                &["console", "cmd"],
            ),
            run: route!(method: "POST", path: "/api/ps4/shell/run", done: "The command ran."),
        },
        ToolDef {
            name: "net_ports",
            title: "Ports in use on a PS4",
            description: "Which of a fixed list of ports that matter for PS4 homebrew and this app \
                          (FTP, SSH, web, Remote Play, payload loaders, debug servers, the helper) \
                          something on the PS4 holds, found by the helper trying to bind each one \
                          (nothing is connected to or sent).",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/net/ports", done: "The ports in use on the PS4."),
        },
        ToolDef {
            name: "install_cancel_on_console",
            title: "Stop an install on a PS4",
            description:
                "Stops an install the PS4 accepted (its `task` from install_pkg) and takes \
                          it off the PS4's download list. What it had installed so far is not \
                          kept. The helper knows only the installs it started since it last \
                          started. Confirm with the user first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "task": whole("The install's number (install_pkg's `task`)."),
                }),
                &["console", "task"],
            ),
            run: route!(method: "POST", path: "/api/ps4/install/cancel", done: "The install was stopped."),
        },
        ToolDef {
            name: "files_eject",
            title: "Eject a USB drive from a PS4",
            description:
                "Unmounts a USB drive (`/mnt/usb0` to `/mnt/usb7`, from files_volumes) so \
                          it can be pulled out; not forced, so a drive something still uses \
                          answers busy. Until it is plugged in again the PS4 cannot use it: \
                          confirm with the user first.",
            kind: Kind::Destructive { idempotent: true },
            schema: object(
                json!({
                    "console": console(),
                    "mount_point": text("The drive: /mnt/usb0 to /mnt/usb7."),
                }),
                &["console", "mount_point"],
            ),
            run: route!(method: "POST", path: "/api/ps4/usb/eject", done: "The drive can be pulled out."),
        },
        ToolDef {
            name: "logs_kernel",
            title: "A PS4's kernel log",
            description: "The newest text of the PS4 kernel's log (its message buffer, what dmesg \
                          shows), at most `max_bytes` (default 64 KiB, at most 192 KiB). Reading \
                          it takes nothing away.",
            kind: Kind::Read,
            schema: object(
                json!({
                    "console": console(),
                    "max_bytes": whole("At most this many bytes (default 65536)."),
                }),
                &["console"],
            ),
            run: route!(path: "/api/ps4/syslog", done: "The PS4 kernel's log."),
        },
        ToolDef {
            name: "hw_clock",
            title: "A PS4's clock",
            description: "The PS4's clock and how many seconds it is ahead of (or behind) this \
                          computer's; `off` when more than 2 minutes. Nothing is set: the PS4's \
                          Settings > Date and Time fixes it.",
            kind: Kind::Read,
            schema: object(json!({ "console": console() }), &["console"]),
            run: route!(path: "/api/ps4/time", done: "The PS4's clock."),
        },
    ]
}
