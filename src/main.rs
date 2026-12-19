mod cli;
mod core;
mod doctor;
mod engine;
mod headless;
mod tui;

use std::io::{self, IsTerminal};

use clap::Parser;
use tokio_util::sync::CancellationToken;

use crate::cli::Cli;
use crate::core::clipboard::read_clipboard_url;
use crate::core::history::load_state;
use crate::core::options::parse_time_range;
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
    let prefs = cli.resolve_prefs(&persisted, default_out_dir());

    if cli.doctor {
        let code = doctor::run(&persisted, &prefs.out_dir).await;
        if code != 0 {
            std::process::exit(code);
        }
        return;
    }

    let initial_update_available = persisted
        .latest_pakuru_version
        .as_deref()
        .filter(|latest| is_newer_version(CURRENT_PAKURU_VERSION, latest))
        .map(normalize_version_tag);

    if cli.is_headless() {
        if let Err(err) = headless::run(&cli, &persisted, default_out_dir()).await {
            eprintln!("pakuru: {err}");
            std::process::exit(1);
        }
        return;
    }

    let initial_urls = match cli.collect_urls() {
        Ok(urls) => urls,
        Err(err) => {
            eprintln!("pakuru: {err}");
            std::process::exit(1);
        }
    };

    let initial_section = match cli.section.as_deref().map(parse_time_range).transpose() {
        Ok(range) => range,
        Err(msg) => {
            eprintln!("pakuru: invalid --section: {msg}");
            std::process::exit(1);
        }
    };

    // Check clipboard once on bare launch before entering raw/alternate screen.
    let clipboard_url = if initial_urls.is_empty() && io::stdout().is_terminal() {
        read_clipboard_url().await
    } else {
        None
    };

    maybe_spawn_background_update();

    match tui::run_tui(TuiLaunchConfig {
        initial_urls,
        clipboard_url,
        initial_theme_mode: prefs.theme,
        initial_cookies: prefs.cookies,
        initial_subs: prefs.subs,
        initial_section,
        initial_container: prefs.container,
        initial_embed_tags: prefs.embed_tags,
        initial_playlist_subfolder: prefs.playlist_subfolder,
        initial_filename_template: prefs.filename_template,
        initial_sponsorblock: prefs.sponsorblock,
        initial_preset: prefs.preset,
        initial_force_ipv4: prefs.force_ipv4,
        initial_use_archive: prefs.use_archive,
        out_dir: prefs.out_dir,
        out_dir_overridden: prefs.out_dir_overridden,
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
