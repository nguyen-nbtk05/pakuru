use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use super::CancelledError;

const DEFAULT_YTDLP_RELEASE_BASE: &str =
    "https://github.com/yt-dlp/yt-dlp/releases/latest/download";

/// Origin of the resolved `yt-dlp` binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YtDlpSource {
    System(PathBuf),
    Managed(PathBuf),
}

impl YtDlpSource {
    pub fn path(&self) -> &Path {
        match self {
            Self::System(p) | Self::Managed(p) => p,
        }
    }
}

/// Directory storing pakuru-managed standalone binaries (`~/.pakuru/bin`).
pub fn pakuru_bin_dir() -> Result<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| anyhow!("Could not determine home directory."))?;
    Ok(home.join(".pakuru").join("bin"))
}

pub fn managed_ytdlp_path() -> Result<PathBuf> {
    let name = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };
    Ok(pakuru_bin_dir()?.join(name))
}

pub fn ytdlp_asset_name() -> &'static str {
    ytdlp_asset_name_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub fn ytdlp_asset_name_for(os: &str, arch: &str) -> &'static str {
    match (os, arch) {
        ("windows", _) => "yt-dlp.exe",
        ("macos", _) => "yt-dlp_macos",
        (_, "aarch64") => "yt-dlp_linux_aarch64",
        _ => "yt-dlp_linux",
    }
}

pub fn find_on_path(binary: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                let with_ext = dir.join(format!("{binary}.{ext}"));
                if with_ext.is_file() {
                    return Some(with_ext);
                }
            }
        }
    }
    None
}

pub async fn command_works(cmd: &Path, args: &[&str]) -> bool {
    let mut command = Command::new(cmd);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);

    let Ok(Ok(status)) = tokio::time::timeout(Duration::from_secs(10), command.status()).await
    else {
        return false;
    };
    status.success()
}

pub async fn find_existing_ytdlp() -> Option<YtDlpSource> {
    if command_works(Path::new("yt-dlp"), &["--version"]).await {
        let resolved = find_on_path("yt-dlp").unwrap_or_else(|| PathBuf::from("yt-dlp"));
        return Some(YtDlpSource::System(resolved));
    }

    if let Ok(local) = managed_ytdlp_path()
        && local.is_file()
        && command_works(&local, &["--version"]).await
    {
        return Some(YtDlpSource::Managed(local));
    }

    None
}

/// Resolves a usable `yt-dlp` binary: system PATH first, then `~/.pakuru/bin`, else downloads it.
pub async fn ensure_ytdlp<F>(mut on_status: F, cancel: &CancellationToken) -> Result<YtDlpSource>
where
    F: FnMut(&str),
{
    if let Some(found) = find_existing_ytdlp().await {
        return Ok(found);
    }

    on_status("First run: Fetching yt-dlp…");
    let local = managed_ytdlp_path()?;
    download_ytdlp_to(&local, cancel).await?;
    Ok(YtDlpSource::Managed(local))
}

/// Downloads the standalone `yt-dlp` binary directly into `dest`.
pub async fn download_ytdlp_to(dest: &Path, cancel: &CancellationToken) -> Result<()> {
    let base = std::env::var("PAKURU_YTDLP_RELEASE_BASE")
        .unwrap_or_else(|_| DEFAULT_YTDLP_RELEASE_BASE.to_string());
    let url = format!("{}/{}", base.trim_end_matches('/'), ytdlp_asset_name());
    download_executable(&url, dest, cancel)
        .await
        .with_context(|| "Check your connection and try again.")
}

pub async fn download_executable(url: &str, dest: &Path, cancel: &CancellationToken) -> Result<()> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let client = reqwest::Client::builder().user_agent("pakuru").build()?;
    let response = tokio::select! {
        _ = cancel.cancelled() => return Err(CancelledError.into()),
        res = client.get(url).send() => res?,
    };
    if !response.status().is_success() {
        return Err(anyhow!(
            "Could not download binary (HTTP {}).",
            response.status().as_u16()
        ));
    }

    let tmp = dest.with_extension("download");
    let write_res: Result<()> = async {
        let mut file = tokio::fs::File::create(&tmp).await?;
        let mut stream = response.bytes_stream();
        loop {
            tokio::select! {
                _ = cancel.cancelled() => return Err(CancelledError.into()),
                chunk = stream.next() => match chunk {
                    Some(Ok(bytes)) => file.write_all(&bytes).await?,
                    Some(Err(err)) => return Err(err.into()),
                    None => break,
                }
            }
        }
        file.flush().await?;
        Ok(())
    }
    .await;

    if let Err(err) = write_res {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(err);
    }

    set_executable(&tmp)?;
    tokio::fs::rename(&tmp, dest).await?;
    Ok(())
}

pub fn set_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_platform_asset_names() {
        assert_eq!(ytdlp_asset_name_for("windows", "x86_64"), "yt-dlp.exe");
        assert_eq!(ytdlp_asset_name_for("macos", "aarch64"), "yt-dlp_macos");
        assert_eq!(
            ytdlp_asset_name_for("linux", "aarch64"),
            "yt-dlp_linux_aarch64"
        );
        assert_eq!(ytdlp_asset_name_for("linux", "x86_64"), "yt-dlp_linux");
    }
}
