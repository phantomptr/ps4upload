//! Where PS4Upload keeps its own files (the AVA1 identity, pins, launch tokens).
//!
//! `PS4UPLOAD_DATA_DIR` when set, else the OS's app-data folder plus `PS4Upload`:
//! macOS `~/Library/Application Support/PS4Upload`, Windows `%APPDATA%\PS4Upload`, others
//! `$XDG_DATA_HOME/PS4Upload` or `~/.local/share/PS4Upload`. Blank values count as unset. With
//! none of them there is no data folder (`None`) and nothing is written to the current directory.

use std::path::PathBuf;

/// Overrides the data folder.
pub const DATA_DIR_ENV: &str = "PS4UPLOAD_DATA_DIR";
/// The folder's name inside the OS's app-data folder.
pub const DIR_NAME: &str = "PS4Upload";

/// Which OS's rule applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Mac,
    Windows,
    Other,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(target_os = "macos") {
            Os::Mac
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Other
        }
    }
}

/// The environment values the rule reads.
#[derive(Debug, Default, Clone)]
pub struct Env<'a> {
    pub data_dir: Option<&'a str>,
    pub home: Option<&'a str>,
    pub appdata: Option<&'a str>,
    pub xdg_data_home: Option<&'a str>,
}

/// The data folder for this process's environment.
pub fn state_dir() -> Option<PathBuf> {
    let get = |k: &str| std::env::var(k).ok();
    let (d, h, a, x) = (
        get(DATA_DIR_ENV),
        get("HOME").or_else(|| get("USERPROFILE")),
        get("APPDATA"),
        get("XDG_DATA_HOME"),
    );
    state_dir_from(
        Os::current(),
        &Env {
            data_dir: d.as_deref(),
            home: h.as_deref(),
            appdata: a.as_deref(),
            xdg_data_home: x.as_deref(),
        },
    )
}

fn set(v: Option<&str>) -> Option<&str> {
    v.filter(|v| !v.trim().is_empty())
}

/// [`state_dir`] from explicit values.
pub fn state_dir_from(os: Os, env: &Env<'_>) -> Option<PathBuf> {
    if let Some(d) = set(env.data_dir) {
        return Some(PathBuf::from(d));
    }
    let base = match os {
        Os::Mac => set(env.home).map(|h| PathBuf::from(h).join("Library/Application Support")),
        Os::Windows => set(env.appdata)
            .map(PathBuf::from)
            .or_else(|| set(env.home).map(|h| PathBuf::from(h).join("AppData/Roaming"))),
        Os::Other => set(env.xdg_data_home)
            .map(PathBuf::from)
            .or_else(|| set(env.home).map(|h| PathBuf::from(h).join(".local/share"))),
    }?;
    Some(base.join(DIR_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(d: Option<&'a str>, h: Option<&'a str>) -> Env<'a> {
        Env {
            data_dir: d,
            home: h,
            ..Env::default()
        }
    }

    #[test]
    fn the_override_wins() {
        for os in [Os::Mac, Os::Windows, Os::Other] {
            assert_eq!(
                state_dir_from(os, &env(Some("/data"), Some("/home/u"))),
                Some(PathBuf::from("/data"))
            );
        }
    }

    #[test]
    fn os_app_data_folders() {
        assert_eq!(
            state_dir_from(Os::Mac, &env(None, Some("/Users/u"))),
            Some(PathBuf::from(
                "/Users/u/Library/Application Support/PS4Upload"
            ))
        );
        assert_eq!(
            state_dir_from(Os::Other, &env(Some("  "), Some("/home/u"))),
            Some(PathBuf::from("/home/u/.local/share/PS4Upload"))
        );
        let xdg = Env {
            xdg_data_home: Some("/xdg"),
            home: Some("/home/u"),
            ..Env::default()
        };
        assert_eq!(
            state_dir_from(Os::Other, &xdg),
            Some(PathBuf::from("/xdg/PS4Upload"))
        );
        let win = Env {
            appdata: Some(r"C:\Users\u\AppData\Roaming"),
            ..Env::default()
        };
        assert_eq!(
            state_dir_from(Os::Windows, &win),
            Some(PathBuf::from(r"C:\Users\u\AppData\Roaming").join("PS4Upload"))
        );
    }

    #[test]
    fn nothing_set_is_no_folder() {
        assert_eq!(state_dir_from(Os::Mac, &Env::default()), None);
        assert_eq!(state_dir_from(Os::Other, &Env::default()), None);
    }
}
