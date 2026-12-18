use std::fs;
use std::io::{self, IsTerminal};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::core::history::{
    PersistedState, config_dir, history_file_path, load_history_entries, state_file_path,
};
use crate::core::theme::{ThemeMode, terminal_prefers_light};
use crate::engine::ffmpeg::managed_ffmpeg_path;
use crate::engine::update::CURRENT_PAKURU_VERSION;
use crate::engine::ytdlp::{YtDlpSource, find_existing_ytdlp, find_on_path};

const CMD_TIMEOUT: Duration = Duration::from_secs(2);

/// Prints diagnostic information about `pakuru`, its dependencies, paths, and terminal setup.
pub async fn run(persisted: &PersistedState, effective_out_dir: &Path) -> i32 {
    let mut issues = 0usize;

    println!(
        "pakuru {CURRENT_PAKURU_VERSION} ({}/{})",
        std::env::consts::OS,
        std::env::consts::ARCH
    );

    println!("\n[Paths]");
    if let Some(cfg) = config_dir() {
        let writable = dir_writable(&cfg);
        println!(
            "  config dir   : {} ({})",
            cfg.display(),
            if writable { "writable" } else { "not writable" }
        );
        if !writable {
            issues += 1;
        }
    } else {
        println!("  config dir   : unavailable (no home directory)");
        issues += 1;
    }

    if let Some(state_path) = state_file_path() {
        let state_note = if state_path.exists() {
            "present"
        } else {
            "not created yet"
        };
        println!("  state file   : {} ({state_note})", state_path.display());
    }

    if let Some(hist_path) = history_file_path() {
        let count = load_history_entries().len();
        println!("  history file : {} ({count} entries)", hist_path.display());
    }

    let out_writable = dir_writable(effective_out_dir);
    println!(
        "  output dir   : {} ({})",
        effective_out_dir.display(),
        if out_writable {
            "writable"
        } else {
            "not writable"
        }
    );
    if !out_writable {
        issues += 1;
    }

    println!("\n[Media Tools]");
    match find_existing_ytdlp().await {
        Some(src) => {
            let kind = match &src {
                YtDlpSource::System(_) => "system PATH",
                YtDlpSource::Managed(_) => "managed (~/.pakuru/bin)",
            };
            let ver = probe_version(src.path(), "--version")
                .await
                .unwrap_or_else(|| "unknown version".to_string());
            println!("  yt-dlp       : {} [{kind}] ({ver})", src.path().display());
        }
        None => {
            println!("  yt-dlp       : missing (downloaded automatically on first run)");
        }
    }

    if let Some(sys_ffmpeg) = find_on_path("ffmpeg") {
        let ver = probe_version(&sys_ffmpeg, "-version")
            .await
            .unwrap_or_else(|| "version unknown".to_string());
        println!(
            "  ffmpeg       : {} [system PATH] ({ver})",
            sys_ffmpeg.display()
        );
    } else if let Ok(managed) = managed_ffmpeg_path()
        && managed.is_file()
    {
        let ver = probe_version(&managed, "-version")
            .await
            .unwrap_or_else(|| "version unknown".to_string());
        println!("  ffmpeg       : {} [managed] ({ver})", managed.display());
    } else {
        println!("  ffmpeg       : not installed yet (auto-fetched on demand for mux/audio)");
    }

    println!("\n[Terminal & Platform]");
    let tty = io::stdout().is_terminal();
    println!("  stdout tty   : {}", if tty { "yes" } else { "no" });
    println!(
        "  TERM         : {}",
        std::env::var("TERM").unwrap_or_else(|_| "(unset)".into())
    );
    println!(
        "  COLORFGBG    : {}",
        std::env::var("COLORFGBG").unwrap_or_else(|_| "(unset)".into())
    );
    let theme_mode = persisted.theme.unwrap_or(ThemeMode::Auto);
    let detected_light = terminal_prefers_light();
    println!(
        "  theme        : {} (auto detects {} background)",
        theme_mode.footer_label(),
        if detected_light { "light" } else { "dark" }
    );
    println!("  clipboard    : {}", clipboard_helper_status());
    println!("  folder dialog: {}", folder_dialog_status());

    println!("\n[Summary]");
    if issues == 0 {
        println!("  OK — no blocking issues found.");
        0
    } else {
        println!("  WARN — {issues} path issue(s) need attention.");
        1
    }
}

async fn probe_version(bin: &Path, flag: &str) -> Option<String> {
    let mut cmd = Command::new(bin);
    cmd.arg(flag)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let out = tokio::time::timeout(CMD_TIMEOUT, cmd.output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(ToString::to_string)
}

fn dir_writable(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(
        ".pakuru-write-test-{}-{}",
        std::process::id(),
        fastrand::u64(..)
    ));
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn clipboard_helper_status() -> String {
    if cfg!(target_os = "macos") {
        check_tools(&["pbpaste"])
    } else if cfg!(target_os = "windows") {
        check_tools(&["powershell", "pwsh"])
    } else {
        check_tools(&["wl-paste", "xclip", "xsel"])
    }
}

fn folder_dialog_status() -> String {
    if cfg!(target_os = "macos") {
        check_tools(&["osascript"])
    } else if cfg!(target_os = "windows") {
        check_tools(&["powershell", "pwsh"])
    } else {
        check_tools(&["zenity", "kdialog", "yad"])
    }
}

fn check_tools(candidates: &[&str]) -> String {
    let found: Vec<&str> = candidates
        .iter()
        .copied()
        .filter(|name| find_on_path(name).is_some())
        .collect();
    if found.is_empty() {
        format!("none found (checked {})", candidates.join(", "))
    } else {
        format!("available ({})", found.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_writable_accepts_temp_dir_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!(
            "pakuru-doctor-test-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        assert!(dir_writable(&dir));
        assert!(dir.exists());
        let entries: Vec<_> = fs::read_dir(&dir).unwrap().collect();
        assert!(entries.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_tools_reports_missing_cleanly() {
        let msg = check_tools(&["definitely-not-a-real-binary-pakuru-test"]);
        assert!(msg.starts_with("none found"));
    }
}
