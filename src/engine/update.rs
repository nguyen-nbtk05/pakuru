use std::ffi::OsStr;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow};
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::core::history::{
    load_state, save_pakuru_update_state, save_state, should_check_pakuru_update,
    should_check_ytdlp_update,
};
use crate::engine::ytdlp::{
    CancelledError, YtDlpSource, download_ytdlp_to, find_existing_ytdlp, managed_ytdlp_path,
    set_executable,
};

const DEFAULT_PAKURU_REPO: &str = "nguyen-nbtk05/pakuru";
pub const CURRENT_PAKURU_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_RELEASE_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
const MAX_CHECKSUMS_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PakuruUpdateOutcome {
    AlreadyLatest {
        version: String,
    },
    Updated {
        path: PathBuf,
        before: String,
        after: String,
    },
    UnsupportedPlatform {
        latest: String,
    },
}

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

pub fn pakuru_repo() -> String {
    std::env::var("PAKURU_REPO")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_PAKURU_REPO.to_string())
}

pub fn pakuru_target_triple() -> Option<&'static str> {
    pakuru_target_triple_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub fn pakuru_target_triple_for(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("linux", "x86_64") => Some("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") => Some("aarch64-unknown-linux-gnu"),
        ("macos", "x86_64") => Some("x86_64-apple-darwin"),
        ("macos", "aarch64") => Some("aarch64-apple-darwin"),
        ("windows", "x86_64") => Some("x86_64-pc-windows-msvc"),
        ("windows", "aarch64") => Some("aarch64-pc-windows-msvc"),
        _ => None,
    }
}

pub fn pakuru_archive_name(tag: &str, target: &str, is_windows: bool) -> String {
    let ext = if is_windows { "zip" } else { "tar.gz" };
    format!("pakuru-{tag}-{target}.{ext}")
}

pub fn normalize_version_tag(raw: &str) -> String {
    let stripped = raw.trim().trim_start_matches(['v', 'V']);
    format!("v{stripped}")
}

pub fn extract_tag_from_release_url(url: &str) -> Option<String> {
    let (_, tail) = url.split_once("/releases/tag/")?;
    let tag = tail
        .split(['?', '#', '/'])
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("latest"))?;
    Some(tag.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SemverParts {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

fn parse_semver(raw: &str) -> Option<SemverParts> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let without_build = trimmed.split('+').next()?;
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
        Some((c, _)) => (c, None),
        None => (without_build, None),
    };
    let mut nums = core.split('.');
    let major = nums.next()?.parse().ok()?;
    let minor = nums.next()?.parse().ok()?;
    let patch = nums.next()?.parse().ok()?;
    if nums.next().is_some() {
        return None;
    }
    Some(SemverParts {
        major,
        minor,
        patch,
        pre,
    })
}

fn compare_prerelease(lhs: Option<&str>, rhs: Option<&str>) -> std::cmp::Ordering {
    use std::cmp::Ordering;

    match (lhs, rhs) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => {
            for (pa, pb) in a.split('.').zip(b.split('.')) {
                let ord = match (pa.parse::<u64>(), pb.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => pa.cmp(pb),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            a.split('.').count().cmp(&b.split('.').count())
        }
    }
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (parse_semver(current), parse_semver(candidate)) else {
        return false;
    };
    match (cand.major, cand.minor, cand.patch).cmp(&(cur.major, cur.minor, cur.patch)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => {
            compare_prerelease(cand.pre.as_deref(), cur.pre.as_deref())
                == std::cmp::Ordering::Greater
        }
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub fn parse_sha256_for_asset(checksums: &str, filename: &str) -> Option<String> {
    for line in checksums.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(name_raw) = parts.next() else {
            continue;
        };
        let name = name_raw.trim_start_matches('*').trim_start_matches("./");
        if name == filename && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn verify_archive_sha256(bytes: &[u8], checksums: &str, filename: &str) -> Result<()> {
    let expected = parse_sha256_for_asset(checksums, filename)
        .ok_or_else(|| anyhow!("Missing SHA-256 entry for {filename} in checksums.sha256."))?;
    let actual = sha256_hex(bytes);
    if actual != expected {
        return Err(anyhow!("SHA-256 checksum mismatch for {filename}."));
    }
    Ok(())
}

pub fn extract_binary_from_tar_gz(archive_bytes: &[u8], bin_name: &str) -> Result<Vec<u8>> {
    let gz = GzDecoder::new(archive_bytes);
    let mut archive = tar::Archive::new(gz);
    for entry in archive.entries()? {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let matches = entry
            .path()
            .ok()
            .and_then(|p| p.file_name().map(|n| n == OsStr::new(bin_name)))
            .unwrap_or(false);
        if matches {
            let mut buf = Vec::new();
            entry
                .by_ref()
                .take((MAX_RELEASE_ARCHIVE_BYTES + 1) as u64)
                .read_to_end(&mut buf)?;
            if buf.is_empty() || buf.len() > MAX_RELEASE_ARCHIVE_BYTES {
                return Err(anyhow!(
                    "Invalid {bin_name} payload inside release archive."
                ));
            }
            return Ok(buf);
        }
    }
    Err(anyhow!(
        "Release archive did not contain executable '{bin_name}'."
    ))
}

pub fn extract_binary_from_zip(archive_bytes: &[u8], bin_name: &str) -> Result<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(archive_bytes))?;
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let matches = entry
            .enclosed_name()
            .is_some_and(|p| p.file_name() == Some(OsStr::new(bin_name)));
        if matches {
            let mut buf = Vec::new();
            entry
                .take((MAX_RELEASE_ARCHIVE_BYTES + 1) as u64)
                .read_to_end(&mut buf)?;
            if buf.is_empty() || buf.len() > MAX_RELEASE_ARCHIVE_BYTES {
                return Err(anyhow!(
                    "Invalid {bin_name} payload inside release archive."
                ));
            }
            return Ok(buf);
        }
    }
    Err(anyhow!(
        "Release archive did not contain executable '{bin_name}'."
    ))
}

fn append_filename_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

/// Cleans up leftover `.old` backup files created during Windows self-replacement.
pub fn cleanup_old_executable_backup() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let backup = append_filename_suffix(&exe, ".old");
    if backup.exists() {
        let _ = std::fs::remove_file(&backup);
    }
}

pub fn replace_executable_bytes(exe_path: &Path, new_bytes: &[u8]) -> Result<()> {
    let parent = exe_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| anyhow!("Could not determine install directory for pakuru."))?;

    let tmp_name = format!(
        ".pakuru-update-{}-{}.tmp",
        std::process::id(),
        fastrand::u32(..)
    );
    let tmp_path = parent.join(tmp_name);

    let write_res: Result<()> = (|| {
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(new_bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        if err
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
        {
            return Err(anyhow!(
                "Permission denied updating {} — re-run with elevated permissions or your package manager.",
                exe_path.display()
            ));
        }
        return Err(err);
    }

    if let Err(err) = set_executable(&tmp_path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    #[cfg(not(windows))]
    {
        if let Err(err) = std::fs::rename(&tmp_path, exe_path) {
            let _ = std::fs::remove_file(&tmp_path);
            if err.kind() == std::io::ErrorKind::PermissionDenied {
                return Err(anyhow!(
                    "Permission denied replacing {} — re-run with elevated permissions or your package manager.",
                    exe_path.display()
                ));
            }
            return Err(err.into());
        }
    }

    #[cfg(windows)]
    {
        let backup = append_filename_suffix(exe_path, ".old");
        let _ = std::fs::remove_file(&backup);
        if exe_path.exists()
            && let Err(err) = std::fs::rename(exe_path, &backup)
        {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(anyhow!(
                "Could not move current binary {} aside: {err}",
                exe_path.display()
            ));
        }
        if let Err(err) = std::fs::rename(&tmp_path, exe_path) {
            if backup.exists() {
                let _ = std::fs::rename(&backup, exe_path);
            }
            let _ = std::fs::remove_file(&tmp_path);
            return Err(anyhow!(
                "Could not install updated binary to {}: {err}",
                exe_path.display()
            ));
        }
        let _ = std::fs::remove_file(&backup);
    }

    Ok(())
}

async fn download_bytes(
    client: &reqwest::Client,
    url: &str,
    max_bytes: usize,
    cancel: &CancellationToken,
) -> Result<Option<Vec<u8>>> {
    let response = tokio::select! {
        _ = cancel.cancelled() => return Err(CancelledError.into()),
        res = client.get(url).send() => res?,
    };
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        let code = response.status().as_u16();
        return Err(anyhow!("Failed downloading {url} (HTTP {code})."));
    }
    if let Some(len) = response.content_length()
        && len as usize > max_bytes
    {
        return Err(anyhow!("Remote file exceeded maximum size limit."));
    }

    let mut bytes = Vec::with_capacity(
        response
            .content_length()
            .map(|n| (n as usize).min(256 * 1024))
            .unwrap_or(16 * 1024),
    );
    let mut stream = response.bytes_stream();
    while let Some(chunk_res) = tokio::select! {
        _ = cancel.cancelled() => return Err(CancelledError.into()),
        next = stream.next() => next,
    } {
        let chunk = chunk_res?;
        if bytes.len() + chunk.len() > max_bytes {
            return Err(anyhow!("Remote file exceeded maximum size limit."));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Some(bytes))
}

pub async fn fetch_latest_pakuru_tag(repo: &str, cancel: &CancellationToken) -> Result<String> {
    let latest_url = format!("https://github.com/{repo}/releases/latest");
    let client = reqwest::Client::builder()
        .user_agent("pakuru")
        .timeout(Duration::from_secs(10))
        .build()?;

    let mut response = tokio::select! {
        _ = cancel.cancelled() => return Err(CancelledError.into()),
        res = client.head(&latest_url).send() => res?,
    };
    if matches!(
        response.status(),
        reqwest::StatusCode::METHOD_NOT_ALLOWED | reqwest::StatusCode::NOT_IMPLEMENTED
    ) {
        response = tokio::select! {
            _ = cancel.cancelled() => return Err(CancelledError.into()),
            res = client.get(&latest_url).send() => res?,
        };
    }
    if !response.status().is_success() {
        return Err(anyhow!(
            "Could not check latest pakuru release (HTTP {}).",
            response.status().as_u16()
        ));
    }

    extract_tag_from_release_url(response.url().as_str())
        .ok_or_else(|| anyhow!("Could not determine latest pakuru release tag."))
}

/// Checks for a newer `pakuru` release on GitHub and installs it over the running executable.
pub async fn update_pakuru(cancel: &CancellationToken) -> Result<PakuruUpdateOutcome> {
    cleanup_old_executable_backup();

    let repo = pakuru_repo();
    let tag = fetch_latest_pakuru_tag(&repo, cancel).await?;
    let latest = normalize_version_tag(&tag);
    save_pakuru_update_state(now_unix(), Some(latest.clone()));

    if !is_newer_version(CURRENT_PAKURU_VERSION, &tag) {
        return Ok(PakuruUpdateOutcome::AlreadyLatest {
            version: normalize_version_tag(CURRENT_PAKURU_VERSION),
        });
    }

    let Some(target) = pakuru_target_triple() else {
        return Ok(PakuruUpdateOutcome::UnsupportedPlatform { latest });
    };

    let is_windows = cfg!(windows);
    let archive = pakuru_archive_name(&tag, target, is_windows);
    let bin_name = if is_windows { "pakuru.exe" } else { "pakuru" };
    let base_url = format!("https://github.com/{repo}/releases/download/{tag}");
    let archive_url = format!("{base_url}/{archive}");
    let checksums_url = format!("{base_url}/checksums.sha256");

    let client = reqwest::Client::builder()
        .user_agent("pakuru")
        .timeout(Duration::from_secs(60))
        .build()?;

    let archive_bytes = download_bytes(&client, &archive_url, MAX_RELEASE_ARCHIVE_BYTES, cancel)
        .await?
        .ok_or_else(|| anyhow!("Release asset '{archive}' was not found for {tag}."))?;

    if let Some(checksum_bytes) =
        download_bytes(&client, &checksums_url, MAX_CHECKSUMS_BYTES, cancel).await?
    {
        let checksum_text = String::from_utf8_lossy(&checksum_bytes);
        verify_archive_sha256(&archive_bytes, &checksum_text, &archive)?;
    }

    let binary_bytes = tokio::task::spawn_blocking(move || {
        if is_windows {
            extract_binary_from_zip(&archive_bytes, bin_name)
        } else {
            extract_binary_from_tar_gz(&archive_bytes, bin_name)
        }
    })
    .await??;

    let exe_path = std::env::current_exe()
        .context("Could not determine the path of the running pakuru executable.")?;
    replace_executable_bytes(&exe_path, &binary_bytes)?;

    Ok(PakuruUpdateOutcome::Updated {
        path: exe_path,
        before: normalize_version_tag(CURRENT_PAKURU_VERSION),
        after: latest,
    })
}

/// Performs a quiet background check (at most once every 24h) for a newer `pakuru` release.
/// Returns a normalized tag (e.g. `"v0.2.1"`) when an update is available.
pub async fn check_pakuru_update_if_due() -> Option<String> {
    let state = load_state();
    let now = now_unix();
    if !should_check_pakuru_update(now, state.last_pakuru_update_check_unix) {
        return state
            .latest_pakuru_version
            .as_deref()
            .filter(|latest| is_newer_version(CURRENT_PAKURU_VERSION, latest))
            .map(normalize_version_tag);
    }

    let cancel = CancellationToken::new();
    let tag = fetch_latest_pakuru_tag(&pakuru_repo(), &cancel)
        .await
        .ok()?;
    let latest = normalize_version_tag(&tag);
    save_pakuru_update_state(now, Some(latest.clone()));
    is_newer_version(CURRENT_PAKURU_VERSION, &latest).then_some(latest)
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
        Err(anyhow!(
            "{}",
            if stderr.is_empty() { stdout } else { stderr }
        ))
    }
}

/// Updates the managed `yt-dlp` binary in `~/.pakuru/bin`. Never modifies system-managed `yt-dlp`.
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
        record_ytdlp_update_check();
        return Ok(UpdateOutcome::Updated {
            path: local,
            before,
            after,
            summary,
        });
    }

    download_ytdlp_to(&local, cancel).await?;
    let version = ytdlp_version(&local).await;
    record_ytdlp_update_check();
    Ok(UpdateOutcome::InstalledFresh {
        path: local,
        version,
    })
}

fn record_ytdlp_update_check() {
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
        record_ytdlp_update_check();
        let _ = run_self_update(&path).await;
    });
}

#[cfg(test)]
mod tests {
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use zip::CompressionMethod;
    use zip::write::SimpleFileOptions;

    use super::*;

    #[test]
    fn maps_release_targets_and_archive_names() {
        assert_eq!(
            pakuru_target_triple_for("linux", "x86_64"),
            Some("x86_64-unknown-linux-gnu")
        );
        assert_eq!(
            pakuru_target_triple_for("macos", "aarch64"),
            Some("aarch64-apple-darwin")
        );
        assert_eq!(
            pakuru_target_triple_for("windows", "x86_64"),
            Some("x86_64-pc-windows-msvc")
        );
        assert_eq!(pakuru_target_triple_for("freebsd", "x86_64"), None);

        assert_eq!(
            pakuru_archive_name("v0.2.1", "x86_64-unknown-linux-gnu", false),
            "pakuru-v0.2.1-x86_64-unknown-linux-gnu.tar.gz"
        );
        assert_eq!(
            pakuru_archive_name("v0.2.1", "x86_64-pc-windows-msvc", true),
            "pakuru-v0.2.1-x86_64-pc-windows-msvc.zip"
        );
    }

    #[test]
    fn extracts_release_tag_and_compares_semver() {
        assert_eq!(
            extract_tag_from_release_url(
                "https://github.com/nguyen-nbtk05/pakuru/releases/tag/v0.2.1"
            )
            .as_deref(),
            Some("v0.2.1")
        );
        assert_eq!(
            extract_tag_from_release_url("https://github.com/nguyen-nbtk05/pakuru/releases/latest"),
            None
        );

        assert!(is_newer_version("0.2.0", "v0.2.1"));
        assert!(is_newer_version("0.2.0", "v0.10.0"));
        assert!(is_newer_version("0.2.1-rc.1", "v0.2.1"));
        assert!(!is_newer_version("0.2.1", "v0.2.1"));
        assert!(!is_newer_version("0.2.1", "v0.2.0"));
        assert!(!is_newer_version("0.2.1", "v0.2.1-rc.2"));
    }

    #[test]
    fn verifies_sha256_checksums_and_rejects_mismatch() {
        let payload = b"pakuru-release-binary-bytes";
        let digest = sha256_hex(payload);
        let checksums = format!(
            "{digest}  ./pakuru-v0.2.1-x86_64-unknown-linux-gnu.tar.gz\n\
             0000000000000000000000000000000000000000000000000000000000000000  other.zip\n"
        );

        verify_archive_sha256(
            payload,
            &checksums,
            "pakuru-v0.2.1-x86_64-unknown-linux-gnu.tar.gz",
        )
        .expect("matching checksum should pass");

        assert!(
            verify_archive_sha256(
                b"tampered",
                &checksums,
                "pakuru-v0.2.1-x86_64-unknown-linux-gnu.tar.gz"
            )
            .is_err()
        );
        assert!(verify_archive_sha256(payload, &checksums, "missing.tar.gz").is_err());
    }

    #[test]
    fn extracts_binary_from_tar_gz_and_zip_and_replaces_executable() {
        // 1. tar.gz extraction
        let payload = b"#!/bin/sh\necho pakuru-v0.2.1\n";
        let mut tar_gz = Vec::new();
        {
            let gz = GzEncoder::new(&mut tar_gz, Compression::default());
            let mut builder = tar::Builder::new(gz);
            let mut header = tar::Header::new_gnu();
            header.set_size(payload.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, "pakuru", &payload[..])
                .unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        }
        assert_eq!(
            extract_binary_from_tar_gz(&tar_gz, "pakuru").unwrap(),
            payload
        );

        // 2. zip extraction
        let win_payload = b"MZ-fake-pe-bytes";
        let mut zip_bytes = Vec::new();
        {
            let mut writer = zip::ZipWriter::new(Cursor::new(&mut zip_bytes));
            let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            writer.start_file("pakuru.exe", opts).unwrap();
            writer.write_all(win_payload).unwrap();
            writer.finish().unwrap();
        }
        assert_eq!(
            extract_binary_from_zip(&zip_bytes, "pakuru.exe").unwrap(),
            win_payload
        );

        // 3. atomic file replacement
        let dir = std::env::temp_dir().join(format!(
            "pakuru-self-update-test-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let exe_path = dir.join("pakuru");
        std::fs::write(&exe_path, b"old").unwrap();

        replace_executable_bytes(&exe_path, payload).unwrap();
        assert_eq!(std::fs::read(&exe_path).unwrap(), payload);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
