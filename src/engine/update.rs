use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::core::history::{load_state, save_state, should_check_ytdlp_update};
use crate::engine::ytdlp::{
    YtDlpSource, download_ytdlp_to, find_existing_ytdlp, managed_ytdlp_path,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateOutcome {
    SystemManaged {
        path: PathBuf,
        version: Option<String>,
    },
    Updated {
        path: PathBuf,
        before: Option<String>,
        after: Option<String>,
        summary: String,
    },
    InstalledFresh {
        path: PathBuf,
        version: Option<String>,
    },
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub async fn ytdlp_version(binary: &Path) -> Option<String> {
    let mut cmd = Command::new(binary);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(10), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

async fn run_self_update(binary: &Path) -> Result<String> {
    let mut cmd = Command::new(binary);
    cmd.arg("-U")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(120), cmd.output()).await??;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if output.status.success() {
        Ok(if stdout.is_empty() { stderr } else { stdout })
    } else {
        Err(anyhow::anyhow!(
            "{}",
            if stderr.is_empty() { stdout } else { stderr }
        ))
    }
}

/// Runs explicit `pakuru --update`. Never modifies system-managed `yt-dlp` on `PATH`.
pub async fn run_update_command(cancel: &CancellationToken) -> Result<UpdateOutcome> {
    if let Some(YtDlpSource::System(path)) = find_existing_ytdlp().await {
        let version = ytdlp_version(&path).await;
        return Ok(UpdateOutcome::SystemManaged { path, version });
    }

    let local = managed_ytdlp_path()?;
    if local.is_file() {
        let before = ytdlp_version(&local).await;
        let summary = match run_self_update(&local).await {
            Ok(msg) => msg,
            Err(_) => {
                download_ytdlp_to(&local, cancel).await?;
                "Downloaded latest standalone yt-dlp binary.".to_string()
            }
        };
        let after = ytdlp_version(&local).await;
        record_update_check();
        return Ok(UpdateOutcome::Updated {
            path: local,
            before,
            after,
            summary,
        });
    }

    download_ytdlp_to(&local, cancel).await?;
    let version = ytdlp_version(&local).await;
    record_update_check();
    Ok(UpdateOutcome::InstalledFresh {
        path: local,
        version,
    })
}

fn record_update_check() {
    let mut state = load_state();
    state.last_ytdlp_update_check_unix = now_unix();
    save_state(&state);
}

/// Spawns a silent background `yt-dlp -U` check at most once every 7 days,
/// and ONLY when using the pakuru-managed binary in `~/.pakuru/bin`.
pub fn maybe_spawn_background_update() {
    tokio::spawn(async {
        let Some(YtDlpSource::Managed(path)) = find_existing_ytdlp().await else {
            return;
        };
        let state = load_state();
        let now = now_unix();
        if !should_check_ytdlp_update(now, state.last_ytdlp_update_check_unix) {
            return;
        }
        record_update_check();
        let _ = run_self_update(&path).await;
    });
}
