use crate::events::RepeatMode;
use crate::youtube::VideoResult;
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq)]
pub enum Focus {
    Search,
    Results
}

pub struct App {
    // Search
    pub search_input: String,
    pub search_results: Vec<VideoResult>,
    pub selected_result: usize,

    // Playback
    pub now_playing: Option<VideoResult>,
    pub pending_next: Option<VideoResult>,
    pub queue: VecDeque<VideoResult>,
    pub history: Vec<VideoResult>,
    pub position_secs: u64,
    pub volume: f32,
    pub is_paused: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,

    // UI
    pub focus: Focus,
    pub status_message: Option<String>,
    pub is_loading: bool,
    pub ignore_track_ended: bool,
    pub search_count: u32,
}

impl App {
    pub fn new() -> Self {
        Self {
            search_input: String::new(),
            search_results: vec![],
            selected_result: 0,
            now_playing: None,
            pending_next: None,
            queue: VecDeque::new(),
            history: vec![],
            position_secs: 0,
            volume: 0.8,
            is_paused: false,
            shuffle: false,
            repeat: RepeatMode::Off,
            focus: Focus::Search,
            status_message: None,
            is_loading: false,
            ignore_track_ended: false,
            search_count: 0,
        }
    }

    /// Advance to next track. Returns the next VideoResult if any.
    /// Does NOT clear now_playing if there is nothing to advance to.
    pub fn advance_queue(&mut self) -> Option<VideoResult> {
        match self.repeat {
            RepeatMode::One => return self.now_playing.clone(),
            RepeatMode::All if self.queue.is_empty() => {
                let mut history = self.history.drain(..).collect::<Vec<_>>();
                if let Some(current) = self.now_playing.take() {
                    history.push(current);
                }
                self.queue = history.into();
            }
            _ => {
                // Nothing to advance to — leave now_playing untouched
                if self.queue.is_empty() {
                    return None;
                }
            }
        }

        if let Some(current) = self.now_playing.take() {
            self.history.push(current);
        }

        if self.shuffle && self.queue.len() > 1 {
            let idx = rand_usize() % self.queue.len();
            let items: Vec<_> = self.queue.drain(..).collect();
            let chosen = items[idx].clone();
            self.queue = items
                .into_iter()
                .filter(|v| v.id != chosen.id)
                .collect::<VecDeque<_>>();
            self.now_playing = Some(chosen.clone());
            return Some(chosen);
        }

        let next = self.queue.pop_front();
        self.now_playing = next.clone();
        next
    }

    /// Pop the next track from queue (for auto-advance). Does NOT touch now_playing.
    pub fn peek_next_queue(&mut self) -> Option<VideoResult> {
        match self.repeat {
            RepeatMode::One => return self.now_playing.clone(),
            RepeatMode::All if self.queue.is_empty() => {
                let mut history = self.history.drain(..).collect::<Vec<_>>();
                if let Some(current) = &self.now_playing {
                    history.push(current.clone());
                }
                self.queue = history.into();
            }
            _ => {
                if self.queue.is_empty() {
                    return None;
                }
            }
        }

        if self.shuffle && self.queue.len() > 1 {
            let idx = rand_usize() % self.queue.len();
            let items: Vec<_> = self.queue.drain(..).collect();
            let chosen = items[idx].clone();
            self.queue = items
                .into_iter()
                .filter(|v| v.id != chosen.id)
                .collect::<VecDeque<_>>();
            return Some(chosen);
        }

        self.queue.pop_front()
    }

    pub fn prev_track(&mut self) -> Option<VideoResult> {
        if let Some(prev) = self.history.pop() {
            if let Some(current) = self.now_playing.take() {
                self.queue.push_front(current);
            }
            self.now_playing = Some(prev.clone());
            Some(prev)
        } else {
            None
        }
    }
}

fn rand_usize() -> usize {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or(42)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_queue_advance_normal() {
        let mut app = App::new();
        app.queue.push_back(video("a"));
        app.queue.push_back(video("b"));
        app.now_playing = Some(video("current"));

        app.advance_queue();

        assert_eq!(app.now_playing.as_ref().unwrap().id, "a");
        assert_eq!(app.queue.len(), 1);
    }

    #[test]
    fn test_queue_advance_repeat_one() {
        let mut app = App::new();
        app.repeat = RepeatMode::One;
        app.now_playing = Some(video("x"));

        let result = app.advance_queue();

        assert_eq!(result.unwrap().id, "x");
        assert_eq!(app.now_playing.as_ref().unwrap().id, "x");
    }

    #[test]
    fn test_prev_track() {
        let mut app = App::new();
        app.history.push(video("prev"));
        app.now_playing = Some(video("current"));

        let result = app.prev_track();

        assert_eq!(result.unwrap().id, "prev");
        assert_eq!(app.queue[0].id, "current");
    }

    fn video(id: &str) -> VideoResult {
        VideoResult {
            id: id.to_string(),
            title: id.to_string(),
            channel: "ch".to_string(),
            duration_secs: 60,
            published_at: String::new(),
        }
    }
}
