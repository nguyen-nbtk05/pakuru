use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use tokio_util::sync::CancellationToken;

use crate::engine::ytdlp::{CancelledError, command_works, pakuru_bin_dir, set_executable};

const DEFAULT_FFMPEG_BASE_URL: &str =
    "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1";

pub fn managed_ffmpeg_path() -> Result<PathBuf> {
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    Ok(pakuru_bin_dir()?.join(name))
}

pub fn ffmpeg_asset_name() -> Option<&'static str> {
    ffmpeg_asset_name_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub fn ffmpeg_asset_name_for(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some("ffmpeg-linux-x64.gz"),
        ("linux", "aarch64") => Some("ffmpeg-linux-arm64.gz"),
        ("macos", "x86_64") => Some("ffmpeg-darwin-x64.gz"),
        ("macos", "aarch64") => Some("ffmpeg-darwin-arm64.gz"),
        ("windows", "x86_64") => Some("ffmpeg-win32-x64.gz"),
        ("windows", "aarch64") => Some("ffmpeg-win32-arm64.gz"),
        _ => None,
    }
}

pub fn ffmpeg_download_url(asset_name: &str) -> String {
    let base = std::env::var("FFMPEG_BINARIES_URL")
        .unwrap_or_else(|_| DEFAULT_FFMPEG_BASE_URL.to_string());
    format!("{}/{asset_name}", base.trim_end_matches('/'))
}

/// Locates `ffmpeg` on PATH, in `~/.pakuru/bin`, or downloads the static `.gz` binary on demand.
/// Returns `Ok(None)` when `ffmpeg` is already on `PATH` or unavailable on an unsupported platform.
pub async fn ensure_ffmpeg<F>(
    mut on_status: F,
    cancel: &CancellationToken,
) -> Result<Option<PathBuf>>
where
    F: FnMut(&str),
{
    if command_works(Path::new("ffmpeg"), &["-version"]).await {
        return Ok(None);
    }

    let Ok(local) = managed_ffmpeg_path() else {
        return Ok(None);
    };
    if local.is_file() && command_works(&local, &["-version"]).await {
        return Ok(Some(local));
    }

    let Some(asset) = ffmpeg_asset_name() else {
        return Ok(None);
    };

    on_status("Fetching ffmpeg…");
    let url = ffmpeg_download_url(asset);
    match download_and_install_ffmpeg(&url, &local, cancel).await {
        Ok(()) if command_works(&local, &["-version"]).await => Ok(Some(local)),
        Ok(()) => Ok(None),
        Err(err) if crate::engine::ytdlp::is_cancelled(&err) => Err(err),
        Err(_) => Ok(None),
    }
}

pub async fn download_and_install_ffmpeg(
    url: &str,
    dest: &Path,
    cancel: &CancellationToken,
) -> Result<()> {
    let client = reqwest::Client::builder().user_agent("pakuru").build()?;
    let response = tokio::select! {
        _ = cancel.cancelled() => return Err(CancelledError.into()),
        res = client.get(url).send() => res?,
    };
    if !response.status().is_success() {
        return Err(anyhow!(
            "Could not download ffmpeg (HTTP {}).",
            response.status().as_u16()
        ));
    }

    let mut gz_bytes = Vec::new();
    let mut stream = response.bytes_stream();
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return Err(CancelledError.into()),
            chunk = stream.next() => match chunk {
                Some(Ok(bytes)) => gz_bytes.extend_from_slice(&bytes),
                Some(Err(err)) => return Err(err.into()),
                None => break,
            }
        }
    }

    let dest_owned = dest.to_path_buf();
    tokio::task::spawn_blocking(move || decompress_gz_to_executable(&gz_bytes, &dest_owned))
        .await??;
    Ok(())
}

pub fn decompress_gz_to_executable(gz_bytes: &[u8], dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let tmp = dest.with_extension("download");
    let result: Result<()> = (|| {
        let mut decoder = GzDecoder::new(gz_bytes);
        let mut file = std::fs::File::create(&tmp)?;
        std::io::copy(&mut decoder, &mut file)?;
        file.flush()?;
        Ok(())
    })();

    if let Err(err) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    set_executable(&tmp)?;
    std::fs::rename(&tmp, dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

    #[test]
    fn maps_ffmpeg_static_release_assets() {
        assert_eq!(
            ffmpeg_asset_name_for("linux", "x86_64"),
            Some("ffmpeg-linux-x64.gz")
        );
        assert_eq!(
            ffmpeg_asset_name_for("linux", "aarch64"),
            Some("ffmpeg-linux-arm64.gz")
        );
        assert_eq!(
            ffmpeg_asset_name_for("macos", "aarch64"),
            Some("ffmpeg-darwin-arm64.gz")
        );
        assert_eq!(
            ffmpeg_asset_name_for("windows", "x86_64"),
            Some("ffmpeg-win32-x64.gz")
        );
        assert_eq!(ffmpeg_asset_name_for("freebsd", "riscv64"), None);
    }

    #[test]
    fn decompresses_gzip_payload_into_executable_file() {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(b"#!/bin/sh\necho ffmpeg-stub\n").unwrap();
        let compressed = encoder.finish().unwrap();

        let dir = std::env::temp_dir().join(format!(
            "pakuru-ffmpeg-test-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        let dest = dir.join("ffmpeg");
        decompress_gz_to_executable(&compressed, &dest).unwrap();

        let contents = std::fs::read(&dest).unwrap();
        assert_eq!(contents, b"#!/bin/sh\necho ffmpeg-stub\n");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&dest).unwrap().permissions().mode();
            assert_ne!(mode & 0o111, 0);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
