use std::process::Stdio;
use std::time::Duration;

use anyhow::{Result, anyhow};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::core::platforms::is_probably_url;

#[cfg(target_os = "windows")]
const CLIPBOARD_TIMEOUT: Duration = Duration::from_millis(1500);
#[cfg(not(target_os = "windows"))]
const CLIPBOARD_TIMEOUT: Duration = Duration::from_millis(500);

fn clipboard_commands() -> &'static [(&'static str, &'static [&'static str])] {
    #[cfg(target_os = "macos")]
    {
        &[("pbpaste", &[])]
    }
    #[cfg(target_os = "windows")]
    {
        &[(
            "powershell",
            &[
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-Clipboard",
            ],
        )]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        &[
            ("wl-paste", &["--no-newline"]),
            ("xclip", &["-selection", "clipboard", "-o"]),
            ("xsel", &["--clipboard", "--output"]),
        ]
    }
}

/// Reads the current system clipboard text without blocking indefinitely.
pub async fn read_clipboard() -> String {
    for (cmd, args) in clipboard_commands() {
        let mut command = Command::new(cmd);
        command
            .args(*args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let Ok(output) = tokio::time::timeout(CLIPBOARD_TIMEOUT, command.output()).await else {
            continue;
        };
        let Ok(output) = output else {
            continue;
        };
        if output.status.success()
            && let Ok(text) = String::from_utf8(output.stdout)
        {
            return text;
        }
    }
    String::new()
}

/// Returns the trimmed clipboard text only if it is a single-line HTTP/HTTPS URL.
pub async fn read_clipboard_url() -> Option<String> {
    let raw = read_clipboard().await;
    let trimmed = raw.trim();
    if is_probably_url(trimmed) {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn clipboard_write_commands() -> &'static [(&'static str, &'static [&'static str])] {
    #[cfg(target_os = "macos")]
    {
        &[("pbcopy", &[])]
    }
    #[cfg(target_os = "windows")]
    {
        &[(
            "powershell",
            &[
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Set-Clipboard -Value ([Console]::In.ReadToEnd())",
            ],
        )]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    }
}

/// Copies `text` into the system clipboard using platform clipboard utilities.
pub async fn write_clipboard(text: &str) -> Result<()> {
    for (cmd, args) in clipboard_write_commands() {
        let mut command = Command::new(cmd);
        command
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let Ok(mut child) = command.spawn() else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            if stdin.write_all(text.as_bytes()).await.is_err() {
                continue;
            }
            let _ = stdin.shutdown().await;
        }
        let Ok(Ok(status)) = tokio::time::timeout(CLIPBOARD_TIMEOUT, child.wait()).await else {
            continue;
        };
        if status.success() {
            return Ok(());
        }
    }
    Err(anyhow!("Clipboard tool unavailable"))
}
