use crate::events::AppEvent;
use crossterm::event::{self, Event};
use std::time::Duration;
use tokio::sync::mpsc;

pub async fn run_input_actor(event_tx: mpsc::Sender<AppEvent>) {
    loop {
        if event::poll(Duration::from_millis(100)).unwrap_or(false) {
            if let Ok(Event::Key(key)) = event::read() {
                if event_tx.send(AppEvent::Key(key.code, key.modifiers)).await.is_err() {
                    break;
                }
            }
        }
        tokio::task::yield_now().await;
    }
}
