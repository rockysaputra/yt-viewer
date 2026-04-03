/// Events from all actors → App state loop
#[derive(Debug)]
pub enum AppEvent {
    // Raw key event — main loop maps this to actions based on focus
    Key(crossterm::event::KeyCode, crossterm::event::KeyModifiers),

    // Network events
    SearchResults(Vec<crate::youtube::VideoResult>),
    StreamUrl(String),
    NetworkError(String),

    // Audio events
    TrackEnded,
}

/// Commands sent to the Audio actor
#[derive(Debug)]
pub enum AudioCommand {
    Play(String),
    Pause,
    Resume,
    Seek(i64),
    SetVolume(f32),
    Skip,  // stop current track, stay ready for next Play
    Stop,  // quit audio actor entirely
}

#[derive(Debug, Clone, PartialEq)]
pub enum RepeatMode {
    Off,
    One,
    All,
}

impl RepeatMode {
    pub fn next(&self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::One,
            RepeatMode::One => RepeatMode::All,
            RepeatMode::All => RepeatMode::Off,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_repeat_mode_cycle() {
        let mode = RepeatMode::Off;
        let next = mode.next();
        assert!(matches!(next, RepeatMode::One));
        let next = next.next();
        assert!(matches!(next, RepeatMode::All));
        let next = next.next();
        assert!(matches!(next, RepeatMode::Off));
    }
}
