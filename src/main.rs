mod app;
mod audio;
mod config;
mod events;
mod input;
mod network;
mod ui;
mod youtube;

use app::{App, Focus};
use crossterm::{
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use events::{AppEvent, AudioCommand};
use input::run_input_actor;
use network::{run_network_actor, NetworkCommand};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io;
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Load .env file from current dir or any parent dir (silently ignore if missing)
    dotenvy::dotenv().ok();

    let api_key = config::Config::api_key().unwrap_or_else(|_| {
        eprintln!("Warning: YOUTUBE_API_KEY not set. Search will not work.");
        String::new()
    });

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_app(&mut terminal, api_key).await;

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

async fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    api_key: String,
) -> anyhow::Result<()> {
    let (event_tx, mut event_rx) = mpsc::channel::<AppEvent>(64);
    let (audio_tx, audio_rx) = mpsc::channel::<AudioCommand>(16);
    let (net_tx, net_rx) = mpsc::channel::<NetworkCommand>(16);

    tokio::spawn(run_input_actor(event_tx.clone()));
    tokio::spawn(run_network_actor(net_rx, event_tx.clone(), api_key));
    audio::spawn_audio_thread(audio_rx, event_tx.clone());

    let mut app = App::new();
    let mut tick = tokio::time::interval(tokio::time::Duration::from_secs(1));

    loop {
        terminal.draw(|f| ui::render(f, &app))?;

        tokio::select! {
            Some(event) = event_rx.recv() => {
                match event {
                    AppEvent::Key(code, modifiers) => {
                        use crossterm::event::{KeyCode, KeyModifiers};
                        match app.focus {
                            Focus::Search => match (code, modifiers) {
                                (KeyCode::Esc, _) => {
                                    app.focus = Focus::Results;
                                }
                                (KeyCode::Enter, _) => {
                                    if !app.search_input.is_empty() {
                                        app.is_loading = true;
                                        app.status_message = Some("Searching...".to_string());
                                        let _ = net_tx.send(NetworkCommand::Search(app.search_input.clone())).await;
                                    }
                                }
                                (KeyCode::Backspace, _) => {
                                    app.search_input.pop();
                                }
                                (KeyCode::Char('c'), KeyModifiers::CONTROL) => break,
                                (KeyCode::Char(c), _) => {
                                    app.search_input.push(c);
                                }
                                _ => {}
                            },
                            Focus::Results => match (code, modifiers) {
                                (KeyCode::Char('q'), _) => break,
                                (KeyCode::Char('c'), KeyModifiers::CONTROL) => break,
                                (KeyCode::Char('/'), _) | (KeyCode::Char('i'), _) => {
                                    app.focus = Focus::Search;
                                }
                                (KeyCode::Up, _) | (KeyCode::Char('k'), _) => {
                                    if app.selected_result > 0 {
                                        app.selected_result -= 1;
                                    }
                                }
                                (KeyCode::Down, _) | (KeyCode::Char('j'), _) => {
                                    if app.selected_result + 1 < app.search_results.len() {
                                        app.selected_result += 1;
                                    }
                                }
                                (KeyCode::Enter, _) => {
                                    if let Some(video) = app.search_results.get(app.selected_result).cloned() {
                                        app.now_playing = Some(video.clone());
                                        app.position_secs = 0;
                                        app.is_loading = true;
                                        app.status_message = Some("Loading stream...".to_string());
                                        let _ = net_tx.send(NetworkCommand::FetchStreamUrl(video.id)).await;
                                    }
                                }
                                (KeyCode::Char('a'), _) => {
                                    if let Some(video) = app.search_results.get(app.selected_result).cloned() {
                                        app.queue.push_back(video);
                                    }
                                }
                                (KeyCode::Char('p'), _) | (KeyCode::Char(' '), _) => {
                                    app.is_paused = !app.is_paused;
                                    let cmd = if app.is_paused { AudioCommand::Pause } else { AudioCommand::Resume };
                                    let _ = audio_tx.send(cmd).await;
                                }
                                (KeyCode::Left, _) => { let _ = audio_tx.send(AudioCommand::Seek(-10)).await; }
                                (KeyCode::Right, _) => { let _ = audio_tx.send(AudioCommand::Seek(10)).await; }
                                (KeyCode::Char('n'), _) => {
                                    if let Some(next) = app.advance_queue() {
                                        app.status_message = Some("Loading next track...".to_string());
                                        let _ = net_tx.send(NetworkCommand::FetchStreamUrl(next.id)).await;
                                    }
                                }
                                (KeyCode::Char('b'), _) => {
                                    if let Some(prev) = app.prev_track() {
                                        app.status_message = Some("Loading previous track...".to_string());
                                        let _ = net_tx.send(NetworkCommand::FetchStreamUrl(prev.id)).await;
                                    }
                                }
                                (KeyCode::Char('+'), _) | (KeyCode::Char('='), _) => {
                                    app.volume = (app.volume + 0.05).min(1.0);
                                    let _ = audio_tx.send(AudioCommand::SetVolume(app.volume)).await;
                                }
                                (KeyCode::Char('-'), _) => {
                                    app.volume = (app.volume - 0.05).max(0.0);
                                    let _ = audio_tx.send(AudioCommand::SetVolume(app.volume)).await;
                                }
                                (KeyCode::Char('s'), _) => { app.shuffle = !app.shuffle; }
                                (KeyCode::Char('r'), _) => { app.repeat = app.repeat.next(); }
                                _ => {}
                            },
                        }
                    }

                    AppEvent::SearchResults(results) => {
                        app.search_results = results;
                        app.selected_result = 0;
                        app.is_loading = false;
                        app.status_message = None;
                        app.focus = Focus::Results;
                    }

                    AppEvent::StreamUrl(url) => {
                        app.is_loading = false;
                        app.status_message = Some("Downloading audio...".to_string());
                        let _ = audio_tx.send(AudioCommand::Play(url)).await;
                    }

                    AppEvent::NetworkError(msg) => {
                        app.status_message = Some(format!("Error: {msg}"));
                        app.is_loading = false;
                    }

                    AppEvent::TrackEnded => {
                        app.status_message = None;
                        if let Some(next) = app.advance_queue() {
                            app.status_message = Some("Loading next track...".to_string());
                            let _ = net_tx.send(NetworkCommand::FetchStreamUrl(next.id)).await;
                        } else if let Some(ref current) = app.now_playing.clone() {
                            app.status_message = Some("Fetching related videos...".to_string());
                            let _ = net_tx.send(NetworkCommand::FetchRelated {
                                channel: current.channel.clone(),
                                title: current.title.clone(),
                            }).await;
                        }
                    }

                    AppEvent::RelatedVideos(videos) => {
                        if videos.is_empty() {
                            app.status_message = Some("No related videos found.".to_string());
                        } else {
                            // Add all to queue first, then advance normally so
                            // now_playing only changes when the next track is ready
                            for v in videos {
                                app.queue.push_back(v);
                            }
                            if let Some(next) = app.advance_queue() {
                                app.position_secs = 0;
                                app.status_message = Some("Auto-playing related video...".to_string());
                                let _ = net_tx.send(NetworkCommand::FetchStreamUrl(next.id)).await;
                            }
                        }
                    }
                }
            }

            _ = tick.tick() => {
                if !app.is_paused && app.now_playing.is_some() {
                    app.position_secs += 1;
                }
            }
        }
    }

    let _ = audio_tx.send(AudioCommand::Stop).await;
    Ok(())
}
