use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::engine::ytdlp::{default_out_dir, resolve_out_dir};

/// Named quick-jump folder preset shown in the TUI folder browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderPreset {
    pub label: &'static str,
    pub path: PathBuf,
}

/// Outcome returned by the host OS folder dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeFolderOutcome {
    Picked(PathBuf),
    Canceled,
}

/// Expands a leading `~` or `~/` (`~\` on Windows) against the user's home directory.
pub fn expand_user_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(trimmed));
    }
    if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(trimmed)
}

/// Resolves, normalizes, and validates a candidate save directory string.
pub fn validate_directory_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    let candidate = if trimmed.is_empty() {
        default_out_dir()
    } else {
        expand_user_path(trimmed)
    };
    let resolved = resolve_out_dir(&candidate).map_err(|_| "Invalid directory path".to_string())?;
    let normalized: PathBuf = resolved.components().collect();
    if normalized.exists() && !normalized.is_dir() {
        return Err("Path is not a directory".to_string());
    }
    if normalized
        .ancestors()
        .find(|ancestor| ancestor.exists())
        .is_some_and(|ancestor| !ancestor.is_dir())
    {
        return Err("Parent path is not a directory".to_string());
    }
    Ok(normalized)
}

/// Collects deduplicated quick-jump preset folders for the current OS user.
pub fn folder_presets() -> Vec<FolderPreset> {
    let home = dirs::home_dir();
    let candidates: [(&'static str, Option<PathBuf>); 5] = [
        (
            "Downloads",
            dirs::download_dir().or_else(|| home.as_ref().map(|h| h.join("Downloads"))),
        ),
        (
            "Videos",
            dirs::video_dir().or_else(|| home.as_ref().map(|h| h.join("Videos"))),
        ),
        (
            "Music",
            dirs::audio_dir().or_else(|| home.as_ref().map(|h| h.join("Music"))),
        ),
        (
            "Desktop",
            dirs::desktop_dir().or_else(|| home.as_ref().map(|h| h.join("Desktop"))),
        ),
        ("Home", home),
    ];

    let mut presets: Vec<FolderPreset> = Vec::new();
    for (label, path) in candidates {
        let Some(path) = path else {
            continue;
        };
        if !presets.iter().any(|existing| existing.path == path) {
            presets.push(FolderPreset { label, path });
        }
    }
    if presets.is_empty() {
        presets.push(FolderPreset {
            label: "Downloads",
            path: default_out_dir(),
        });
    }
    presets
}

/// Lists sorted subdirectories inside `dir`, optionally including hidden dot-folders.
pub fn list_subdirectories(dir: &Path, include_hidden: bool) -> std::io::Result<Vec<PathBuf>> {
    let mut dirs_out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let lossy = name.to_string_lossy();
        if !include_hidden && lossy.starts_with('.') {
            continue;
        }
        dirs_out.push(path);
    }
    dirs_out.sort_by(|a, b| {
        let an = a
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let bn = b
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        an.cmp(&bn).then_with(|| a.cmp(b))
    });
    Ok(dirs_out)
}

/// Lists available Windows drive roots (e.g. `C:\`, `D:\`); empty on non-Windows hosts.
pub fn list_drive_roots() -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        (b'A'..=b'Z')
            .filter_map(|letter| {
                let root = PathBuf::from(format!("{}:\\", letter as char));
                root.exists().then_some(root)
            })
            .collect()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// Opens the native OS folder chooser asynchronously without capturing terminal stdin.
pub async fn pick_folder_native(initial_dir: &Path) -> Result<NativeFolderOutcome, String> {
    let start_dir = if initial_dir.is_dir() {
        initial_dir.to_path_buf()
    } else {
        initial_dir
            .ancestors()
            .find(|a| a.is_dir())
            .map(Path::to_path_buf)
            .unwrap_or_else(default_out_dir)
    };
    pick_folder_native_platform(&start_dir).await
}

#[cfg(target_os = "macos")]
async fn pick_folder_native_platform(start_dir: &Path) -> Result<NativeFolderOutcome, String> {
    let script = concat!(
        "on run argv\n",
        "try\n",
        "POSIX path of (choose folder with prompt \"Choose download folder\" ",
        "default location (POSIX file (item 1 of argv)))\n",
        "on error number -128\n",
        "return \"__PAKURU_CANCELED__\"\n",
        "end try\n",
        "end run",
    );
    let output = tokio::process::Command::new("osascript")
        .arg("-e")
        .arg(script)
        .arg(start_dir.as_os_str())
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| format!("Could not open Finder dialog: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if err.is_empty() {
            format!("osascript exited with {}", output.status)
        } else {
            err
        };
        return Err(detail);
    }

    let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if raw.is_empty() || raw == "__PAKURU_CANCELED__" {
        return Ok(NativeFolderOutcome::Canceled);
    }
    let clean = if raw.len() > 1 {
        raw.trim_end_matches('/')
    } else {
        raw.as_str()
    };
    Ok(NativeFolderOutcome::Picked(PathBuf::from(clean)))
}

#[cfg(target_os = "windows")]
async fn pick_folder_native_platform(start_dir: &Path) -> Result<NativeFolderOutcome, String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let ps_script = concat!(
        "Add-Type -AssemblyName System.Windows.Forms; ",
        "[System.Windows.Forms.Application]::EnableVisualStyles(); ",
        "$owner = New-Object System.Windows.Forms.Form -Property ",
        "@{ TopMost = $true; ShowInTaskbar = $false; Opacity = 0 }; ",
        "$d = New-Object System.Windows.Forms.FolderBrowserDialog; ",
        "$d.Description = 'Choose download folder'; ",
        "if ($env:PAKURU_START_DIR -and ",
        "(Test-Path -LiteralPath $env:PAKURU_START_DIR)) ",
        "{ $d.SelectedPath = $env:PAKURU_START_DIR }; ",
        "$res = $d.ShowDialog($owner); ",
        "$owner.Dispose(); ",
        "if ($res -eq [System.Windows.Forms.DialogResult]::OK ",
        "-and $d.SelectedPath) { Write-Output $d.SelectedPath } else { exit 2 }",
    );

    let mut cmd = tokio::process::Command::new("powershell");
    cmd.args(["-NoProfile", "-STA", "-Command", ps_script])
        .env("PAKURU_START_DIR", start_dir.as_os_str())
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .await
        .map_err(|e| format!("Could not open Windows folder dialog: {e}"))?;

    if output.status.success() {
        let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if raw.is_empty() {
            return Ok(NativeFolderOutcome::Canceled);
        }
        return Ok(NativeFolderOutcome::Picked(PathBuf::from(raw)));
    }
    if output.status.code() == Some(2) {
        return Ok(NativeFolderOutcome::Canceled);
    }
    let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if err.is_empty() {
        "System folder dialog failed".to_string()
    } else {
        err
    })
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
async fn pick_folder_native_platform(start_dir: &Path) -> Result<NativeFolderOutcome, String> {
    let has_display =
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some();
    if !has_display {
        return Err("No desktop display detected; use the folder list".to_string());
    }

    let start_str = start_dir.to_string_lossy().into_owned();
    let filename_arg = if start_str.ends_with('/') {
        format!("--filename={start_str}")
    } else {
        format!("--filename={start_str}/")
    };

    let candidates: [(&str, Vec<String>, &[i32]); 3] = [
        (
            "zenity",
            vec![
                "--file-selection".into(),
                "--directory".into(),
                "--title=Choose download folder".into(),
                filename_arg.clone(),
            ],
            &[1, 5],
        ),
        (
            "kdialog",
            vec![
                "--getexistingdirectory".into(),
                start_str.clone(),
                "--title".into(),
                "Choose download folder".into(),
            ],
            &[1],
        ),
        (
            "yad",
            vec![
                "--file".into(),
                "--directory".into(),
                "--title=Choose download folder".into(),
                filename_arg,
            ],
            &[1, 252],
        ),
    ];

    for (program, args, cancel_codes) in candidates {
        match tokio::process::Command::new(program)
            .args(&args)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output()
            .await
        {
            Ok(output) => {
                if output.status.success() {
                    let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    if raw.is_empty() {
                        return Ok(NativeFolderOutcome::Canceled);
                    }
                    return Ok(NativeFolderOutcome::Picked(PathBuf::from(raw)));
                }
                if let Some(code) = output.status.code()
                    && cancel_codes.contains(&code)
                {
                    return Ok(NativeFolderOutcome::Canceled);
                }
                let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
                if !err.is_empty() {
                    return Err(format!("{program}: {err}"));
                }
                return Ok(NativeFolderOutcome::Canceled);
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(err) => return Err(format!("Could not run {program}: {err}")),
        }
    }

    Err("No system dialog found (install zenity or kdialog); use the folder list".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_tilde_and_validates_directories() {
        let dir = std::env::temp_dir().join(format!("pakuru-fp-val-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let file_probe = dir.join("regular.txt");
        std::fs::write(&file_probe, b"hi").unwrap();

        assert_eq!(
            validate_directory_path(&dir.to_string_lossy()).unwrap(),
            dir
        );
        assert!(validate_directory_path(&file_probe.to_string_lossy()).is_err());
        assert!(validate_directory_path(&file_probe.join("nested").to_string_lossy()).is_err());

        if let Some(home) = dirs::home_dir() {
            assert_eq!(expand_user_path("~"), home);
            assert_eq!(expand_user_path("~/Videos"), home.join("Videos"));
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_sorted_subdirectories_and_respects_hidden_flag() {
        let root = std::env::temp_dir().join(format!("pakuru-fp-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("zeta")).unwrap();
        std::fs::create_dir_all(root.join("Alpha")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::write(root.join("ignore-file.txt"), b"x").unwrap();

        let visible = list_subdirectories(&root, false).unwrap();
        let names: Vec<String> = visible
            .iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        assert_eq!(names, vec!["Alpha", "zeta"]);

        let all = list_subdirectories(&root, true).unwrap();
        assert!(all.iter().any(|p| p.ends_with(".hidden")));

        let _ = std::fs::remove_dir_all(&root);
    }
}
