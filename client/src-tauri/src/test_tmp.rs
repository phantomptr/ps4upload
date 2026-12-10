//! Scratch paths for tests. Nothing is created; each test removes what it made.

/// `<temp>/<name>`.
pub fn temp_path(name: impl AsRef<std::path::Path>) -> std::path::PathBuf {
    std::env::temp_dir().join(name)
}
