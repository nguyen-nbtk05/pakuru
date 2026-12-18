pub mod app;
pub mod hit_map;
pub mod widgets;

use std::io::{self, IsTerminal};
use std::time::Instant;

use anyhow::Result;
use crossterm::cursor::Show;
use crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
    EventStream,
};
use crossterm::execute;
use crossterm::terminal::{
    DisableLineWrap, EnableLineWrap, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode,
    enable_raw_mode,
};
use futures_util::StreamExt;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;

use crate::engine::update::check_pakuru_update_if_due;
use crate::tui::app::{AppEvent, AppState, TuiLaunchConfig, TuiOutcome};
use crate::tui::widgets::thumbnail::detect_graphics_picker;

struct TerminalGuard {
    active: bool,
}

impl TerminalGuard {
    fn enter() -> Result<Self> {
        enable_raw_mode()?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            DisableLineWrap,
            EnableMouseCapture
        )?;
        let _ = execute!(io::stdout(), EnableBracketedPaste);
        Ok(Self { active: true })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if self.active {
            restore_terminal();
            self.active = false;
        }
    }
}

fn restore_terminal() {
    let _ = disable_raw_mode();
    let _ = execute!(
        io::stdout(),
        EnableLineWrap,
        DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        Show
    );
}

fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        previous(info);
    }));
}

pub async fn run_tui(config: TuiLaunchConfig) -> Result<TuiOutcome> {
    let is_tty = io::stdout().is_terminal() && io::stdin().is_terminal();
    if !is_tty {
        anyhow::bail!(
            "interactive mode requires a TTY. Use `--best`, `--mp3`, `--m4a`, `--flac`, or `--wav` for non-interactive runs."
        );
    }

    // Probe terminal graphics protocol (Kitty / Sixel / iTerm2) before raw mode & event reader.
    let image_picker = detect_graphics_picker();

    install_panic_hook();
    let _guard = TerminalGuard::enter()?;

    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;

    let (tx, mut rx) = mpsc::unbounded_channel::<AppEvent>();
    let update_tx = tx.clone();
    tokio::spawn(async move {
        if let Some(tag) = check_pakuru_update_if_due().await {
            let _ = update_tx.send(AppEvent::UpdateAvailable(tag));
        }
    });
    let mut app = AppState::new(config, tx, image_picker);

    let mut events = EventStream::new();

    while !app.should_quit {
        let now = Instant::now();
        let delay = app.next_tick_delay(now);
        terminal.draw(|f| {
            app.render(f.area(), f.buffer_mut(), now);
        })?;

        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            maybe_event = events.next() => {
                match maybe_event {
                    Some(Ok(ev)) => {
                        app.handle_terminal_event(ev);
                        // Drain queued burst events before redrawing.
                        while let Ok(ev) = rx.try_recv() {
                            app.handle_app_event(ev);
                        }
                    }
                    Some(Err(_)) | None => break,
                }
            }
            maybe_app_event = rx.recv() => {
                match maybe_app_event {
                    Some(ev) => {
                        app.handle_app_event(ev);
                        while let Ok(more) = rx.try_recv() {
                            app.handle_app_event(more);
                        }
                    }
                    None => break,
                }
            }
        }
    }

    app.shutdown().await;
    Ok(app.outcome)
}
