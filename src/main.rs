mod cli;
mod core;
mod engine;
mod headless;
mod tui;

use std::io::{self, IsTerminal};

use clap::Parser;
use tokio_util::sync::CancellationToken;

use crate::cli::Cli;
use crate::core::clipboard::read_clipboard_url;
use crate::core::history::load_state;
use crate::core::options::{SubtitleMode, parse_time_range};
use crate::core::theme::ThemeMode;
use crate::engine::update::{
    CURRENT_PAKURU_VERSION, PakuruUpdateOutcome, UpdateOutcome, cleanup_old_executable_backup,
    is_newer_version, maybe_spawn_background_update, normalize_version_tag, run_update_command,
    update_pakuru,
};
use crate::engine::ytdlp::default_out_dir;
use crate::tui::app::TuiLaunchConfig;

#[tokio::main]
async fn main() {
    cleanup_old_executable_backup();
    let cli = Cli::parse();

    if cli.update {
        let cancel = CancellationToken::new();
        let mut had_error = false;

        match update_pakuru(&cancel).await {
            Ok(PakuruUpdateOutcome::AlreadyLatest { version }) => {
                println!("pakuru: already up to date ({version})");
            }
            Ok(PakuruUpdateOutcome::Updated {
                path,
                before,
                after,
            }) => {
                println!("pakuru: updated {} ({before} -> {after})", path.display());
            }
            Ok(PakuruUpdateOutcome::UnsupportedPlatform { latest }) => {
                println!(
                    "pakuru: new release {latest} is available — install via GitHub Releases or cargo install."
                );
            }
            Err(err) => {
                eprintln!("pakuru: self-update failed: {err}");
                had_error = true;
            }
        }

        match run_update_command(&cancel).await {
            Ok(UpdateOutcome::SystemManaged { path, version }) => {
                let ver = version.unwrap_or_else(|| "unknown".into());
                println!(
                    "pakuru: using system yt-dlp at {} ({ver}) — update it via your package manager.",
                    path.display()
                );
            }
            Ok(UpdateOutcome::Updated {
                path,
                before,
                after,
                summary,
            }) => {
                let prev = before.as_deref().unwrap_or("unknown");
                let curr = after.as_deref().unwrap_or("unknown");
                println!(
                    "pakuru: yt-dlp at {} ({prev} -> {curr})\n{summary}",
                    path.display()
                );
            }
            Ok(UpdateOutcome::InstalledFresh { path, version }) => {
                let ver = version.unwrap_or_else(|| "unknown".into());
                println!(
                    "pakuru: installed standalone yt-dlp ({ver}) at {}",
                    path.display()
                );
            }
            Err(err) => {
                eprintln!("pakuru: yt-dlp update failed: {err}");
                had_error = true;
            }
        }

        if had_error {
            std::process::exit(1);
        }
        return;
    }

    let persisted = load_state();
    let initial_update_available = persisted
        .latest_pakuru_version
        .as_deref()
        .filter(|latest| is_newer_version(CURRENT_PAKURU_VERSION, latest))
        .map(normalize_version_tag);
    let effective_cookies = cli.cookies_from_browser.or(persisted.cookies_browser);
    let effective_theme = cli.theme.or(persisted.theme).unwrap_or(ThemeMode::Auto);
    let out_dir_overridden = cli.output.is_some();
    let effective_out_dir = cli
        .output
        .clone()
        .or(persisted.default_out_dir)
        .unwrap_or_else(default_out_dir);

    if cli.is_headless() {
        if let Err(err) = headless::run(&cli, effective_cookies, effective_out_dir).await {
            eprintln!("pakuru: {err}");
            std::process::exit(1);
        }
        return;
    }

    let initial_section = match cli.section.as_deref().map(parse_time_range).transpose() {
        Ok(range) => range,
        Err(msg) => {
            eprintln!("pakuru: invalid --section: {msg}");
            std::process::exit(1);
        }
    };
    let initial_subs = cli
        .subs
        .as_deref()
        .map(|s| SubtitleMode::from_cli_arg(Some(s)))
        .unwrap_or_default();

    // Check clipboard once on bare launch before entering raw/alternate screen.
    let clipboard_url = if cli.url.is_none() && io::stdout().is_terminal() {
        read_clipboard_url().await
    } else {
        None
    };

    maybe_spawn_background_update();

    match tui::run_tui(TuiLaunchConfig {
        initial_url: cli.url,
        clipboard_url,
        initial_theme_mode: effective_theme,
        initial_cookies: effective_cookies,
        initial_subs,
        initial_section,
        out_dir: effective_out_dir,
        out_dir_overridden,
        force_no_playlist: cli.no_playlist,
        animated: true,
        persist_prefs: true,
        initial_update_available,
    })
    .await
    {
        Ok(outcome) => {
            for path in outcome.filepaths {
                println!("✓ pakuru → {}", path.display());
            }
            if let Some(ver) = outcome.available_update {
                eprintln!("↑ pakuru {ver} is available — run `pakuru --update` to upgrade");
            }
        }
        Err(err) => {
            eprintln!("pakuru: {err}");
            std::process::exit(1);
        }
    }
}
