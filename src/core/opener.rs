use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Result, anyhow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevealTarget<'a> {
    SingleFile(&'a Path),
    Directory(&'a Path),
}

pub fn resolve_reveal_target<'a>(paths: &'a [PathBuf], fallback_dir: &'a Path) -> RevealTarget<'a> {
    if paths.len() == 1 {
        RevealTarget::SingleFile(&paths[0])
    } else {
        RevealTarget::Directory(fallback_dir)
    }
}

/// Opens the output folder (or reveals the single downloaded file in the OS file manager).
pub fn open_folder_or_reveal(paths: &[PathBuf], fallback_dir: &Path) -> Result<()> {
    match resolve_reveal_target(paths, fallback_dir) {
        RevealTarget::SingleFile(file) => spawn_reveal_file(file, fallback_dir),
        RevealTarget::Directory(dir) => spawn_open_path(dir),
    }
}

/// Opens a downloaded media file with the system default application.
pub fn open_file(path: &Path) -> Result<()> {
    spawn_open_path(path)
}

fn spawn_reveal_file(file: &Path, fallback_dir: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let _ = fallback_dir;
        spawn_detached("open", &[std::ffi::OsStr::new("-R"), file.as_os_str()])
    }
    #[cfg(target_os = "windows")]
    {
        let _ = fallback_dir;
        let arg = format!("/select,{}", file.display());
        spawn_detached("explorer", &[std::ffi::OsStr::new(&arg)])
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let dir = file.parent().unwrap_or(fallback_dir);
        spawn_open_path(dir)
    }
}

fn spawn_open_path(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        spawn_detached("open", &[path.as_os_str()])
    }
    #[cfg(target_os = "windows")]
    {
        spawn_detached(
            "cmd",
            &[
                std::ffi::OsStr::new("/C"),
                std::ffi::OsStr::new("start"),
                std::ffi::OsStr::new(""),
                path.as_os_str(),
            ],
        )
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        spawn_detached("xdg-open", &[path.as_os_str()])
    }
}

fn spawn_detached(program: &str, args: &[&std::ffi::OsStr]) -> Result<()> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|err| anyhow!("Could not launch {program}: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_reveal_target_for_single_vs_multiple_files() {
        let dir = Path::new("/tmp/downloads");
        let one = vec![PathBuf::from("/tmp/downloads/clip.mp4")];
        assert_eq!(
            resolve_reveal_target(&one, dir),
            RevealTarget::SingleFile(Path::new("/tmp/downloads/clip.mp4"))
        );

        let many = vec![
            PathBuf::from("/tmp/downloads/a.mp4"),
            PathBuf::from("/tmp/downloads/b.mp4"),
        ];
        assert_eq!(
            resolve_reveal_target(&many, dir),
            RevealTarget::Directory(dir)
        );
        assert_eq!(
            resolve_reveal_target(&[], dir),
            RevealTarget::Directory(dir)
        );
    }
}
