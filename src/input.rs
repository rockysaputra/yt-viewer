use crate::events::AppEvent;
use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use std::time::Duration;
use tokio::sync::mpsc;

pub async fn run_input_actor(event_tx: mpsc::Sender<AppEvent>) {
    loop {
        if event::poll(Duration::from_millis(100)).unwrap_or(false) {
            if let Ok(Event::Key(key)) = event::read() {
                let app_event = match (key.code, key.modifiers) {
                    (KeyCode::Char('q'), _) => AppEvent::Quit,
                    (KeyCode::Char('c'), KeyModifiers::CONTROL) => AppEvent::Quit,
                    (KeyCode::Enter, _) => AppEvent::PlaySelected,
                    (KeyCode::Char('a'), _) => AppEvent::AddToQueue,
                    (KeyCode::Char('p'), _) | (KeyCode::Char(' '), _) => AppEvent::TogglePause,
                    (KeyCode::Left, _) => AppEvent::SeekBackward,
                    (KeyCode::Right, _) => AppEvent::SeekForward,
                    (KeyCode::Up, _) => AppEvent::SelectPrev,
                    (KeyCode::Down, _) => AppEvent::SelectNext,
                    (KeyCode::Char('n'), _) => AppEvent::NextTrack,
                    (KeyCode::Char('b'), _) => AppEvent::PrevTrack,
                    (KeyCode::Char('+'), _) => AppEvent::VolumeUp,
                    (KeyCode::Char('-'), _) => AppEvent::VolumeDown,
                    (KeyCode::Char('s'), _) => AppEvent::ToggleShuffle,
                    (KeyCode::Char('r'), _) => AppEvent::ToggleRepeat,
                    (KeyCode::Char('/'), _) => AppEvent::SearchSubmitted,
                    (KeyCode::Backspace, _) => AppEvent::SearchQueryChanged(String::new()),
                    (KeyCode::Char(c), _) => AppEvent::SearchQueryChanged(c.to_string()),
                    _ => continue,
                };
                if event_tx.send(app_event).await.is_err() {
                    break;
                }
            }
        }
        tokio::task::yield_now().await;
    }
}
