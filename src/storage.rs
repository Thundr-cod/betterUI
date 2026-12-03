// Where betterUI keeps its files (%APPDATA%\betterUI), and saving them safely.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The folder, made once on first use: it's asked for on every log line and
/// every 300 ms by the taskbar check.
pub fn data_dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let dir = base.join("betterUI");
        let _ = fs::create_dir_all(&dir);
        dir
    })
    .clone()
}

/// Replace a file's contents in one step: write a temporary file, flush it
/// to disk, then move it over the old one, so a crash or power loss can't
/// leave the file empty.
pub fn save_file(path: &Path, contents: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(contents.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)
}
