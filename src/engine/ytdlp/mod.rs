pub mod binary;
pub mod choices;
pub mod download;
pub mod probe;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Result;

pub use binary::{
    YtDlpSource, command_works, download_ytdlp_to, ensure_ytdlp, find_existing_ytdlp, find_on_path,
    managed_ytdlp_path, pakuru_bin_dir, set_executable,
};
pub use choices::{
    ChoiceKind, DownloadChoice, best_video_choice, build_choices, build_playlist_choices,
    flac_audio_choice, m4a_audio_choice, mp3_audio_choice, wav_audio_choice,
};
pub use download::{DownloadEvent, DownloadOptions, DownloadProgress, download, resolve_out_dir};
pub use probe::{
    PlaylistEntry, PlaylistInfo, ProbeMode, ProbeOutput, VideoChapter, VideoInfo, probe,
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Marker error returned when an operation is aborted via `CancellationToken`.
#[derive(Debug)]
pub struct CancelledError;

impl std::fmt::Display for CancelledError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Download cancelled.")
    }
}

impl std::error::Error for CancelledError {}

pub fn is_cancelled(err: &anyhow::Error) -> bool {
    err.downcast_ref::<CancelledError>().is_some()
}

/// Default output directory (`~/Downloads`).
pub fn default_out_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Downloads")
}

/// RAII wrapper for temporary `-J` output passed to `--load-info-json`.
#[derive(Debug)]
pub struct TempInfoJson {
    path: PathBuf,
}

impl TempInfoJson {
    pub fn write_new(raw_json: &str) -> Result<Self> {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("pakuru-info-{}-{n}.json", std::process::id()));
        std::fs::write(&path, raw_json)?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempInfoJson {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_info_json_removes_file_on_drop() {
        let temp_json = TempInfoJson::write_new("{\"title\":\"test\"}").unwrap();
        let json_path = temp_json.path().to_path_buf();
        assert!(json_path.exists());
        drop(temp_json);
        assert!(!json_path.exists());
    }

    #[test]
    fn resolves_default_downloads_dir() {
        let out = default_out_dir();
        assert!(out.ends_with("Downloads"));
        assert!(
            !anyhow::anyhow!("other")
                .downcast_ref::<CancelledError>()
                .is_some()
        );
        assert!(is_cancelled(&anyhow::Error::new(CancelledError)));
    }
}
