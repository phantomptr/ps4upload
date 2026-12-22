//! Install a downloaded update and start the new version, where that needs nothing paid.
//!
//! `update_download` saves the platform's bundle; this replaces the running copy with it. A
//! small script does the work after the app has quit (a running program cannot be replaced),
//! then starts the new version. Whatever fails, the script starts the app again, so a failed
//! install leaves the old version running and the download where it was.
//!
//! What can be replaced this way:
//!
//! * Windows, installed: the setup `.exe` is started directly in Tauri's update mode
//!   (`WINDOWS_SETUP_ARGS`): it closes this app itself, shows its progress bar, installs over
//!   the same folder and starts the new version. The engine is stopped first: the setup
//!   replaces its program too. No script in between: a hidden PowerShell is what security
//!   software and group policy block. If the setup fails, it says so.
//! * Windows, portable: the zip holds `PS4Upload.exe` and the programs beside it (the engine,
//!   the RAR helper, the PS4 helper), which replace this copy's. The app does this itself before
//!   it quits, with no script (`swap_in_zip`): Windows lets a running program's file be renamed,
//!   though not overwritten, so each old file is renamed aside and the new one put in its place;
//!   then the new version is started, which waits for this process to end
//!   (`wait_for_previous_instance`) and deletes the old files. Every failure happens while the
//!   app is still open, puts back what was there, and says why.
//! * macOS: the `.app` in the `.dmg` replaces the running bundle, if its folder is writable.
//! * Linux, portable: the zip's `PS4Upload.AppImage` (and launcher) replace the running
//!   AppImage (`$APPIMAGE`), if its folder is writable.
//!
//! * Linux, a `.deb` / `.rpm` install: `pkexec apt install -y <deb>` or
//!   `pkexec dnf install -y <rpm>` (the same tool `updates::install_command_for` names), so the
//!   desktop's own password prompt stands in for `sudo` in a terminal. It runs while the app
//!   is still open: the package manager replaces files of a running program safely on Linux
//!   (the old inodes live on until the process ends), and running it first is what lets the
//!   app see pkexec's exit status. Dismissed prompt (126), no polkit agent or no such program
//!   (127), no `pkexec` at all, or a failed install: the app stays open, nothing changed, and
//!   the renderer falls back to the command to copy. On success the app quits and a small
//!   script starts the new version once it has gone (starting it earlier would only hand
//!   its arguments to the old instance, tauri-plugin-single-instance).
//!
//! Not here: an rpm-ostree system (Bazzite, Silverblue: the swap applies at the next boot,
//! so `update_download` still hands over the command), Android (the system asks before every
//! install), iOS (re-signed by the user's own tool) and Docker (the image is pulled).
//!
//! Every install records what it installs (`update_files`, `install.json`) and logs its steps to
//! `update.log`; the next launch tells a success (the download is deleted) from a failure (said
//! once, and that version is not installed by itself again).
//!
//! Install on quit: the renderer arms `update_install_on_quit` with a downloaded update while
//! nothing transfers; when the app then quits normally, `install_armed_on_quit` (lib.rs,
//! `RunEvent::Exit`, once the engine has stopped) does the same without the final restart, so
//! quitting still means quitting. Only plans that need no password: a polkit prompt popping up
//! after the window has gone would be a surprise, so a `.deb` / `.rpm` waits for the button.

// A phone never installs through here; the commands exist there so the page can ask.
#![cfg_attr(mobile, allow(dead_code))]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tauri::AppHandle;

use crate::shell_error::{code_only, coded};

/// How the Windows setup is started for an update: `/P` passive (a progress bar, no
/// questions; it closes the running app), `/R` start the app once installed, `/UPDATE` install
/// over the existing copy without uninstalling it first or touching its shortcuts. The flags of a Tauri NSIS setup's own update mode.
pub const WINDOWS_SETUP_ARGS: [&str; 3] = ["/P", "/R", "/UPDATE"];

/// The Linux package manager a `.deb` / `.rpm` update goes through.
// Built only on Linux (`plan`); the tests cover it everywhere.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageManager {
    Apt,
    Dnf,
}

/// What root runs (`sh -c`, with the package, its SHA-256 and the package manager as `$1` to `$3`):
/// it copies the package to a folder only root can write, checks that copy, and installs it. The
/// download itself sits where any program of the user's could swap it while the password prompt
/// is open. The arguments never become part of the script, so the path needs no quoting.
const ROOT_INSTALL: &str = r#"set -e
d=$(mktemp -d /var/tmp/ps4upload-update.XXXXXX)
trap 'rm -rf "$d"' EXIT
f="$d/${1##*/}"
cp -- "$1" "$f"
echo "$2  $f" | sha256sum -c --status - || { echo "the package changed since it was checked" >&2; exit 1; }
chmod 755 "$d"
"$3" install -y "$f"
"#;

/// The arguments handed to `pkexec` (`ROOT_INSTALL`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn pkexec_args(manager: PackageManager, package: &Path, sha256: &str) -> Vec<OsString> {
    let tool = match manager {
        PackageManager::Apt => "apt",
        PackageManager::Dnf => "dnf",
    };
    vec![
        "/bin/sh".into(),
        "-c".into(),
        ROOT_INSTALL.into(),
        "ps4upload-update".into(),
        package.as_os_str().to_os_string(),
        sha256.into(),
        tool.into(),
    ]
}

/// What an install replaces, and with what.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum Plan {
    /// Run the Windows setup in update mode (`WINDOWS_SETUP_ARGS`); it starts `exe` again.
    WindowsSetup { installer: PathBuf, exe: PathBuf },
    /// Replace the portable `exe`, and the programs beside it, with the zip's.
    WindowsZip { zip: PathBuf, exe: PathBuf },
    /// Replace the `.app` bundle with the one in the `.dmg`.
    MacDmg { dmg: PathBuf, bundle: PathBuf },
    /// Replace the AppImage (and its launcher beside it) with the zip's.
    LinuxAppImage { zip: PathBuf, appimage: PathBuf },
    /// Install the `.deb` / `.rpm` through `pkexec` (a password prompt), then start `exe` again.
    LinuxPackage {
        package: PathBuf,
        manager: PackageManager,
        exe: PathBuf,
    },
}

impl Plan {
    /// The install asks for the user's password (pkexec). Such a plan is never run on quit or
    /// by the automatic install, only from the button.
    pub fn needs_password(&self) -> bool {
        matches!(self, Plan::LinuxPackage { .. })
    }

    /// A script replaces the app after it has quit, and keeps the `installing` marker while
    /// it does.
    pub fn replaces_the_app_after_quit(&self) -> bool {
        matches!(self, Plan::MacDmg { .. } | Plan::LinuxAppImage { .. })
    }
}

/// The plan for a packaged Linux install: `kind` is the package format that owns the running
/// program (`updates::linux_package_kind`), `ostree` whether this is an rpm-ostree system and
/// `pkexec` whether `pkexec` is on the PATH. None when any of them rules it out; the user
/// then gets the command to run instead.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn package_plan_for(
    download: &Path,
    exe: &Path,
    kind: Option<&str>,
    ostree: bool,
    pkexec: bool,
) -> Option<Plan> {
    if !pkexec {
        return None;
    }
    let name = download.file_name()?.to_str()?.to_ascii_lowercase();
    let manager = match kind? {
        "deb" if name.ends_with(".deb") => PackageManager::Apt,
        // rpm-ostree cannot `dnf install`; its swap needs a reboot (the command says so).
        "rpm" if name.ends_with(".rpm") && !ostree => PackageManager::Dnf,
        _ => return None,
    };
    Some(Plan::LinuxPackage {
        package: download.to_path_buf(),
        manager,
        exe: exe.to_path_buf(),
    })
}

/// The plan for installing `download` over this copy, or None when this copy cannot be
/// replaced by itself (see the module notes). `exe` is the running program and `appimage` the
/// `$APPIMAGE` path a Linux AppImage runs as.
pub fn plan_for(
    os: &str,
    download: &Path,
    exe: &Path,
    appimage: Option<&Path>,
    writable: &dyn Fn(&Path) -> bool,
) -> Option<Plan> {
    let name = download.file_name()?.to_str()?.to_ascii_lowercase();
    match os {
        "windows" if name.ends_with("-setup.exe") => Some(Plan::WindowsSetup {
            installer: download.to_path_buf(),
            exe: exe.to_path_buf(),
        }),
        "windows" if name.ends_with(".zip") && writable(exe.parent()?) => Some(Plan::WindowsZip {
            zip: download.to_path_buf(),
            exe: exe.to_path_buf(),
        }),
        "macos" if name.ends_with(".dmg") => {
            // …/PS4Upload.app/Contents/MacOS/PS4Upload
            let bundle = exe.parent()?.parent()?.parent()?;
            let is_bundle = bundle.extension().is_some_and(|e| e == "app");
            (is_bundle && writable(bundle.parent()?)).then(|| Plan::MacDmg {
                dmg: download.to_path_buf(),
                bundle: bundle.to_path_buf(),
            })
        }
        "linux" if name.ends_with(".zip") => {
            let appimage = appimage?;
            writable(appimage.parent()?).then(|| Plan::LinuxAppImage {
                zip: download.to_path_buf(),
                appimage: appimage.to_path_buf(),
            })
        }
        _ => None,
    }
}

/// A POSIX shell word.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// How the Windows setup is started: `WINDOWS_SETUP_ARGS`, without `/R` when the app is not
/// to start again (an install on quit).
pub fn windows_setup_args(relaunch: bool) -> Vec<&'static str> {
    WINDOWS_SETUP_ARGS
        .into_iter()
        .filter(|a| relaunch || *a != "/R")
        .collect()
}

/// The shell lines every script starts with: `say` appends a step to `update.log`
/// (`update_files`), which the next launch shows when the install did not take.
fn sh_log_prelude(log: &Path) -> String {
    format!(
        r#"log={}
say() {{ echo "$(date +%s) $*" >> "$log" 2>/dev/null; }}"#,
        sh_quote(&log.to_string_lossy())
    )
}

/// The lines after the prelude of a script that replaces the app: it keeps the `installing`
/// marker (`update_files`: its PID and start time) beside the log while it works and removes
/// it when it ends, however it ends. A launch in between waits for it instead of judging an
/// install that is still under way (`update_wait_for_install`).
fn sh_marker_prelude(log: &Path) -> String {
    let dir = log.parent().unwrap_or_else(|| Path::new(""));
    format!(
        r#"marker={}
trap 'rm -f "$marker"' EXIT
trap 'exit 1' HUP INT TERM
echo "$$ $(date +%s)" > "$marker" 2>/dev/null"#,
        sh_quote(&crate::update_files::marker_path(dir).to_string_lossy())
    )
}

/// The end of the Mac script, however it comes (a restart or a log-out ends it early too): with the
/// app gone from its place the old one goes back, and nothing it made stays.
const MAC_TIDY: &str = r#"tidy() {
  if [ -n "$old" ] && [ -e "$old" ]; then
    if [ -e "$app" ]; then rm -rf "$old"; else mv "$old" "$app"; fi
  fi
  if [ -n "$new" ]; then rm -rf "$new"; fi
  if [ -n "$mnt" ] && [ -d "$mnt" ]; then
    hdiutil detach "$mnt" -force -quiet 2>/dev/null
    rmdir "$mnt" 2>/dev/null
  fi
  rm -f "$marker"
}"#;

/// The script that carries `plan` out once process `pid` has quit, logging its steps to `log`.
/// With `relaunch`, every path ends by starting the app, new or old; without it (an install on
/// quit) nothing is started. None for the Windows plans: the setup is started directly and the
/// zip is swapped in by the app itself (`swap_in_zip`).
///
/// For a `.deb` / `.rpm` the package is already installed when this runs (`update_install`
/// ran pkexec first): the script only waits for the old process and starts the new one.
pub fn script_for(plan: &Plan, pid: u32, relaunch: bool, log: &Path) -> Option<String> {
    let prelude = sh_log_prelude(log);
    let marking = sh_marker_prelude(log);
    Some(match plan {
        Plan::MacDmg { dmg, bundle } => {
            let dmg = sh_quote(&dmg.to_string_lossy());
            let app = sh_quote(&bundle.to_string_lossy());
            let start = if relaunch { r#"open "$app""# } else { "" };
            format!(
                r#"#!/bin/sh
# PS4Upload update: replace the app bundle with the one in the .dmg, then start it.
{prelude}
{marking}
pid={pid}
dmg={dmg}
app={app}
new= old= mnt=
{MAC_TIDY}
trap tidy EXIT
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 60 ]; do sleep 0.5; n=$((n+1)); done
# Still running after 30 s: it hung on the way out. Replacing a running app and opening it
# would only bring the old one forward.
if kill -0 "$pid" 2>/dev/null; then say "the app did not quit in 30 s: ended it"; kill -9 "$pid"; sleep 1; fi
mnt=$(mktemp -d /tmp/ps4upload-update.XXXXXX)
# hdiutil attach is deprecated from macOS 27 (still works); diskutil image is its successor.
# yes: an image with a licence agreement waits for an answer, and here nobody can give one.
if err=$(yes | hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$mnt" "$dmg" 2>&1 >/dev/null) \
  || err=$(yes | diskutil image attach --mountOptions nobrowse --readOnly --mountPoint "$mnt" "$dmg" 2>&1 >/dev/null); then
  src=$(ls -d "$mnt"/*.app 2>/dev/null | head -n 1)
  new="$app.new.$$"
  old="$app.old.$$"
  rm -rf "$new"
  if [ -z "$src" ]; then
    say "the .dmg holds no app"
  elif ! ditto "$src" "$new"; then
    say "could not copy the new app next to $app"
  elif ! mv "$app" "$old"; then
    say "could not move $app aside"
  elif mv "$new" "$app"; then
    rm -rf "$old"
    say "replaced $app"
  else
    mv "$old" "$app"
    say "could not put the new app in place of $app"
  fi
  rm -rf "$new"
  hdiutil detach "$mnt" -quiet || hdiutil detach "$mnt" -force -quiet
else
  say "could not open the .dmg: $(printf '%s' "$err" | tail -n 1)"
fi
rmdir "$mnt" 2>/dev/null
xattr -dr com.apple.quarantine "$app" 2>/dev/null
# Done before the app starts: the new version must not find an install still marked as running.
rm -f "$marker"
{start}
"#
            )
        }
        Plan::LinuxAppImage { zip, appimage } => {
            let zip = sh_quote(&zip.to_string_lossy());
            let target = sh_quote(&appimage.to_string_lossy());
            // Through the launcher beside it when it starts this AppImage, so its FUSE and
            // WebKit rescues apply to the new version too.
            let start = if relaunch {
                r#"launcher="$(dirname "$target")/PS4Upload.sh"
if [ "$(basename "$target")" = PS4Upload.AppImage ] && [ -x "$launcher" ]; then
  nohup "$launcher" >/dev/null 2>&1 &
else
  nohup "$target" >/dev/null 2>&1 &
fi"#
            } else {
                ""
            };
            format!(
                r#"#!/bin/sh
# PS4Upload update: replace the AppImage (and its launcher) with the zip's, then start it.
{prelude}
{marking}
pid={pid}
zip={zip}
target={target}
dir=
# Ended early (a restart, a log-out): nothing half made stays.
trap 'rm -rf "$target.new.$$" "$dir"; rm -f "$marker"' EXIT
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 60 ]; do sleep 0.5; n=$((n+1)); done
# Still running after 30 s: it hung on the way out.
if kill -0 "$pid" 2>/dev/null; then say "the app did not quit in 30 s: ended it"; kill -9 "$pid"; sleep 1; fi
dir=$(mktemp -d /tmp/ps4upload-update.XXXXXX)
if unzip -oq "$zip" -d "$dir" 2>/dev/null || python3 -c 'import sys,zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])' "$zip" "$dir"; then
  if [ ! -f "$dir/PS4Upload.AppImage" ]; then
    say "the zip holds no PS4Upload.AppImage"
  else
    chmod +x "$dir/PS4Upload.AppImage"
    if cp -f "$dir/PS4Upload.AppImage" "$target.new.$$" && mv -f "$target.new.$$" "$target"; then
      say "replaced $target"
    else
      rm -f "$target.new.$$"
      say "could not replace $target"
    fi
    if [ -f "$dir/PS4Upload.sh" ] && [ -f "$(dirname "$target")/PS4Upload.sh" ]; then
      cp -f "$dir/PS4Upload.sh" "$(dirname "$target")/PS4Upload.sh"
      chmod +x "$(dirname "$target")/PS4Upload.sh"
    fi
  fi
else
  say "could not unpack the zip (no unzip or python3?)"
fi
rm -rf "$dir"
# Done before the app starts: the new version must not find an install still marked as running.
rm -f "$marker"
{start}
"#
            )
        }
        Plan::WindowsSetup { .. } | Plan::WindowsZip { .. } => return None,
        Plan::LinuxPackage { exe, .. } => {
            if !relaunch {
                return None;
            }
            let exe = sh_quote(&exe.to_string_lossy());
            format!(
                r#"#!/bin/sh
# PS4Upload update: the package is installed; start the new version once the old one has quit.
{prelude}
pid={pid}
exe={exe}
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 60 ]; do sleep 0.5; n=$((n+1)); done
# Still running after 30 s: it hung on the way out.
if kill -0 "$pid" 2>/dev/null; then say "the app did not quit in 30 s: ended it"; kill -9 "$pid"; sleep 1; fi
nohup "$exe" >/dev/null 2>&1 &
"#
            )
        }
    })
}

/// `name` is one of this app's own files: what a portable copy's folder may have replaced, and
/// what a leftover there may be named after. The folder can be anyone's (Downloads, say), so
/// nothing else in it is ever touched.
fn is_own_file(name: &str) -> bool {
    crate::updates::is_plain_file_name(name)
        // A colon names a stream of another file on Windows.
        && !name.contains(':')
        && name
            .get(..9)
            .is_some_and(|start| start.eq_ignore_ascii_case("ps4upload"))
}

/// `<file><suffix>-<pid>` beside `file` (the same folder, so a move there is a rename).
fn beside(file: &Path, suffix: &str, pid: u32) -> PathBuf {
    let name = file
        .file_name()
        .map_or_else(|| APP_EXE.into(), |n| n.to_string_lossy().into_owned());
    file.with_file_name(format!("{name}{suffix}-{pid}"))
}

/// Where a file being replaced is renamed to.
fn aside_path(file: &Path, pid: u32) -> PathBuf {
    beside(file, ".old", pid)
}

/// Where a new file is unpacked to.
fn staged_path(file: &Path, pid: u32) -> PathBuf {
    beside(file, ".new", pid)
}

/// A leftover of an earlier swap: `<file>.old-<pid>` or `<file>.new-<pid>`, of this program
/// (`exe_name`, which the person may have renamed) or another of our own files.
fn is_swap_leftover(name: &str, exe_name: &str) -> bool {
    name.rsplit_once(".old-")
        .or_else(|| name.rsplit_once(".new-"))
        .is_some_and(|(file, pid)| {
            (file == exe_name || is_own_file(file))
                && !pid.is_empty()
                && pid.chars().all(|c| c.is_ascii_digit())
        })
}

/// The release zip's program (publish.yml, "Collect the files").
const APP_EXE: &str = "PS4Upload.exe";
/// The programs the zip must hold for the swap to be worth anything.
const ZIP_MUST_HOLD: [&str; 2] = [APP_EXE, "ps4upload-engine.exe"];
/// The update is far smaller; this only stops a damaged zip from filling the disk.
const UNPACKED_MAX_BYTES: u64 = 500 * 1024 * 1024;

type Archive = zip::ZipArchive<std::fs::File>;

/// The zip's files to swap in, as (index, name): the `PS4Upload.exe` in it and our own files
/// in the same folder of the zip.
fn zip_files(archive: &Archive) -> Result<Vec<(usize, String)>, String> {
    let mut entries: Vec<(usize, String, String)> = Vec::new();
    for i in 0..archive.len() {
        let Some(Ok(path)) = archive.name_for_index(i) else {
            continue;
        };
        let path = path.replace('\\', "/");
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
        if is_own_file(name) {
            entries.push((i, dir.to_string(), name.to_string()));
        }
    }
    let home = entries
        .iter()
        .find(|(_, _, name)| name.eq_ignore_ascii_case(APP_EXE))
        .map(|(_, dir, _)| dir.clone())
        .ok_or_else(|| format!("the zip holds no {APP_EXE}"))?;
    let files: Vec<(usize, String)> = entries
        .into_iter()
        .filter(|(_, dir, _)| *dir == home)
        .map(|(i, _, name)| (i, name))
        .collect();
    for (i, (_, name)) in files.iter().enumerate() {
        if files[..i].iter().any(|(_, n)| n.eq_ignore_ascii_case(name)) {
            return Err(format!("the zip holds more than one {name}"));
        }
    }
    for must in ZIP_MUST_HOLD {
        if !files.iter().any(|(_, n)| n.eq_ignore_ascii_case(must)) {
            return Err(format!("the zip holds no {must}"));
        }
    }
    Ok(files)
}

/// Unpack entry `index` (`name`) to `to`, at most `limit` bytes; returns how many. A `.exe` must
/// start like one ("MZ").
fn unpack(
    archive: &mut Archive,
    index: usize,
    name: &str,
    to: &Path,
    limit: u64,
) -> Result<u64, String> {
    use std::io::{Read, Write};
    let mut entry = archive
        .by_index(index)
        .map_err(|e| format!("read {name} in the zip: {e}"))?;
    let mut out = std::fs::File::create(to).map_err(|e| format!("create {}: {e}", to.display()))?;
    let mut head = [0u8; 2];
    entry
        .read_exact(&mut head)
        .map_err(|e| format!("unpack {name}: {e}"))?;
    if name.to_ascii_lowercase().ends_with(".exe") && &head != b"MZ" {
        return Err(format!("the {name} in the zip is not a Windows program"));
    }
    out.write_all(&head).map_err(|e| format!("write: {e}"))?;
    let copied = std::io::copy(&mut entry.take(limit), &mut out)
        .map_err(|e| format!("unpack {name} to {}: {e}", to.display()))?;
    if copied + 2 >= limit {
        return Err(format!("the {name} in the zip is too large"));
    }
    out.sync_all().map_err(|e| format!("write: {e}"))?;
    Ok(copied + 2)
}

/// Rename with a few retries: a virus scanner looking at a fresh file holds it for a moment.
fn rename_retrying(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = None;
    for i in 0..10 {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => last = Some(e),
        }
        if i < 9 {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

/// The files a swap replaced, in order: each file, and where the old one is (None: there was
/// none).
#[derive(Debug, PartialEq, Eq)]
pub struct Swap(Vec<(PathBuf, Option<PathBuf>)>);

/// Windows portable: put the zip's files in place of this copy's while it runs: its
/// `PS4Upload.exe` as `exe` (the running program, whatever its name), the others beside it under
/// their own names. `undo_swap` puts the old ones back. On any error nothing has changed. `say`
/// logs each step.
pub fn swap_in_zip(zip: &Path, exe: &Path, pid: u32, say: &dyn Fn(&str)) -> Result<Swap, String> {
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new();
    say(&format!(
        "unpacking {} beside {}",
        zip.display(),
        exe.display()
    ));
    let unpacked = stage_zip(zip, exe, pid, &mut staged);
    let result = unpacked.and_then(|()| put_in_place(&staged, pid));
    // What was put in place is no longer there.
    for (new, _) in &staged {
        let _ = std::fs::remove_file(new);
    }
    let swap = result?;
    say(&format!(
        "replaced {} and {} other files beside it",
        exe.display(),
        swap.0.len() - 1
    ));
    Ok(swap)
}

/// Unpacks every file, adding (staged, target) to `staged`: the app's own program last.
fn stage_zip(
    zip: &Path,
    exe: &Path,
    pid: u32,
    staged: &mut Vec<(PathBuf, PathBuf)>,
) -> Result<(), String> {
    let file = std::fs::File::open(zip).map_err(|e| format!("open {}: {e}", zip.display()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("read {}: {e}", zip.display()))?;
    let mut files = zip_files(&archive)?;
    files.sort_by_key(|(_, name)| name.eq_ignore_ascii_case(APP_EXE));
    let mut left = UNPACKED_MAX_BYTES;
    for (index, name) in files {
        let target = if name.eq_ignore_ascii_case(APP_EXE) {
            exe.to_path_buf()
        } else {
            exe.with_file_name(&name)
        };
        let new = staged_path(&target, pid);
        let _ = std::fs::remove_file(&new);
        staged.push((new.clone(), target));
        left = left.saturating_sub(unpack(&mut archive, index, &name, &new, left)?);
        // Downloaded by the app, so it carries no mark of the web; a zip saved by a browser and
        // put here by hand could, and its "unblock" is this stream.
        #[cfg(windows)]
        let _ = std::fs::remove_file(format!("{}:Zone.Identifier", new.display()));
    }
    Ok(())
}

/// Moves every staged file to its target, the old ones aside; puts everything back on an error.
fn put_in_place(staged: &[(PathBuf, PathBuf)], pid: u32) -> Result<Swap, String> {
    let mut done = Swap(Vec::new());
    for (new, target) in staged {
        let step = || -> Result<Option<PathBuf>, String> {
            let aside = if target.exists() {
                let aside = aside_path(target, pid);
                let _ = std::fs::remove_file(&aside);
                rename_retrying(target, &aside)
                    .map_err(|e| format!("could not move {} aside: {e}", target.display()))?;
                Some(aside)
            } else {
                None
            };
            rename_retrying(new, target).map_err(|e| {
                let back = aside
                    .as_ref()
                    .map_or(Ok(()), |aside| std::fs::rename(aside, target));
                format!(
                    "could not put the new {} in place: {e}{}",
                    target.display(),
                    back.err().map_or_else(String::new, |b| format!(
                        " (and the old one could not be put back: {b})"
                    ))
                )
            })?;
            Ok(aside)
        };
        match step() {
            Ok(aside) => done.0.push((target.clone(), aside)),
            Err(e) => {
                return Err(match undo_swap(&done) {
                    Ok(()) => e,
                    Err(u) => format!("{e} (and the files before it could not be put back: {u})"),
                });
            }
        }
    }
    Ok(done)
}

/// Put the old files back after a swap (the new version could not be started). Tries every
/// file, and gives the first error.
pub fn undo_swap(swap: &Swap) -> std::io::Result<()> {
    let mut result = Ok(());
    for (target, aside) in swap.0.iter().rev() {
        let back = std::fs::remove_file(target).and_then(|()| match aside {
            Some(aside) => std::fs::rename(aside, target),
            None => Ok(()),
        });
        if result.is_ok() {
            result = back;
        }
    }
    result
}

/// The environment variable a new version started by an update reads: the PID of the old one,
/// to wait for before anything else (its single-instance lock would otherwise send the new one
/// away, and its engine is still stopping).
pub const WAIT_PID_ENV: &str = "PS4UPLOAD_UPDATE_WAIT_PID";

/// Start the new `exe` (Windows portable), detached; it waits for this process to end.
fn spawn_new_exe(exe: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.env(WAIT_PID_ENV, std::process::id().to_string());
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("start the new version {}: {e}", exe.display()))
}

/// Started by an update (`WAIT_PID_ENV`): wait up to 30 s for the old version to end, then end
/// it. Called first thing in `run()`, before the single-instance check.
pub fn wait_for_previous_instance() {
    let Some(pid) = std::env::var(WAIT_PID_ENV)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
    else {
        return;
    };
    // Still single-threaded here; nothing this process starts should wait again.
    std::env::remove_var(WAIT_PID_ENV);
    if pid != std::process::id() {
        wait_for_pid(pid, std::time::Duration::from_secs(30));
    }
}

#[cfg(windows)]
fn wait_for_pid(pid: u32, limit: std::time::Duration) {
    use std::ffi::c_void;
    #[allow(non_snake_case)]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn TerminateProcess(handle: *mut c_void, code: u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const PROCESS_TERMINATE: u32 = 0x0001;
    const WAIT_TIMEOUT: u32 = 0x0000_0102;
    // SAFETY: plain kernel32 calls on a handle this function owns and closes.
    unsafe {
        let h = OpenProcess(SYNCHRONIZE | PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return; // Already gone.
        }
        if WaitForSingleObject(h, limit.as_millis().min(u32::MAX as u128) as u32) == WAIT_TIMEOUT {
            TerminateProcess(h, 1);
            WaitForSingleObject(h, 5_000);
        }
        CloseHandle(h);
    }
}

#[cfg(unix)]
fn wait_for_pid(pid: u32, limit: std::time::Duration) {
    let Ok(pid) = i32::try_from(pid) else {
        return;
    };
    let alive = || {
        // SAFETY: signal 0 only checks that the process exists.
        unsafe { libc::kill(pid, 0) == 0 }
    };
    let until = std::time::Instant::now() + limit;
    while alive() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if alive() {
        // SAFETY: as above; the old version hung on its way out.
        unsafe {
            libc::kill(pid, libc::SIGKILL);
        }
    }
}

#[cfg(not(any(unix, windows)))]
fn wait_for_pid(_pid: u32, _limit: std::time::Duration) {}

/// Delete what earlier updates left: the old files a swap moved aside (once that version has
/// ended, which `wait_for_previous_instance` saw to) and the scripts in the temp folder. Only
/// names this module creates.
pub fn clean_leftovers() {
    if let Ok(exe) = std::env::current_exe() {
        if let (Some(dir), Some(name)) = (exe.parent(), exe.file_name().and_then(|n| n.to_str())) {
            clean_swap_leftovers(dir, name);
        }
        let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
        match restart_for(std::env::consts::OS, &exe, appimage.as_deref()) {
            Restart::MacBundle(app) | Restart::AppImage(app) => {
                clean_script_leftovers(&app, &pid_alive)
            }
            Restart::Exe(_) => {}
        }
    }
    if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
        for e in entries.flatten() {
            let name = e.file_name();
            let Some(name) = name.to_str() else { continue };
            // The private script folders: only a real folder (never through a link), only the
            // one file this module puts there, and the folder only once it is empty.
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            if is_dir && is_old_script_dir(name, std::process::id()) {
                let _ = std::fs::remove_file(e.path().join(SCRIPT_FILE));
                let _ = std::fs::remove_dir(e.path());
            }
        }
    }
}

fn clean_swap_leftovers(dir: &Path, exe_name: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if e.file_name()
            .to_str()
            .is_some_and(|n| is_swap_leftover(n, exe_name))
        {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The PID in `<app_name>.new.<pid>` or `<app_name>.old.<pid>`: what a Mac or AppImage update
/// script (`script_for`) puts beside the app while it works. None for any other name.
fn script_leftover_pid(name: &str, app_name: &str) -> Option<u32> {
    let rest = name.strip_prefix(app_name)?;
    let pid = rest
        .strip_prefix(".new.")
        .or_else(|| rest.strip_prefix(".old."))?;
    if !pid.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    pid.parse().ok()
}

/// Delete what an update script that was killed left beside `app`. One still running (`alive`)
/// keeps its files.
fn clean_script_leftovers(app: &Path, alive: &dyn Fn(u32) -> bool) {
    let (Some(dir), Some(app_name)) = (app.parent(), app.file_name().and_then(|n| n.to_str()))
    else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let pid = name
            .to_str()
            .and_then(|n| script_leftover_pid(n, app_name));
        if pid.is_none_or(alive) {
            continue;
        }
        // The app itself is a folder on a Mac; a link is removed, never followed.
        let _ = if e.file_type().is_ok_and(|t| t.is_dir()) {
            std::fs::remove_dir_all(e.path())
        } else {
            std::fs::remove_file(e.path())
        };
    }
}

fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".ps4upload-write-test-{}", std::process::id()));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Whether `prog` is an executable file in a `$PATH` directory.
#[cfg(target_os = "linux")]
fn on_path(prog: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|d| {
            std::fs::metadata(d.join(prog))
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    })
}

/// This copy's plan for `download`, from the running program and the platform.
pub fn plan(download: &Path) -> Option<Plan> {
    let exe = std::env::current_exe().ok()?;
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let plain = plan_for(
        std::env::consts::OS,
        download,
        &exe,
        appimage.as_deref(),
        &dir_writable,
    );
    #[cfg(target_os = "linux")]
    if plain.is_none() && appimage.is_none() {
        // The path the package database knows (/usr/bin/x may be a link into /opt): it is
        // what starts the new version, since /proc/self/exe reads "(deleted)" once replaced.
        let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
        return package_plan_for(
            download,
            &exe,
            crate::updates::linux_package_kind(),
            Path::new("/run/ostree-booted").exists(),
            on_path("pkexec"),
        );
    }
    plain
}

/// What the AppImage's `AppRun` (linuxdeploy, plus its GTK and GStreamer hooks) points into the
/// bundle. A system program started with these loads the bundle's libraries instead of its own:
/// a shell can die at once on a bundled library older than it needs, and the update script with
/// it.
const APPIMAGE_BUNDLE_ENV: &[&str] = &[
    "LD_LIBRARY_PATH",
    "PYTHONHOME",
    "PYTHONPATH",
    "PERLLIB",
    "QT_PLUGIN_PATH",
    "GST_PLUGIN_SYSTEM_PATH",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "GST_PLUGIN_PATH_1_0",
    "GST_PLUGIN_SCANNER_1_0",
    "GST_PTP_HELPER_1_0",
    "GST_REGISTRY_REUSE_PLUGIN_SCANNER",
    "GTK_PATH",
    "GTK_EXE_PREFIX",
    "GTK_DATA_PREFIX",
    "GTK_THEME",
    "GTK_IM_MODULE_FILE",
    "GDK_PIXBUF_MODULE_FILE",
    "GIO_MODULE_DIR",
    "GI_TYPELIB_PATH",
    "GSETTINGS_SCHEMA_DIR",
];

/// Starts `cmd` (the update script) with the system's own libraries when this copy runs as an
/// AppImage. `LD_PRELOAD`, `APPIMAGE_EXTRACT_AND_RUN` and the `WEBKIT_*` switches stay: the
/// launcher (PS4Upload.sh) set them, and the app the script starts again needs them too.
///
/// Also for the other system programs this app starts through a shell (`xdg-open`): the same
/// shell dies the same way with these set.
pub(crate) fn without_appimage_env(cmd: &mut std::process::Command, appimage: bool) {
    if appimage {
        for var in APPIMAGE_BUNDLE_ENV {
            cmd.env_remove(var);
        }
    }
}

/// The script inside one of this module's private script folders.
const SCRIPT_FILE: &str = "update.sh";

/// `script` as a new file in a new folder of its own under `temp`, the folder open to this user
/// only (0700). The shared temp folder is writable by everyone: a script at a name others can
/// guess could be put there first (or as a link) and would then be run, or written through.
/// Neither the folder nor the file is ever one that was already there.
fn write_private_script(temp: &Path, pid: u32, script: &str) -> Result<PathBuf, String> {
    use std::io::Write;
    let mut last = String::new();
    for attempt in 0..16u32 {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = temp.join(format!("ps4upload-update-{pid}-{nanos:x}{attempt:x}"));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        // Not recursive: fails when anything (a folder, a file, a link) has the name.
        match builder.create(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                last = format!("create {}: {e}", dir.display());
                continue;
            }
            Err(e) => return Err(format!("create {}: {e}", dir.display())),
        }
        let path = dir.join(SCRIPT_FILE);
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o700);
        }
        return opts
            .open(&path)
            .and_then(|mut f| f.write_all(script.as_bytes()))
            .map(|()| path.clone())
            .map_err(|e| {
                let _ = std::fs::remove_file(&path);
                let _ = std::fs::remove_dir(&dir);
                format!("write {}: {e}", path.display())
            });
    }
    Err(last)
}

/// Whether `name` is a private script folder an earlier run (`not_pid`: not this one) made.
fn is_old_script_dir(name: &str, not_pid: u32) -> bool {
    let Some((pid, rest)) = name
        .strip_prefix("ps4upload-update-")
        .and_then(|r| r.split_once('-'))
    else {
        return false;
    };
    !pid.is_empty()
        && pid.chars().all(|c| c.is_ascii_digit())
        && pid != not_pid.to_string()
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_hexdigit())
}

/// Start `script` (a shell script) detached from this process, so it outlives the app.
/// Returns its PID.
fn spawn_detached(script: &str) -> Result<u32, String> {
    let path = write_private_script(&std::env::temp_dir(), std::process::id(), script)?;
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.arg(&path);
    without_appimage_env(&mut cmd, std::env::var_os("APPIMAGE").is_some());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own process group: nothing that ends the app's group ends the update.
        cmd.process_group(0);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|child| child.id())
        .map_err(|e| format!("start the update: {e}"))
}

/// Start the Windows setup on its own, detached, so it outlives the app. Returns its PID.
fn spawn_setup(installer: &Path, relaunch: bool) -> Result<u32, String> {
    let mut cmd = std::process::Command::new(installer);
    cmd.args(windows_setup_args(relaunch));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|child| child.id())
        .map_err(|e| format!("start the update setup {}: {e}", installer.display()))
}

/// What `update_download` tells the renderer about installing `path` on this copy:
/// (`update_install` can, it asks for a password).
pub fn install_ability(path: &str) -> (bool, bool) {
    match plan(Path::new(path)) {
        Some(p) => (true, p.needs_password()),
        None => (false, false),
    }
}

/// Whether this copy installs `download` by itself without a password: what install on quit
/// (and the automatic install) need.
fn installs_quietly(download: &Path) -> bool {
    plan(download).is_some_and(|p| !p.needs_password())
}

/// Whether this copy would install the release file `filename` by itself, without a password,
/// asked before it is downloaded: the renderer then downloads it in the background so it
/// installs when the app quits. The same plan `install_ability` makes, for where
/// `update_download` would save it (the plan reads only the name and this copy's own folders).
/// False too for a file the release does not sign: it would not be downloaded.
#[tauri::command]
pub async fn update_can_self_install(app: AppHandle, filename: String) -> Result<bool, String> {
    if !crate::updates::is_plain_file_name(&filename) {
        return Err(coded(
            "update_bad_name",
            serde_json::json!({ "name": filename }),
        ));
    }
    if crate::updates::offered_unsigned(&filename) {
        return Ok(false);
    }
    let dir = crate::update_files::updates_dir(&app)?;
    // Off the main thread: the plan probes the app's folder with a write (a slow disk).
    tauri::async_runtime::spawn_blocking(move || installs_quietly(&dir.join(filename)))
        .await
        .map_err(|e| format!("update_can_self_install: {e}"))
}

/// `path` as a downloaded update: a file `update_download` saved in the updates folder, never
/// an arbitrary path. Returns it and the updates folder.
fn downloaded_update(app: &AppHandle, path: &str) -> Result<(PathBuf, PathBuf), String> {
    let download = PathBuf::from(path);
    let dir = crate::update_files::updates_dir(app)?;
    if download.parent() != Some(dir.as_path()) || !download.is_file() {
        return Err(coded(
            "update_not_downloaded",
            serde_json::json!({ "path": path }),
        ));
    }
    Ok((download, dir))
}

/// The version `download` installs: the one in the release file name (`PS4Upload-<version>-…`),
/// else the one the renderer names.
fn target_version(download: &Path, named: Option<&str>) -> String {
    download
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(crate::update_files::release_file_version)
        .or_else(|| named.map(|v| v.trim().trim_start_matches('v')))
        .unwrap_or_default()
        .to_string()
}

/// Start carrying out `plan` (for a package, its pkexec step has already run), logging to the
/// updates folder `dir`.
fn start(plan: &Plan, relaunch: bool, dir: &Path) -> Result<(), String> {
    let say = |line: &str| crate::update_files::log(dir, line);
    if let Plan::WindowsZip { zip, exe } = plan {
        let swap = swap_in_zip(zip, exe, std::process::id(), &say)?;
        if relaunch {
            if let Err(e) = spawn_new_exe(exe) {
                // Put the old files back: the app stays open as it was.
                let undone = undo_swap(&swap);
                say(&format!("{e}; old version put back: {undone:?}"));
                return Err(e);
            }
            say("started the new version");
        }
        return Ok(());
    }
    let log = crate::update_files::log_path(dir);
    // The installer's marker, written here as well as by the script (its first lines), so no
    // launch can fall between this app's end and the script's start. The Windows setup cannot
    // write one: this is its only marker, and its process ending is what ends it.
    let mark = |pid: u32| {
        crate::update_files::write_marker(
            dir,
            crate::update_files::Marker {
                pid,
                started: crate::update_files::now_secs(),
            },
        );
    };
    match script_for(plan, std::process::id(), relaunch, &log) {
        Some(script) => {
            let pid = spawn_detached(&script)?;
            if plan.replaces_the_app_after_quit() {
                mark(pid);
            }
            Ok(())
        }
        None => match plan {
            Plan::WindowsSetup { installer, .. } => spawn_setup(installer, relaunch).map(mark),
            Plan::LinuxPackage { .. } => Ok(()),
            _ => Err("no way to install this update".into()),
        },
    }
}

/// Whether process `pid` is running now.
#[cfg(unix)]
pub(crate) fn pid_alive(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 only checks that the process exists. EPERM: it does, as another user.
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(windows)]
pub(crate) fn pid_alive(pid: u32) -> bool {
    use std::ffi::c_void;
    #[allow(non_snake_case)]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_TIMEOUT: u32 = 0x0000_0102;
    // SAFETY: plain kernel32 calls on a handle this function owns and closes.
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let running = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        CloseHandle(h);
        running
    }
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn pid_alive(_pid: u32) -> bool {
    false
}

/// How long a launch waits for a running installer before it carries on in the old version
/// without saying anything (the next launch judges). An install is the app's own quit (30 s
/// at most) and a copy of the app.
const INSTALL_WAIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(150);

/// How a wait for the installer ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitEnd {
    /// It removed its marker: it is done, whatever it did.
    Finished,
    /// Its process is gone and the marker is still there.
    Stale,
    /// Still working after the limit.
    TimedOut,
}

/// Wait for the installer the marker in `dir` names, at most `limit`, looking every `poll`.
/// A stale marker is left for `settle_unless_installing` to clear and explain.
pub fn wait_for_installer(
    dir: &Path,
    limit: std::time::Duration,
    poll: std::time::Duration,
    alive: &dyn Fn(u32) -> bool,
) -> WaitEnd {
    use crate::update_files::{marker_state_in, now_secs, MarkerState};
    let until = std::time::Instant::now() + limit;
    loop {
        match marker_state_in(dir, now_secs(), alive) {
            MarkerState::None => return WaitEnd::Finished,
            MarkerState::Stale(_) => return WaitEnd::Stale,
            MarkerState::Live(_) => {}
        }
        if std::time::Instant::now() >= until {
            return WaitEnd::TimedOut;
        }
        std::thread::sleep(poll);
    }
}

/// What the app does once the wait is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AfterInstall {
    /// The program on disk is not the one running: start it and quit.
    Relaunch,
    /// The installer ended and the program is the same: judge the install now
    /// (`update_last_install`), which says what really happened.
    Report,
    /// The installer is still working: carry on, say nothing.
    KeepRunning,
}

/// The decision: start again only into a program that really changed, report only an install
/// that ended.
pub fn after_install(end: WaitEnd, program_changed: bool) -> AfterInstall {
    match end {
        WaitEnd::TimedOut => AfterInstall::KeepRunning,
        _ if program_changed => AfterInstall::Relaunch,
        _ => AfterInstall::Report,
    }
}

/// What tells one copy of the program file from another at the same path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramStamp {
    len: u64,
    modified: Option<std::time::SystemTime>,
    /// The inode (Unix): a replaced file is a new one even with the same size and time.
    id: u64,
}

pub fn program_stamp(path: &Path) -> Option<ProgramStamp> {
    let meta = std::fs::metadata(path).ok()?;
    #[cfg(unix)]
    let id = std::os::unix::fs::MetadataExt::ino(&meta);
    #[cfg(not(unix))]
    let id = 0;
    Some(ProgramStamp {
        len: meta.len(),
        modified: meta.modified().ok(),
        id,
    })
}

/// Whether the program at the path this process started from was replaced since: both stamps
/// known and different. A program that is missing now (a swap that stopped halfway) is not
/// something to start.
pub fn program_changed(before: Option<&ProgramStamp>, after: Option<&ProgramStamp>) -> bool {
    matches!((before, after), (Some(b), Some(a)) if a != b)
}

/// The file an update replaces for this copy: the AppImage it runs as, else the program.
fn program_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
}

static STARTED_AS: std::sync::OnceLock<Option<(PathBuf, ProgramStamp)>> =
    std::sync::OnceLock::new();

/// Remember the program file this process started from. Called first thing in `run()`.
pub fn note_program() {
    STARTED_AS.get_or_init(|| {
        let path = program_path()?;
        let stamp = program_stamp(&path)?;
        Some((path, stamp))
    });
}

fn program_changed_since_start() -> bool {
    match STARTED_AS.get().and_then(Option::as_ref) {
        Some((path, before)) => program_changed(Some(before), program_stamp(path).as_ref()),
        None => false,
    }
}

/// What starts this copy again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Restart {
    /// `open` the `.app` bundle.
    MacBundle(PathBuf),
    /// The AppImage, through the launcher beside it when it has one.
    AppImage(PathBuf),
    /// The program itself.
    Exe(PathBuf),
}

/// How this copy is started again: as the install scripts start it.
pub fn restart_for(os: &str, exe: &Path, appimage: Option<&Path>) -> Restart {
    if os == "linux" {
        if let Some(a) = appimage {
            return Restart::AppImage(a.to_path_buf());
        }
    }
    if os == "macos" {
        // …/PS4Upload.app/Contents/MacOS/PS4Upload
        let bundle = exe.parent().and_then(Path::parent).and_then(Path::parent);
        if let Some(b) = bundle.filter(|b| b.extension().is_some_and(|e| e == "app")) {
            return Restart::MacBundle(b.to_path_buf());
        }
    }
    Restart::Exe(exe.to_path_buf())
}

/// The script that starts the app again once process `pid` (this one) has quit.
pub fn restart_script(restart: &Restart, pid: u32, log: &Path) -> String {
    let prelude = sh_log_prelude(log);
    let (target, start) = match restart {
        Restart::MacBundle(app) => (app, r#"open "$target""#),
        Restart::AppImage(appimage) => (
            appimage,
            r#"launcher="$(dirname "$target")/PS4Upload.sh"
if [ "$(basename "$target")" = PS4Upload.AppImage ] && [ -x "$launcher" ]; then
  nohup "$launcher" >/dev/null 2>&1 &
else
  nohup "$target" >/dev/null 2>&1 &
fi"#,
        ),
        Restart::Exe(exe) => (exe, r#"nohup "$target" >/dev/null 2>&1 &"#),
    };
    let target = sh_quote(&target.to_string_lossy());
    format!(
        r#"#!/bin/sh
# PS4Upload update: the update finished while the app was open; start the new version once
# this one has quit.
{prelude}
pid={pid}
target={target}
n=0
while kill -0 "$pid" 2>/dev/null && [ "$n" -lt 60 ]; do sleep 0.5; n=$((n+1)); done
# Still running after 30 s: it hung on the way out.
if kill -0 "$pid" 2>/dev/null; then say "the app did not quit in 30 s: ended it"; kill -9 "$pid"; sleep 1; fi
{start}
"#
    )
}

/// Start this copy again once it has quit.
fn relaunch(dir: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("find the app to start again: {e}"))?;
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let restart = restart_for(std::env::consts::OS, &exe, appimage.as_deref());
    if cfg!(windows) {
        return spawn_new_exe(&exe);
    }
    let log = crate::update_files::log_path(dir);
    spawn_detached(&restart_script(&restart, std::process::id(), &log)).map(|_| ())
}

/// An installer is working (`update_last_install` said `pending`): wait for it, bounded, then
/// either start again into the program it put in place (the app quits; this never returns to
/// a live window), or tell the renderer to ask for the outcome (`report`), or to carry on
/// (`keep-running`: it is still working after the limit).
#[tauri::command]
pub async fn update_wait_for_install(app: AppHandle) -> Result<AfterInstall, String> {
    use crate::update_files as files;
    let dir = files::updates_dir(&app)?;
    let waited = dir.clone();
    let end = tauri::async_runtime::spawn_blocking(move || {
        wait_for_installer(
            &waited,
            INSTALL_WAIT_LIMIT,
            std::time::Duration::from_millis(500),
            &pid_alive,
        )
    })
    .await
    .map_err(|e| format!("update_wait_for_install: {e}"))?;
    let next = after_install(end, program_changed_since_start());
    if next != AfterInstall::Relaunch {
        return Ok(next);
    }
    files::log(
        &dir,
        "the update finished while the app was open: starting the new version",
    );
    if let Err(e) = relaunch(&dir) {
        files::log(&dir, &format!("could not start it: {e}"));
        return Ok(AfterInstall::Report);
    }
    // Nothing armed may start a second install on the way out.
    on_quit_slot().clear();
    quit_for_update(&app).await;
    Ok(next)
}

/// Whether an installer is at work in `dir` right now: a second install must not start
/// beside it.
fn install_running(dir: &Path) -> bool {
    use crate::update_files::{marker_state_in, now_secs, MarkerState};
    matches!(
        marker_state_in(dir, now_secs(), &pid_alive),
        MarkerState::Live(_)
    )
}

/// Record the install (`update_files`), then start it. A failure to start is recorded as the
/// reason, so that version is not tried again by itself (`update_last_install`).
fn record_and_start(
    plan: &Plan,
    relaunch: bool,
    dir: &Path,
    record: &crate::update_files::InstallRecord,
) -> Result<(), String> {
    use crate::update_files as files;
    let _ = files::write_record(dir, record);
    files::log(
        dir,
        &format!(
            "installing {} over {} from {}",
            record.to,
            record.from,
            record.file.display()
        ),
    );
    start(plan, relaunch, dir).inspect_err(|e| {
        files::log(dir, &format!("failed: {e}"));
        let mut failed = record.clone();
        failed.error = Some(e.clone());
        // The app says so itself right now: the next launch need not say it again.
        failed.reported = true;
        let _ = files::write_record(dir, &failed);
    })
}

/// What a pkexec exit status means. The renderer matches the two fixed strings to fall back
/// to the command to copy.
pub fn pkexec_outcome(code: Option<i32>, stderr: &str) -> Result<(), String> {
    match code {
        Some(0) => Ok(()),
        // The password prompt was dismissed, or the user is not allowed.
        Some(126) => Err("pkexec-cancelled".into()),
        // No polkit agent to ask with, or the program was not found.
        Some(127) => Err("pkexec-unavailable".into()),
        other => {
            let tail: String = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("")
                .chars()
                .take(300)
                .collect();
            Err(format!(
                "the package manager did not install the update (exit {}){}",
                other.map_or_else(|| "signal".to_string(), |c| c.to_string()),
                if tail.is_empty() {
                    String::new()
                } else {
                    format!(": {tail}")
                }
            ))
        }
    }
}

/// Install `package` as root through `pkexec` and wait for it; the desktop shows its password
/// prompt. The app stays open throughout, so a refusal changes nothing.
async fn run_pkexec(manager: PackageManager, package: &Path) -> Result<(), String> {
    let sha256 = crate::updates::verified_sha256(package)?;
    let out = tokio::process::Command::new("pkexec")
        .args(pkexec_args(manager, package, &sha256))
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "pkexec-unavailable".to_string()
            } else {
                format!("start pkexec: {e}")
            }
        })?;
    pkexec_outcome(out.status.code(), &String::from_utf8_lossy(&out.stderr))
}

/// The update armed to install when the app quits (`update_install_on_quit`).
struct Armed {
    download: PathBuf,
    dir: PathBuf,
    record: crate::update_files::InstallRecord,
}

/// What waits for the app to quit. Dropping it (`clear`) also refuses what was still on its way:
/// arming checks the whole file first, and a transfer may start (and disarm) meanwhile.
struct Waiting<T> {
    turn: u64,
    held: Option<T>,
}

impl<T> Waiting<T> {
    const fn new() -> Self {
        Self {
            turn: 0,
            held: None,
        }
    }

    /// Keeps `item`, unless something was cleared or begun since `turn`.
    fn put(&mut self, turn: u64, item: T) -> bool {
        let current = turn == self.turn;
        if current {
            self.held = Some(item);
        }
        current
    }

    /// Nothing waits any more; returns the turn a new item has to be put with.
    fn clear(&mut self) -> u64 {
        self.turn += 1;
        self.held = None;
        self.turn
    }
}

static ON_QUIT: Mutex<Waiting<Armed>> = Mutex::new(Waiting::new());

fn on_quit_slot() -> std::sync::MutexGuard<'static, Waiting<Armed>> {
    ON_QUIT.lock().unwrap_or_else(|p| p.into_inner())
}

fn record_for(
    app: &AppHandle,
    download: &Path,
    version: Option<&str>,
) -> crate::update_files::InstallRecord {
    crate::update_files::InstallRecord {
        from: app.package_info().version.to_string(),
        to: target_version(download, version),
        file: download.to_path_buf(),
        error: None,
        reported: false,
    }
}

/// Arm (a path) or disarm (None) installing a downloaded update when the app quits. Returns
/// whether it is armed: only an update this copy installs without a password can be. The
/// renderer arms it only while nothing transfers and disarms it when a transfer starts.
#[tauri::command]
pub async fn update_install_on_quit(
    app: AppHandle,
    path: Option<String>,
    version: Option<String>,
) -> Result<bool, String> {
    // Nothing stays armed while this is checked, and a later call (a disarm) wins over this one.
    let turn = on_quit_slot().clear();
    let Some(path) = path else {
        return Ok(false);
    };
    let (download, dir) = downloaded_update(&app, &path)?;
    // Off the main thread: this runs whenever a transfer starts or ends while an update waits,
    // the file is hashed again (only a download that matched its release is ever armed), and the
    // plan probes the app's folder with a write and, on Linux, asks the package database.
    let probe = download.clone();
    let quiet = tauri::async_runtime::spawn_blocking(move || {
        crate::updates::check_verified(&probe).map(|()| installs_quietly(&probe))
    })
    .await
    .map_err(|e| format!("update_install_on_quit: {e}"))??;
    let record = record_for(&app, &download, version.as_deref());
    Ok(quiet
        && on_quit_slot().put(
            turn,
            Armed {
                download,
                dir,
                record,
            },
        ))
}

/// The app is quitting (lib.rs, `RunEvent::Exit`, the engine stopped): start the armed update, if any, without
/// starting the app again. Best effort: a failure leaves the old version and the download.
pub fn install_armed_on_quit() {
    let Some(armed) = on_quit_slot().held.take() else {
        return;
    };
    // Never over the same version or a newer one.
    if !crate::updates::is_newer(&armed.record.from, &armed.record.to) {
        return;
    }
    // An earlier quit's install is still working (the app was opened again meanwhile).
    if install_running(&armed.dir) {
        return;
    }
    // Hashed again: the file waited on disk since it was armed.
    let result = match (
        plan(&armed.download),
        crate::updates::check_verified(&armed.download),
    ) {
        (_, Err(e)) => Err(e),
        (Some(p), Ok(())) if !p.needs_password() => {
            record_and_start(&p, false, &armed.dir, &armed.record)
        }
        _ => Err("the armed update can no longer be installed".into()),
    };
    if let Err(e) = result {
        let _ = std::io::Write::write_fmt(
            &mut std::io::stderr(),
            format_args!("[self_install] install on quit: {e}\n"),
        );
    }
}

/// Quit so the user can replace the app by hand: a running app can't be replaced. Nothing is left
/// armed, or an install on quit would be replacing the app at the same time.
#[tauri::command]
pub fn update_quit_for_manual_install(app: AppHandle) {
    on_quit_slot().clear();
    app.exit(0);
}

/// Install the downloaded update at `path` (version `version`) and restart into it. The app
/// quits once the install has started; the new version (or, after a failure the script saw,
/// the old one) starts again when it is done. An error means the app stays open, unchanged.
#[tauri::command]
pub async fn update_install(
    app: AppHandle,
    path: String,
    version: Option<String>,
) -> Result<(), String> {
    let (download, dir) = downloaded_update(&app, &path)?;
    if install_running(&dir) {
        return Err(code_only("update_installing"));
    }
    let probe = download.clone();
    // Only a download that passed its checksum and signature, hashed again now: the file sat in
    // the updates folder since, and this runs it.
    let plan = tauri::async_runtime::spawn_blocking(move || {
        crate::updates::check_verified(&probe)?;
        plan(&probe).ok_or_else(|| code_only("update_cannot_self_install"))
    })
    .await
    .map_err(|e| format!("update_install: {e}"))??;
    if let Plan::LinuxPackage {
        package, manager, ..
    } = &plan
    {
        run_pkexec(*manager, package).await?;
    }
    // This install replaces any armed for the quit.
    on_quit_slot().clear();
    let record = record_for(&app, &download, version.as_deref());
    // The Windows setup replaces the engine's program too: it must not be running then. The
    // scripts and the zip swap do their part after this app, engine included, has gone.
    let stop_first = matches!(plan, Plan::WindowsSetup { .. });
    if stop_first {
        stop_engine().await;
    }
    // Off the async workers: the zip swap unpacks, and retries a rename for seconds.
    let started =
        tauri::async_runtime::spawn_blocking(move || record_and_start(&plan, true, &dir, &record))
            .await
            .unwrap_or_else(|e| Err(format!("update_install: {e}")));
    if let Err(e) = started {
        if stop_first {
            start_engine().await;
        }
        return Err(e);
    }
    quit_for_update(&app).await;
    Ok(())
}

async fn stop_engine() {
    #[cfg(desktop)]
    crate::engine::stop().await;
}

/// The app stays open after all: its engine too.
async fn start_engine() {
    #[cfg(desktop)]
    if let Err(e) = crate::engine::restart().await {
        let _ = std::io::Write::write_fmt(
            &mut std::io::stderr(),
            format_args!("[self_install] engine not started again: {e}\n"),
        );
    }
}

/// Quits for an update that waits for this process to end: it must end. `RunEvent::Exit` stops
/// the engine (its stop is time-boxed); if the event loop never gets there, the process ends
/// anyway, and the engine with it (its input closes).
async fn quit_for_update(app: &AppHandle) {
    // Let the reply reach the window before the app goes.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    #[cfg(desktop)]
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(15));
        std::process::exit(0);
    });
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const YES: &dyn Fn(&Path) -> bool = &|_: &Path| true;

    /// A file or link put at a guessable name in the shared temp folder would be written through
    /// and run.
    #[test]
    fn the_update_script_gets_a_folder_and_file_of_its_own() {
        let temp =
            crate::test_tmp::temp_path(format!("ps4upload-private-script-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        std::fs::create_dir_all(&temp).unwrap();
        let a = write_private_script(&temp, 4242, "echo a\n").unwrap();
        let b = write_private_script(&temp, 4242, "echo b\n").unwrap();
        assert_ne!(a, b, "never a file that was there");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "echo a\n");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "echo b\n");
        for path in [&a, &b] {
            let dir = path.parent().unwrap();
            assert_eq!(path.file_name().unwrap(), SCRIPT_FILE);
            assert_eq!(dir.parent().unwrap(), temp);
            let name = dir.file_name().unwrap().to_str().unwrap();
            assert!(is_old_script_dir(name, 1), "{name}");
            assert!(!is_old_script_dir(name, 4242), "this run's own stays");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(dir).unwrap().permissions().mode();
                assert_eq!(mode & 0o777, 0o700, "open to this user only");
            }
        }
        // The old single-file names and anything else are not taken for a script folder.
        for name in [
            "ps4upload-update-12.sh",
            "ps4upload-update-12",
            "ps4upload-update--ab",
            "ps4upload-update-12-",
            "ps4upload-update-12-zz",
            "ps4upload-update-x-ab",
            "other-12-ab",
        ] {
            assert!(!is_old_script_dir(name, 1), "{name}");
        }
        let _ = std::fs::remove_dir_all(&temp);
    }

    /// A licence agreement in the installer waits for an answer, and the update script has nobody
    /// to give one.
    #[test]
    fn no_installer_shows_a_licence_agreement() {
        for config in [
            include_str!("../tauri.conf.json"),
            include_str!("../tauri.release.conf.json"),
        ] {
            assert!(!config.contains("licenseFile"));
        }
    }

    #[test]
    fn the_mac_script_answers_a_licence_agreement_and_keeps_the_reason() {
        let plan = Plan::MacDmg {
            dmg: "/d/u.dmg".into(),
            bundle: "/Applications/P.app".into(),
        };
        let script = script_for(&plan, 1, true, Path::new("/l")).unwrap();
        assert!(script.contains("yes | hdiutil attach"));
        assert!(script.contains("yes | diskutil image attach"));
        assert!(script.contains(r#"could not open the .dmg: $(printf"#));
    }
    const NO: &dyn Fn(&Path) -> bool = &|_: &Path| false;

    #[test]
    fn the_update_script_does_not_inherit_the_appimage_loader_env() {
        let removed = |appimage: bool| {
            let mut cmd = std::process::Command::new("/bin/sh");
            without_appimage_env(&mut cmd, appimage);
            cmd.get_envs()
                .map(|(k, v)| {
                    assert!(v.is_none(), "{k:?} is set, not removed");
                    k.to_string_lossy().into_owned()
                })
                .collect::<Vec<_>>()
        };
        // An AppImage: every bundle path goes, LD_LIBRARY_PATH first of all; what the
        // launcher set for the app (LD_PRELOAD and the rest) stays.
        let gone = removed(true);
        assert!(gone.iter().any(|k| k == "LD_LIBRARY_PATH"));
        assert_eq!(gone.len(), APPIMAGE_BUNDLE_ENV.len());
        for kept in [
            "LD_PRELOAD",
            "APPIMAGE_EXTRACT_AND_RUN",
            "WEBKIT_DISABLE_DMABUF_RENDERER",
        ] {
            assert!(!gone.iter().any(|k| k == kept), "{kept} must be kept");
        }
        // Not an AppImage (a .deb / .rpm install, macOS): the environment is left alone.
        assert!(removed(false).is_empty());
    }

    #[test]
    fn each_platform_gets_its_own_plan_or_none() {
        let mac_exe = Path::new("/Applications/PS4Upload.app/Contents/MacOS/PS4Upload");
        assert_eq!(
            plan_for(
                "macos",
                Path::new("/d/PS4Upload-7.6.0-mac-arm64.dmg"),
                mac_exe,
                None,
                YES
            ),
            Some(Plan::MacDmg {
                dmg: "/d/PS4Upload-7.6.0-mac-arm64.dmg".into(),
                bundle: "/Applications/PS4Upload.app".into(),
            })
        );
        // /Applications not writable (a standard account): by hand.
        assert_eq!(
            plan_for("macos", Path::new("/d/x-mac-arm64.dmg"), mac_exe, None, NO),
            None
        );
        // Run from inside the mounted .dmg, not a bundle we can swap.
        assert_eq!(
            plan_for(
                "macos",
                Path::new("/d/x.dmg"),
                Path::new("/usr/local/bin/ps4upload"),
                None,
                YES
            ),
            None
        );
        let win_exe = Path::new(r"C:\Users\me\AppData\Local\PS4Upload\PS4Upload.exe");
        assert!(matches!(
            plan_for(
                "windows",
                Path::new("/d/PS4Upload-7.6.0-win-x64-setup.exe"),
                win_exe,
                None,
                NO
            ),
            Some(Plan::WindowsSetup { .. })
        ));
        assert!(matches!(
            plan_for(
                "windows",
                Path::new("/d/PS4Upload-7.6.0-win-x64.zip"),
                win_exe,
                None,
                YES
            ),
            Some(Plan::WindowsZip { .. })
        ));
        assert_eq!(
            plan_for(
                "windows",
                Path::new("/d/PS4Upload-7.6.0-win-x64.zip"),
                win_exe,
                None,
                NO
            ),
            None
        );
        let linux_exe = Path::new("/tmp/.mount_PS4UpXY/usr/bin/ps4upload");
        assert!(matches!(
            plan_for(
                "linux",
                Path::new("/d/PS4Upload-7.6.0-linux-x64.zip"),
                linux_exe,
                Some(Path::new("/home/me/Apps/PS4Upload.AppImage")),
                YES
            ),
            Some(Plan::LinuxAppImage { .. })
        ));
        // A packaged install (no $APPIMAGE) or a package download: by hand.
        assert_eq!(
            plan_for(
                "linux",
                Path::new("/d/x-linux-x64.zip"),
                linux_exe,
                None,
                YES
            ),
            None
        );
        assert_eq!(
            plan_for(
                "linux",
                Path::new("/d/x-linux-x64.rpm"),
                linux_exe,
                None,
                YES
            ),
            None
        );
        assert_eq!(
            plan_for(
                "android",
                Path::new("/d/x-android.apk"),
                linux_exe,
                None,
                YES
            ),
            None
        );
    }

    const LOG: &str = "/Users/o'neil/Library/Application Support/PS4Upload/updates/update.log";

    #[test]
    fn scripts_quote_paths_and_always_restart_the_app() {
        let log = Path::new(LOG);
        let plan = Plan::MacDmg {
            dmg: "/Users/o'neil/Downloads/PS4Upload.dmg".into(),
            bundle: "/Applications/PS4Upload.app".into(),
        };
        let s = script_for(&plan, 42, true, log).unwrap();
        assert!(s.contains("pid=42"));
        // An app that hangs on the way out is ended, not waited on forever.
        assert!(s.contains(r#"kill -9 "$pid""#));
        assert!(s.contains(r"dmg='/Users/o'\''neil/Downloads/PS4Upload.dmg'"));
        assert!(s.contains(
            r"log='/Users/o'\''neil/Library/Application Support/PS4Upload/updates/update.log'"
        ));
        assert!(s.trim_end().ends_with(r#"open "$app""#));

        let plan = Plan::LinuxAppImage {
            zip: "/d/x.zip".into(),
            appimage: "/home/me/PS4Upload.AppImage".into(),
        };
        assert!(script_for(&plan, 9, true, log)
            .unwrap()
            .trim_end()
            .ends_with("nohup \"$target\" >/dev/null 2>&1 &\nfi"));

        // Neither Windows plan runs a script (no PowerShell at all).
        let setup = Plan::WindowsSetup {
            installer: r"C:\d\setup.exe".into(),
            exe: r"C:\Apps\PS4Upload.exe".into(),
        };
        let zip = Plan::WindowsZip {
            zip: r"C:\d\PS4Upload-10.5.1-win-x64.zip".into(),
            exe: r"C:\Apps\PS4Upload.exe".into(),
        };
        for relaunch in [true, false] {
            assert_eq!(script_for(&setup, 7, relaunch, log), None);
            assert_eq!(script_for(&zip, 7, relaunch, log), None);
        }
        assert_eq!(WINDOWS_SETUP_ARGS, ["/P", "/R", "/UPDATE"]);
    }

    #[test]
    fn every_failure_a_script_can_see_is_logged() {
        let log = Path::new("/u/updates/update.log");
        let mac = script_for(
            &Plan::MacDmg {
                dmg: "/d/x.dmg".into(),
                bundle: "/Applications/PS4Upload.app".into(),
            },
            1,
            true,
            log,
        )
        .unwrap();
        for step in [
            "say \"could not open the .dmg: ",
            "say \"the .dmg holds no app\"",
            "say \"could not move $app aside\"",
            "say \"replaced $app\"",
        ] {
            assert!(mac.contains(step), "{step}");
        }
        let img = script_for(
            &Plan::LinuxAppImage {
                zip: "/d/x.zip".into(),
                appimage: "/a/PS4Upload.AppImage".into(),
            },
            1,
            true,
            log,
        )
        .unwrap();
        for step in [
            "say \"could not unpack the zip",
            "say \"the zip holds no PS4Upload.AppImage\"",
            "say \"could not replace $target\"",
        ] {
            assert!(img.contains(step), "{step}");
        }
    }

    /// A zip like the release's (publish.yml: Compress-Archive of the app and what is beside it).
    type Entry<'a> = (&'a str, &'a [u8]);

    fn zip_of(path: &Path, files: &[Entry]) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, body) in files {
            z.start_file(
                *name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
            z.write_all(body).unwrap();
        }
        z.finish().unwrap();
    }

    const RELEASE_ZIP: [Entry; 5] = [
        ("LICENSE", b"GPL"),
        ("PS4Upload.exe", b"MZnew app"),
        ("ps4upload-engine.exe", b"MZnew engine"),
        ("ps4upload-unrar.exe", b"MZnew unrar"),
        ("ps4upload.elf", b"\x7fELFnew helper"),
    ];

    /// Every file in `dir` with its content.
    fn contents(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().is_file())
            .map(|e| {
                (
                    e.file_name().to_string_lossy().into_owned(),
                    std::fs::read(e.path()).unwrap(),
                )
            })
            .collect()
    }

    /// A portable copy in `dir`, its program renamed by the person, among files of their own.
    fn portable_copy(dir: &Path, exe: &str) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        for (name, body) in [
            (exe, &b"MZold app"[..]),
            ("ps4upload-engine.exe", b"MZold engine"),
            ("ps4upload.elf", b"\x7fELFold helper"),
            ("LICENSE", b"somebody else's"),
            ("notes.txt", b"mine"),
        ] {
            std::fs::write(dir.join(name), body).unwrap();
        }
        dir.join(exe)
    }

    fn scratch(name: &str) -> PathBuf {
        let d = crate::test_tmp::temp_path(format!("ps4upload-swap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_windows_zip_is_swapped_in_by_the_app_itself_and_can_be_undone() {
        let d = scratch("ok");
        // A user folder with a space and a non-ASCII letter (no script, so no quoting at all),
        // and a renamed program.
        let app_dir = d.join("José Apps");
        let exe = portable_copy(&app_dir, "PS4 tool.exe");
        let before = contents(&app_dir);
        let zip = d.join("PS4Upload-10.5.1-win-x64.zip");
        zip_of(&zip, &RELEASE_ZIP);
        let lines = std::cell::RefCell::new(Vec::new());
        let say = |l: &str| lines.borrow_mut().push(l.to_string());
        let swap = swap_in_zip(&zip, &exe, 4242, &say).unwrap();
        let after = contents(&app_dir);
        // Every program is the new version's: an old engine or helper beside a new app would
        // not match it.
        for (name, body) in [
            ("PS4 tool.exe", &b"MZnew app"[..]),
            ("ps4upload-engine.exe", b"MZnew engine"),
            ("ps4upload-unrar.exe", b"MZnew unrar"),
            ("ps4upload.elf", b"\x7fELFnew helper"),
            ("PS4 tool.exe.old-4242", b"MZold app"),
            ("ps4upload-engine.exe.old-4242", b"MZold engine"),
            ("ps4upload.elf.old-4242", b"\x7fELFold helper"),
            // Not ours: left alone.
            ("LICENSE", b"somebody else's"),
            ("notes.txt", b"mine"),
        ] {
            assert_eq!(after.get(name).map(Vec::as_slice), Some(body), "{name}");
        }
        assert_eq!(after.len(), 9, "{:?}", after.keys());
        assert!(lines.borrow().iter().any(|l| l.starts_with("replaced ")));
        // The new version could not be started: everything goes back.
        undo_swap(&swap).unwrap();
        assert_eq!(contents(&app_dir), before);
        // And after a swap that stays, the next launch removes what was moved aside.
        swap_in_zip(&zip, &exe, 4242, &say).unwrap();
        clean_swap_leftovers(&app_dir, "PS4 tool.exe");
        let left = contents(&app_dir);
        assert_eq!(left.len(), 6, "{:?}", left.keys());
        assert!(!left.keys().any(|n| n.contains(".old-")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_bad_zip_changes_nothing() {
        let d = scratch("bad");
        let app_dir = d.join("app");
        let exe = portable_copy(&app_dir, "PS4Upload.exe");
        let before = contents(&app_dir);
        let say = |_: &str| {};
        let engine: (&str, &[u8]) = ("ps4upload-engine.exe", b"MZe");
        let app: (&str, &[u8]) = ("PS4Upload.exe", b"MZa");
        let cases: [(&str, &[Entry], &str); 6] = [
            (
                "no-exe",
                &[("README.txt", b"hi"), engine],
                "holds no PS4Upload.exe",
            ),
            ("no-engine", &[app], "holds no ps4upload-engine.exe"),
            (
                "not-pe",
                &[("PS4Upload.exe", b"<html>"), engine],
                "not a Windows program",
            ),
            // The engine was staged before the app turned out bad, or after: neither stays.
            (
                "bad-engine",
                &[app, ("ps4upload-engine.exe", b"<html>")],
                "not a Windows program",
            ),
            (
                "twice",
                &[app, engine, ("PS4UPLOAD-ENGINE.EXE", b"MZe")],
                "more than one",
            ),
            (
                "elsewhere",
                &[app, ("x/ps4upload-engine.exe", b"MZe")],
                "holds no ps4upload-engine",
            ),
        ];
        for (name, files, err) in cases {
            let zip = d.join(format!("{name}.zip"));
            zip_of(&zip, files);
            let e = swap_in_zip(&zip, &exe, 1, &say).unwrap_err();
            assert!(e.contains(err), "{name}: {e}");
            assert_eq!(contents(&app_dir), before, "{name}");
        }
        // One folder down is still found.
        let nested = d.join("nested.zip");
        zip_of(
            &nested,
            &[
                ("x/PS4Upload.exe", b"MZa"),
                ("x/ps4upload-engine.exe", b"MZe"),
            ],
        );
        let swap = swap_in_zip(&nested, &exe, 1, &say).unwrap();
        undo_swap(&swap).unwrap();
        assert_eq!(contents(&app_dir), before);
        // Not a zip at all.
        let junk = d.join("junk.zip");
        std::fs::write(&junk, b"not a zip").unwrap();
        assert!(swap_in_zip(&junk, &exe, 1, &say).is_err());
        assert_eq!(contents(&app_dir), before);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file that cannot be replaced halfway through: the ones before it are put back.
    #[test]
    fn a_swap_that_stops_halfway_puts_everything_back() {
        let d = scratch("halfway");
        let exe = portable_copy(&d, "PS4Upload.exe");
        let before = contents(&d);
        let staged: Vec<(PathBuf, PathBuf)> = [
            ("ps4upload-engine.exe", true),
            ("ps4upload-unrar.exe", true),
            // Never unpacked: putting it in place fails.
            ("PS4Upload.exe", false),
        ]
        .into_iter()
        .map(|(name, there)| {
            let target = exe.with_file_name(name);
            let new = staged_path(&target, 7);
            if there {
                std::fs::write(&new, b"MZnew").unwrap();
            }
            (new, target)
        })
        .collect();
        assert!(put_in_place(&staged, 7).is_err());
        assert_eq!(contents(&d), before);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_update_disarmed_while_it_is_checked_is_not_armed() {
        let mut w = Waiting::new();
        let turn = w.clear();
        w.clear(); // a transfer started
        assert!(!w.put(turn, "0.0.9"));
        assert!(w.held.is_none());
        let turn = w.clear();
        assert!(w.put(turn, "0.0.9"));
        assert_eq!(w.held, Some("0.0.9"));
        w.clear();
        assert!(w.held.is_none());
    }

    #[test]
    fn only_our_own_swap_leftovers_are_cleaned() {
        assert!(is_swap_leftover("PS4Upload.exe.old-1234", "PS4Upload.exe"));
        assert!(is_swap_leftover("PS4Upload.exe.new-9", "PS4Upload.exe"));
        assert!(!is_swap_leftover("PS4Upload.exe", "PS4Upload.exe"));
        assert!(!is_swap_leftover("PS4Upload.exe.old-", "PS4Upload.exe"));
        assert!(!is_swap_leftover("PS4Upload.exe.old-12x", "PS4Upload.exe"));
        assert!(!is_swap_leftover("notes.old-1", "PS4Upload.exe"));
        assert!(is_swap_leftover("ps4upload-engine.exe.old-5", "My.exe"));
        assert!(is_swap_leftover("My.exe.old-5", "My.exe"));
        assert!(!is_swap_leftover("Other.exe.old-5", "My.exe"));
        let d = scratch("clean");
        for n in [
            "PS4Upload.exe",
            "PS4Upload.exe.old-77",
            "PS4Upload.exe.new-78",
            "settings.json",
        ] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        clean_swap_leftovers(&d, "PS4Upload.exe");
        let mut left: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["PS4Upload.exe", "settings.json"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn what_a_killed_update_script_left_beside_the_app_is_cleaned() {
        let app = "PS4Upload.app";
        assert_eq!(script_leftover_pid("PS4Upload.app.new.12", app), Some(12));
        assert_eq!(script_leftover_pid("PS4Upload.app.old.7", app), Some(7));
        for other in [
            "PS4Upload.app",
            "PS4Upload.app.old.",
            "PS4Upload.app.old.+7",
            "PS4Upload.app.old.7x",
            "PS4Upload.app.backup.7",
            "Other.app.old.7",
        ] {
            assert_eq!(script_leftover_pid(other, app), None, "{other}");
        }
        let d = scratch("script-left");
        for n in [
            "PS4Upload.app",
            "PS4Upload.app.old.77",
            "PS4Upload.app.new.78",
            "Other.app.old.77",
        ] {
            std::fs::create_dir_all(d.join(n).join("Contents")).unwrap();
        }
        // 78 still works: its copy stays.
        clean_script_leftovers(&d.join(app), &|pid| pid == 78);
        let mut left: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            ["Other.app.old.77", "PS4Upload.app", "PS4Upload.app.new.78"]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The Mac script ended between moving the old app aside and putting the new one in place:
    /// the old one goes back. With the app in its place, what is beside it goes.
    #[cfg(unix)]
    #[test]
    fn a_mac_script_ended_halfway_leaves_an_app_in_its_place() {
        let d = scratch("mac tidy");
        let tidy = || {
            let status = std::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(format!(
                    "app=App.app new=App.app.new.1 old=App.app.old.1 mnt= marker=installing\n{MAC_TIDY}\ntidy"
                ))
                .current_dir(&d)
                .status()
                .unwrap();
            assert!(status.success());
        };
        let names = || contents(&d).into_keys().collect::<Vec<_>>();
        for n in ["App.app.old.1", "App.app.new.1", "installing"] {
            std::fs::write(d.join(n), n).unwrap();
        }
        tidy();
        assert_eq!(names(), ["App.app"]);
        assert_eq!(
            std::fs::read_to_string(d.join("App.app")).unwrap(),
            "App.app.old.1"
        );
        std::fs::write(d.join("App.app.old.1"), b"old").unwrap();
        tidy();
        assert_eq!(names(), ["App.app"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_target_version_comes_from_the_file_name_or_the_renderer() {
        let f = Path::new("/u/updates/PS4Upload-10.5.1-win-x64.zip");
        assert_eq!(target_version(f, Some("v10.6.0")), "10.5.1");
        assert_eq!(target_version(f, None), "10.5.1");
        assert_eq!(
            target_version(Path::new("/u/x.zip"), Some(" v10.6.0 ")),
            "10.6.0"
        );
        assert_eq!(target_version(Path::new("/u/x.zip"), None), "");
    }

    #[cfg(unix)]
    #[test]
    fn a_new_version_waits_for_the_old_one_to_end() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("0.3")
            .spawn()
            .unwrap();
        let pid = child.id();
        // Reaped on another thread, or it would linger as a zombie (signal 0 still sees one).
        let reaper = std::thread::spawn(move || child.wait());
        let t = std::time::Instant::now();
        wait_for_pid(pid, std::time::Duration::from_secs(10));
        assert!(t.elapsed() >= std::time::Duration::from_millis(200));
        assert!(t.elapsed() < std::time::Duration::from_secs(5));
        reaper.join().unwrap().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_shell_scripts_parse() {
        for plan in [
            Plan::MacDmg {
                dmg: PathBuf::from("/Users/o'neil/Downloads/PS4Upload 8.dmg"),
                bundle: PathBuf::from("/Applications/PS4Upload.app"),
            },
            Plan::LinuxAppImage {
                zip: PathBuf::from("/home/o'neil/PS4Upload.zip"),
                appimage: PathBuf::from("/home/o'neil/Apps/PS4Upload.AppImage"),
            },
            Plan::LinuxPackage {
                package: PathBuf::from("/home/o'neil/Downloads/PS4Upload.deb"),
                manager: PackageManager::Apt,
                exe: PathBuf::from("/usr/bin/ps4 upload"),
            },
        ] {
            for relaunch in [true, false] {
                let Some(script) = script_for(&plan, 42, relaunch, Path::new(LOG)) else {
                    continue;
                };
                let out = std::process::Command::new("/bin/sh")
                    .arg("-n")
                    .arg("-c")
                    .arg(script)
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{plan:?}: {}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }

    #[test]
    fn a_packaged_linux_install_goes_through_pkexec() {
        let exe = Path::new("/usr/bin/ps4-upload");
        let deb = Path::new("/home/me/Downloads/PS4Upload-10.2.0-linux-x64.deb");
        let rpm = Path::new("/home/me/Downloads/PS4Upload-10.2.0-linux-x64.rpm");
        assert_eq!(
            package_plan_for(deb, exe, Some("deb"), false, true),
            Some(Plan::LinuxPackage {
                package: deb.into(),
                manager: PackageManager::Apt,
                exe: exe.into(),
            })
        );
        assert_eq!(
            package_plan_for(rpm, exe, Some("rpm"), false, true),
            Some(Plan::LinuxPackage {
                package: rpm.into(),
                manager: PackageManager::Dnf,
                exe: exe.into(),
            })
        );
        // rpm-ostree needs a reboot: the command, not the button.
        assert_eq!(package_plan_for(rpm, exe, Some("rpm"), true, true), None);
        // No pkexec: the command.
        assert_eq!(package_plan_for(deb, exe, Some("deb"), false, false), None);
        // The download must be the format that owns this copy, and a portable copy has none.
        assert_eq!(package_plan_for(rpm, exe, Some("deb"), false, true), None);
        assert_eq!(package_plan_for(deb, exe, None, false, true), None);
        assert_eq!(
            package_plan_for(
                Path::new("/d/PS4Upload-linux-x64.zip"),
                exe,
                Some("deb"),
                false,
                true
            ),
            None
        );
        let plan = package_plan_for(deb, exe, Some("deb"), false, true).unwrap();
        assert!(plan.needs_password());
        assert!(!Plan::LinuxAppImage {
            zip: "/d/x.zip".into(),
            appimage: "/a/x.AppImage".into()
        }
        .needs_password());
    }

    #[test]
    fn pkexec_gets_the_path_as_one_argument_and_the_tool_install_command_for_names() {
        // The same tools updates::install_command_for shows (sudo apt / sudo dnf install).
        let odd = Path::new("/home/o'neil/Down loads/PS4Upload $(x).deb");
        let args = pkexec_args(PackageManager::Apt, odd, "ab12");
        assert_eq!(args[0], "/bin/sh");
        assert_eq!(args[2], ROOT_INSTALL);
        assert_eq!(
            args[4..],
            [odd.as_os_str(), "ab12".as_ref(), "apt".as_ref()].map(|a| a.to_os_string())
        );
        let args = pkexec_args(PackageManager::Dnf, Path::new("/d/x.rpm"), "ab12");
        assert_eq!(args[6], "dnf");
    }

    /// The script root runs, with a stand-in for the package manager: it installs its own checked
    /// copy, and nothing when the file is not the one that was checked.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_root_install_takes_only_the_checked_package() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("ps4u-root-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let package = dir.join("it's $(a) package.deb");
        std::fs::write(&package, b"good").unwrap();
        let sha = crate::update_fetch::sha256_file(&package).unwrap();
        let tool = dir.join("tool");
        let out = dir.join("installed");
        std::fs::write(
            &tool,
            format!("#!/bin/sh\ncat \"$3\" > '{}'\n", out.display()),
        )
        .unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let run = || {
            let mut args = pkexec_args(PackageManager::Apt, &package, &sha);
            args[6] = tool.clone().into();
            std::process::Command::new(&args[0])
                .args(&args[1..])
                .output()
                .unwrap()
        };
        assert!(run().status.success());
        assert_eq!(std::fs::read(&out).unwrap(), b"good");
        std::fs::remove_file(&out).unwrap();
        std::fs::write(&package, b"swapped").unwrap();
        assert!(!run().status.success());
        assert!(!out.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pkexec_refusals_fall_back_to_the_command() {
        assert_eq!(pkexec_outcome(Some(0), ""), Ok(()));
        assert_eq!(
            pkexec_outcome(Some(126), ""),
            Err("pkexec-cancelled".to_string())
        );
        assert_eq!(
            pkexec_outcome(
                Some(127),
                "Error executing command as another user: No authentication agent found."
            ),
            Err("pkexec-unavailable".to_string())
        );
        let err = pkexec_outcome(Some(100), "E: Unable to locate package\n\n").unwrap_err();
        assert!(
            err.contains("exit 100") && err.contains("Unable to locate"),
            "{err}"
        );
        assert!(pkexec_outcome(None, "").unwrap_err().contains("signal"));
    }

    #[test]
    fn the_package_script_only_restarts_the_new_version() {
        let plan = Plan::LinuxPackage {
            package: "/d/x.deb".into(),
            manager: PackageManager::Apt,
            exe: "/opt/PS4 Upload/ps4-upload".into(),
        };
        let s = script_for(&plan, 9, true, Path::new(LOG)).unwrap();
        assert!(s.contains("pid=9"));
        assert!(s.contains("exe='/opt/PS4 Upload/ps4-upload'"));
        // pkexec already ran inside the app: no root, no package manager here.
        assert!(!s.contains("apt") && !s.contains("pkexec"));
        assert!(s.trim_end().ends_with(r#"nohup "$exe" >/dev/null 2>&1 &"#));
        assert_eq!(script_for(&plan, 9, false, Path::new(LOG)), None);
    }

    #[test]
    fn an_install_on_quit_does_not_start_the_app_again() {
        let mac = Plan::MacDmg {
            dmg: "/d/x.dmg".into(),
            bundle: "/Applications/PS4Upload.app".into(),
        };
        let s = script_for(&mac, 1, false, Path::new(LOG)).unwrap();
        assert!(s.contains("ditto"));
        assert!(!s.contains(r#"open "$app""#));
        let img = Plan::LinuxAppImage {
            zip: "/d/x.zip".into(),
            appimage: "/a/PS4Upload.AppImage".into(),
        };
        let s = script_for(&img, 1, false, Path::new(LOG)).unwrap();
        assert!(s.contains("PS4Upload.AppImage") && !s.contains("nohup"));
        assert_eq!(windows_setup_args(true), ["/P", "/R", "/UPDATE"]);
        assert_eq!(windows_setup_args(false), ["/P", "/UPDATE"]);
    }

    use crate::update_files as files;

    /// The scripts that replace the app keep the marker while they work and remove it before
    /// they start the app; the package script (nothing left to replace) has none. Unix only:
    /// these shell scripts only run on macOS and Linux, and Windows joins the paths with `\`.
    #[cfg(unix)]
    #[test]
    fn the_scripts_that_replace_the_app_mark_the_install_as_running() {
        let log = Path::new("/home/o'neil/.local/share/PS4Upload/updates/update.log");
        for plan in [
            Plan::MacDmg {
                dmg: PathBuf::from("/tmp/PS4Upload.dmg"),
                bundle: PathBuf::from("/Applications/PS4Upload.app"),
            },
            Plan::LinuxAppImage {
                zip: PathBuf::from("/tmp/PS4Upload.zip"),
                appimage: PathBuf::from("/home/me/PS4Upload.AppImage"),
            },
        ] {
            assert!(plan.replaces_the_app_after_quit());
            for relaunch in [true, false] {
                let s = script_for(&plan, 42, relaunch, log).unwrap();
                assert!(
                    s.contains(
                        "marker='/home/o'\\''neil/.local/share/PS4Upload/updates/installing'"
                    ),
                    "{s}"
                );
                let write = s.find(r#"echo "$$ $(date +%s)" > "$marker""#).unwrap();
                let trap = s.find(r#"trap 'rm -f "$marker"' EXIT"#).unwrap();
                let wait = s.find("while kill -0").unwrap();
                let done = s.rfind(r#"rm -f "$marker""#).unwrap();
                assert!(trap < write && write < wait && wait < done, "{s}");
                // A signal ends it through the same trap.
                assert!(s.contains("trap 'exit 1' HUP INT TERM"));
                if relaunch {
                    let start = s
                        .rfind("open \"$app\"")
                        .or_else(|| s.rfind("nohup"))
                        .unwrap();
                    assert!(done < start, "the marker goes before the app starts: {s}");
                }
            }
        }
        let package = Plan::LinuxPackage {
            package: PathBuf::from("/tmp/PS4Upload.deb"),
            manager: PackageManager::Apt,
            exe: PathBuf::from("/usr/bin/ps4upload"),
        };
        assert!(!package.replaces_the_app_after_quit());
        assert!(!script_for(&package, 42, true, log)
            .unwrap()
            .contains("marker"));
        for windows in [
            Plan::WindowsSetup {
                installer: PathBuf::from("C:\\u\\setup.exe"),
                exe: PathBuf::from("C:\\a\\PS4Upload.exe"),
            },
            Plan::WindowsZip {
                zip: PathBuf::from("C:\\u\\a.zip"),
                exe: PathBuf::from("C:\\a\\PS4Upload.exe"),
            },
        ] {
            assert!(!windows.replaces_the_app_after_quit());
        }
    }

    #[test]
    fn the_app_starts_again_only_into_a_program_that_changed() {
        use AfterInstall::*;
        // The installer finished and the program on disk is new: start it.
        assert_eq!(after_install(WaitEnd::Finished, true), Relaunch);
        // It finished and nothing changed: it failed, say what the log says.
        assert_eq!(after_install(WaitEnd::Finished, false), Report);
        // Its process is gone: the same two cases (the Windows setup always ends this way).
        assert_eq!(after_install(WaitEnd::Stale, true), Relaunch);
        assert_eq!(after_install(WaitEnd::Stale, false), Report);
        // Still working after the limit: no restart under it, and no "failed".
        assert_eq!(after_install(WaitEnd::TimedOut, true), KeepRunning);
        assert_eq!(after_install(WaitEnd::TimedOut, false), KeepRunning);
        assert_eq!(
            serde_json::to_string(&KeepRunning).unwrap(),
            "\"keep-running\""
        );
        assert_eq!(serde_json::to_string(&Relaunch).unwrap(), "\"relaunch\"");
        assert_eq!(serde_json::to_string(&Report).unwrap(), "\"report\"");
    }

    #[test]
    fn a_replaced_program_file_is_seen_and_a_missing_one_is_not_started() {
        let dir = scratch("stamp");
        let exe = dir.join("PS4Upload");
        std::fs::write(&exe, b"old version").unwrap();
        let before = program_stamp(&exe);
        assert!(before.is_some());
        assert!(!program_changed(
            before.as_ref(),
            program_stamp(&exe).as_ref()
        ));
        // Replaced the way every installer does it: a new file renamed into place.
        let new = dir.join("PS4Upload.new");
        std::fs::write(&new, b"new version!").unwrap();
        std::fs::rename(&new, &exe).unwrap();
        assert!(program_changed(
            before.as_ref(),
            program_stamp(&exe).as_ref()
        ));
        // Halfway through a swap there is no program: nothing to start.
        std::fs::remove_file(&exe).unwrap();
        assert_eq!(program_stamp(&exe), None);
        assert!(!program_changed(before.as_ref(), None));
        assert!(!program_changed(None, before.as_ref()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Same size, same second: on Unix the inode still tells a replaced file.
    #[cfg(unix)]
    #[test]
    fn a_replacement_of_the_same_size_is_still_seen() {
        let dir = scratch("stamp-same");
        let exe = dir.join("PS4Upload");
        std::fs::write(&exe, b"version A").unwrap();
        let before = program_stamp(&exe);
        let new = dir.join("PS4Upload.new");
        std::fs::write(&new, b"version B").unwrap();
        std::fs::rename(&new, &exe).unwrap();
        assert!(program_changed(
            before.as_ref(),
            program_stamp(&exe).as_ref()
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_platform_starts_the_app_again_its_own_way() {
        let mac = Path::new("/Applications/PS4Upload.app/Contents/MacOS/PS4Upload");
        assert_eq!(
            restart_for("macos", mac, None),
            Restart::MacBundle(PathBuf::from("/Applications/PS4Upload.app"))
        );
        // A bare binary (a dev build): itself.
        let bare = Path::new("/Users/me/target/debug/ps4upload");
        assert_eq!(restart_for("macos", bare, None), Restart::Exe(bare.into()));
        let mount = Path::new("/tmp/.mount_PS4abc/usr/bin/ps4upload");
        let appimage = Path::new("/home/me/Apps/PS4Upload.AppImage");
        assert_eq!(
            restart_for("linux", mount, Some(appimage)),
            Restart::AppImage(appimage.into())
        );
        assert_eq!(
            restart_for("linux", Path::new("/usr/bin/ps4upload"), None),
            Restart::Exe(PathBuf::from("/usr/bin/ps4upload"))
        );
        let win = Path::new("C:\\Program Files\\PS4Upload\\PS4Upload.exe");
        assert_eq!(restart_for("windows", win, None), Restart::Exe(win.into()));
        // $APPIMAGE set by something else on another system changes nothing there.
        assert_eq!(
            restart_for("macos", mac, Some(appimage)),
            Restart::MacBundle(PathBuf::from("/Applications/PS4Upload.app"))
        );
    }

    #[test]
    fn the_restart_scripts_wait_for_this_app_and_start_the_right_thing() {
        let log = Path::new("update.log");
        let mac = restart_script(
            &Restart::MacBundle(PathBuf::from("/Applications/PS4 Upload.app")),
            77,
            log,
        );
        assert!(mac.contains("pid=77") && mac.contains("target='/Applications/PS4 Upload.app'"));
        assert!(mac.find("while kill -0").unwrap() < mac.find("open \"$target\"").unwrap());
        let appimage = restart_script(
            &Restart::AppImage(PathBuf::from("/home/me/PS4Upload.AppImage")),
            77,
            log,
        );
        assert!(
            appimage.contains(r#"nohup "$launcher""#) && appimage.contains(r#"nohup "$target""#)
        );
        let exe = restart_script(&Restart::Exe(PathBuf::from("/usr/bin/ps4upload")), 77, log);
        assert!(exe.contains(r#"nohup "$target" >/dev/null 2>&1 &"#));
        // None of them is an install: no marker.
        for s in [&mac, &appimage, &exe] {
            assert!(!s.contains("marker"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_restart_scripts_parse() {
        for r in [
            Restart::MacBundle(PathBuf::from("/Users/o'neil/PS4Upload.app")),
            Restart::AppImage(PathBuf::from("/home/o'neil/PS4Upload.AppImage")),
            Restart::Exe(PathBuf::from("/usr/bin/ps4 upload")),
        ] {
            let out = std::process::Command::new("/bin/sh")
                .arg("-n")
                .arg("-c")
                .arg(restart_script(&r, 42, Path::new("update.log")))
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{r:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    #[test]
    fn waiting_for_the_installer_ends_when_it_does_or_at_the_limit() {
        use std::time::Duration;
        let dir = scratch("wait");
        let poll = Duration::from_millis(20);
        // No marker: nothing to wait for.
        assert_eq!(
            wait_for_installer(&dir, Duration::from_secs(5), poll, &|_| true),
            WaitEnd::Finished
        );
        let mark = || {
            files::write_marker(
                &dir,
                files::Marker {
                    pid: 4242,
                    started: files::now_secs(),
                },
            )
        };
        // The installer removes its marker while we wait.
        mark();
        let d = dir.clone();
        let remover = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            files::remove_marker(&d);
        });
        let t = std::time::Instant::now();
        assert_eq!(
            wait_for_installer(&dir, Duration::from_secs(10), poll, &|_| true),
            WaitEnd::Finished
        );
        assert!(t.elapsed() >= Duration::from_millis(100) && t.elapsed() < Duration::from_secs(5));
        remover.join().unwrap();
        // Its process is gone: stale at once, and the marker is left to be explained.
        mark();
        assert_eq!(
            wait_for_installer(&dir, Duration::from_secs(10), poll, &|_| false),
            WaitEnd::Stale
        );
        assert!(files::marker_path(&dir).is_file());
        // Still working at the limit: bounded.
        let t = std::time::Instant::now();
        assert_eq!(
            wait_for_installer(&dir, Duration::from_millis(120), poll, &|_| true),
            WaitEnd::TimedOut
        );
        assert!(t.elapsed() < Duration::from_secs(3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn this_process_is_alive_and_an_ended_one_is_not() {
        assert!(pid_alive(std::process::id()));
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("0")
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert!(!pid_alive(pid));
        assert!(!pid_alive(0));
    }

    /// Runs a real install script against a download that is not one, with a stand-in for the
    /// quitting app: while it waits for that app the marker names the script and reads as
    /// live; when it ends the marker is gone and the log holds the reason.
    #[cfg(unix)]
    fn run_script_and_watch_its_marker(name: &str, plan: &Plan, reason: &str) {
        use std::time::{Duration, Instant};
        let dir = scratch(name);
        let log = files::log_path(&dir);
        let mut old_app = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let script = script_for(plan, old_app.id(), false, &log).unwrap();
        let path = dir.join("update.sh");
        std::fs::write(&path, script).unwrap();
        let mut sh = std::process::Command::new("/bin/sh")
            .arg(&path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        let marker = loop {
            if let Some(m) = files::read_marker(&dir) {
                break m;
            }
            assert!(Instant::now() < until, "the script wrote no marker");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(marker.pid, sh.id(), "the marker names the script itself");
        assert!(marker.started.abs_diff(files::now_secs()) < 60);
        assert_eq!(
            files::marker_state_in(&dir, files::now_secs(), &pid_alive),
            files::MarkerState::Live(marker)
        );
        // A launch now is told to wait, not that the update failed.
        let record = files::InstallRecord {
            from: "10.4.1".into(),
            to: "10.5.1".into(),
            file: dir.join("PS4Upload-10.5.1-mac-arm64.dmg"),
            error: None,
            reported: false,
        };
        files::write_record(&dir, &record).unwrap();
        let during =
            files::settle_unless_installing(&dir, "10.4.1", files::now_secs(), &pid_alive).unwrap();
        assert!(during.pending && !during.new);
        // The old app quits; the script goes on, fails on the bad download and ends.
        old_app.kill().unwrap();
        old_app.wait().unwrap();
        assert_eq!(
            wait_for_installer(
                &dir,
                Duration::from_secs(60),
                Duration::from_millis(50),
                &pid_alive
            ),
            WaitEnd::Finished
        );
        sh.wait().unwrap();
        assert!(!files::marker_path(&dir).exists());
        let after =
            files::settle_unless_installing(&dir, "10.4.1", files::now_secs(), &pid_alive).unwrap();
        assert!(!after.pending && !after.installed && after.new);
        assert!(after.message.starts_with(reason), "{}", after.message);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_script_keeps_its_marker_while_it_runs() {
        let dir = scratch("mac-script-in");
        let dmg = dir.join("not-a-disk-image.dmg");
        std::fs::write(&dmg, b"not a disk image").unwrap();
        run_script_and_watch_its_marker(
            "mac-script",
            &Plan::MacDmg {
                dmg,
                bundle: dir.join("PS4Upload.app"),
            },
            "could not open the .dmg",
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_appimage_script_keeps_its_marker_while_it_runs() {
        let dir = scratch("appimage-script-in");
        let zip = dir.join("not-a-zip.zip");
        std::fs::write(&zip, b"not a zip").unwrap();
        run_script_and_watch_its_marker(
            "appimage-script",
            &Plan::LinuxAppImage {
                zip,
                appimage: dir.join("PS4Upload.AppImage"),
            },
            "could not unpack the zip",
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Runs `plan`'s script to its end, without starting anything, for an app that has quit.
    #[cfg(unix)]
    fn run_script(plan: &Plan, log: &Path) {
        let mut gone = std::process::Command::new("true").spawn().unwrap();
        gone.wait().unwrap();
        let script = script_for(plan, gone.id(), false, log).unwrap();
        let status = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .status()
            .unwrap();
        assert!(status.success());
    }

    /// The whole Mac install, with a made-up app: the app in the disk image takes the place of
    /// the old one, engine included, and nothing of either is left over.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_script_replaces_the_app_with_the_one_in_a_real_disk_image() {
        let dir = scratch("real dmg");
        let app = |root: &Path, version: &str| {
            let bin = root.join("PS4Upload.app/Contents/MacOS");
            std::fs::create_dir_all(&bin).unwrap();
            for program in ["ps4upload-desktop", "ps4upload-engine"] {
                std::fs::write(bin.join(program), format!("{program} {version}")).unwrap();
            }
            bin
        };
        app(&dir.join("image"), "new");
        let installed = app(&dir.join("Applications"), "old");
        std::fs::write(installed.join("only-in-the-old-one"), b"x").unwrap();
        let dmg = dir.join("PS4Upload-0.0.9-mac-arm64.dmg");
        let made = std::process::Command::new("hdiutil")
            .args(["create", "-quiet", "-format", "UDZO", "-srcfolder"])
            .arg(dir.join("image"))
            .arg(&dmg)
            .status()
            .unwrap();
        assert!(made.success(), "could not make a disk image");
        let log = files::log_path(&dir);
        let bundle = dir.join("Applications/PS4Upload.app");
        run_script(&Plan::MacDmg { dmg, bundle }, &log);
        let said = std::fs::read_to_string(&log).unwrap();
        assert!(said.contains("replaced "), "{said}");
        for program in ["ps4upload-desktop", "ps4upload-engine"] {
            assert_eq!(
                std::fs::read_to_string(installed.join(program)).unwrap(),
                format!("{program} new")
            );
        }
        assert!(!installed.join("only-in-the-old-one").exists());
        let left = std::fs::read_dir(dir.join("Applications")).unwrap().count();
        assert_eq!(left, 1, "nothing but the app");
        assert!(!files::marker_path(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The whole AppImage install: a release zip's AppImage and launcher take the place of the
    /// old ones, under the name the person gave the AppImage.
    #[cfg(unix)]
    #[test]
    fn the_appimage_script_replaces_the_appimage_and_its_launcher() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("real appimage");
        let apps = dir.join("My Apps");
        std::fs::create_dir_all(&apps).unwrap();
        let appimage = apps.join("ps4.AppImage");
        std::fs::write(&appimage, b"old").unwrap();
        std::fs::write(apps.join("PS4Upload.sh"), b"old launcher").unwrap();
        let zip = dir.join("PS4Upload-0.0.9-linux-x64.zip");
        zip_of(
            &zip,
            &[
                ("PS4Upload.AppImage", b"new"),
                ("PS4Upload.sh", b"new launcher"),
                ("LICENSE", b"GPL"),
            ],
        );
        let log = files::log_path(&dir);
        let plan = Plan::LinuxAppImage {
            zip,
            appimage: appimage.clone(),
        };
        run_script(&plan, &log);
        let said = std::fs::read_to_string(&log).unwrap();
        assert!(said.contains("replaced "), "{said}");
        assert_eq!(std::fs::read(&appimage).unwrap(), b"new");
        assert_eq!(
            std::fs::read(apps.join("PS4Upload.sh")).unwrap(),
            b"new launcher"
        );
        for file in [&appimage, &apps.join("PS4Upload.sh")] {
            let mode = std::fs::metadata(file).unwrap().permissions().mode();
            assert_eq!(mode & 0o100, 0o100, "{} starts", file.display());
        }
        assert_eq!(contents(&apps).len(), 2, "nothing else left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A script ended by a signal still removes its marker (the EXIT trap).
    #[cfg(unix)]
    #[test]
    fn a_script_that_is_ended_early_removes_its_marker() {
        use std::time::{Duration, Instant};
        let dir = scratch("script-term");
        let log = files::log_path(&dir);
        let mut old_app = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let plan = Plan::LinuxAppImage {
            zip: dir.join("a.zip"),
            appimage: dir.join("PS4Upload.AppImage"),
        };
        let path = dir.join("update.sh");
        std::fs::write(&path, script_for(&plan, old_app.id(), false, &log).unwrap()).unwrap();
        let mut sh = std::process::Command::new("/bin/sh")
            .arg(&path)
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        while files::read_marker(&dir).is_none() {
            assert!(Instant::now() < until, "the script wrote no marker");
            std::thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: a signal to a child this test started.
        unsafe {
            libc::kill(sh.id() as i32, libc::SIGTERM);
        }
        sh.wait().unwrap();
        assert!(!files::marker_path(&dir).exists());
        old_app.kill().unwrap();
        old_app.wait().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
