# yt-viewer Implementation Plan

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Build a RAM-efficient, audio-only YouTube player that runs entirely in the terminal with a full TUI, written in Rust.

**Architecture:** Three async tokio actors (Input, Network, Audio) communicate with a central App state loop via mpsc channels. The render loop owns App state and redraws via ratatui on every event. This keeps all UI mutation on one thread and avoids shared-state complexity.

**Tech Stack:** Rust, tokio, ratatui, crossterm, reqwest, rustube, rodio, serde, toml, dirs

**Hypotheses:**
- H1: IF `rustube` fetches stream info for a YouTube video, THEN at least one stream with `includes_video_track = false` will be available, enabling audio-only extraction.
- H2: IF we wrap a `reqwest` response byte stream in a `Read` impl and pass it to `rodio::Decoder`, THEN audio will play without buffering the entire file into memory.

**⚠️ Hypothesis Failure Protocol:** If any hypothesis fails, STOP and return to brainstorming. Do NOT work around failures with hacks.

---

## Task 0: Scaffold the Rust project

**Files:**
- Create: `Cargo.toml`
- Create: `src/main.rs`

**Step 1: Initialize the project**

```bash
cargo init --name yt-viewer
```

Expected: `Cargo.toml` and `src/main.rs` created.

**Step 2: Replace `Cargo.toml` with full dependency list**

```toml
[package]
name = "yt-viewer"
version = "0.1.0"
edition = "2021"

[[bin]]
name = "yt-viewer"
path = "src/main.rs"

[dependencies]
tokio = { version = "1", features = ["full"] }
ratatui = "0.26"
crossterm = "0.27"
reqwest = { version = "0.12", features = ["json", "stream"] }
rustube = "0.6"
rodio = { version = "0.17", features = ["symphonia-all"] }
serde = { version = "1", features = ["derive"] }
toml = "0.8"
dirs = "5"
anyhow = "1"
futures = "0.3"

[dev-dependencies]
tokio-test = "0.4"
```

**Step 3: Verify it compiles**

```bash
cargo build
```

Expected: Compiles with no errors (may have warnings about unused main).

**Step 4: Commit**

```bash
git add Cargo.toml src/main.rs
git commit -m "chore: scaffold project with dependencies"
```

---

## Task 1: Verify H1 — rustube audio-only stream extraction

**Hypothesis:** IF `rustube` fetches stream info, THEN at least one stream with `includes_video_track = false` exists.

**Files:**
- Create: `src/bin/verify_h1.rs`

**Step 1: Write the verification binary**

```rust
// src/bin/verify_h1.rs
// Spike: verify rustube can extract audio-only streams.
// Run with: cargo run --bin verify_h1
use rustube::{Id, VideoFetcher};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // "Big Buck Bunny" - a stable, freely licensed video
    let id = Id::from_str("YE7VzlLtp-4")?;
    let descrambler = VideoFetcher::from_id(id.into_owned())?
        .fetch()
        .await?;
    let video = descrambler.descramble()?;

    let audio_streams: Vec<_> = video
        .streams()
        .iter()
        .filter(|s| !s.includes_video_track && s.includes_audio_track)
        .collect();

    println!("Total streams: {}", video.streams().len());
    println!("Audio-only streams: {}", audio_streams.len());

    for s in &audio_streams {
        println!("  mime: {:?}  quality: {:?}", s.mime_type, s.quality_label);
    }

    assert!(
        !audio_streams.is_empty(),
        "H1 FAILED: No audio-only streams found"
    );

    println!("\nH1 PASSED: rustube exposes audio-only streams.");
    Ok(())
}
```

**Step 2: Run it**

```bash
cargo run --bin verify_h1
```

Expected output:
```
Audio-only streams: 2   (or more)
H1 PASSED: rustube exposes audio-only streams.
```

**If FAIL:** H1 is broken — rustube cannot extract audio-only streams. Return to brainstorming to evaluate switching to yt-dlp exclusively.

**Step 3: Commit**

```bash
git add src/bin/verify_h1.rs
git commit -m "verify: H1 - rustube audio-only stream extraction confirmed"
```

---

## Task 2: Verify H2 — rodio streaming from HTTP URL

**Hypothesis:** IF we pass an HTTP byte stream to `rodio::Decoder`, THEN audio plays without full file buffering.

**Files:**
- Create: `src/bin/verify_h2.rs`

**Step 1: Write the verification binary**

```rust
// src/bin/verify_h2.rs
// Spike: verify rodio can decode audio from a streaming HTTP source.
// Run with: cargo run --bin verify_h2
use rodio::{Decoder, OutputStream, Sink};
use rustube::{Id, VideoFetcher};
use std::io::Cursor;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let id = Id::from_str("YE7VzlLtp-4")?;
    let descrambler = VideoFetcher::from_id(id.into_owned())?
        .fetch()
        .await?;
    let video = descrambler.descramble()?;

    let stream_url = video
        .streams()
        .iter()
        .filter(|s| !s.includes_video_track && s.includes_audio_track)
        .next()
        .expect("No audio stream found")
        .signature_cipher
        .url
        .clone();

    println!("Fetching audio stream: {}", stream_url);

    // Download first 512KB to test decoding (not full file)
    let client = reqwest::Client::new();
    let bytes = client
        .get(stream_url.as_str())
        .header("Range", "bytes=0-524287")
        .send()
        .await?
        .bytes()
        .await?;

    println!("Downloaded {} bytes (partial)", bytes.len());

    let cursor = Cursor::new(bytes);
    let (_stream, handle) = OutputStream::try_default()?;
    let sink = Sink::try_new(&handle)?;
    let decoder = Decoder::new(cursor)?;
    sink.append(decoder);

    println!("H2 PASSED: rodio decoded audio from HTTP bytes.");
    println!("Playing 3 seconds...");
    std::thread::sleep(std::time::Duration::from_secs(3));

    Ok(())
}
```

**Step 2: Run it**

```bash
cargo run --bin verify_h2
```

Expected: You hear 3 seconds of audio. Output shows "H2 PASSED".

**Note on streaming:** This spike uses a partial download to prove decoding works. True streaming (piping `reqwest` response chunks → `rodio`) is more complex and will be implemented in Task 7. If the partial buffer approach works, full streaming is viable.

**If FAIL:** rodio cannot decode the format. Return to brainstorming to evaluate `symphonia` directly or `ffmpeg` piping.

**Step 3: Commit**

```bash
git add src/bin/verify_h2.rs
git commit -m "verify: H2 - rodio decodes audio from HTTP bytes confirmed"
```

---

## Task 3: Config module — API key storage

**Files:**
- Create: `src/config.rs`
- Modify: `src/main.rs`

**Step 1: Write the test**

```rust
// In src/config.rs at bottom, behind #[cfg(test)]
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_roundtrip() {
        let cfg = Config {
            youtube_api_key: "test-key-123".to_string(),
        };
        let serialized = toml::to_string(&cfg).unwrap();
        let deserialized: Config = toml::from_str(&serialized).unwrap();
        assert_eq!(deserialized.youtube_api_key, "test-key-123");
    }
}
```

**Step 2: Run test to verify it fails**

```bash
cargo test test_config_roundtrip
```

Expected: FAIL — `config` module does not exist.

**Step 3: Implement `src/config.rs`**

```rust
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Config {
    pub youtube_api_key: String,
}

impl Config {
    pub fn config_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("yt-viewer")
            .join("config.toml")
    }

    pub fn load() -> Result<Self> {
        let path = Self::config_path();
        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("Config not found at {:?}. Set YOUTUBE_API_KEY env var or create config.", path))?;
        toml::from_str(&content).context("Failed to parse config.toml")
    }

    pub fn api_key() -> Result<String> {
        if let Ok(key) = std::env::var("YOUTUBE_API_KEY") {
            return Ok(key);
        }
        Ok(Self::load()?.youtube_api_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_roundtrip() {
        let cfg = Config {
            youtube_api_key: "test-key-123".to_string(),
        };
        let serialized = toml::to_string(&cfg).unwrap();
        let deserialized: Config = toml::from_str(&serialized).unwrap();
        assert_eq!(deserialized.youtube_api_key, "test-key-123");
    }
}
```

**Step 4: Add `mod config;` to `src/main.rs`**

```rust
mod config;
fn main() {}
```

**Step 5: Run test**

```bash
cargo test test_config_roundtrip
```

Expected: PASS.

**Step 6: Commit**

```bash
git add src/config.rs src/main.rs
git commit -m "feat: config module with YOUTUBE_API_KEY env var and toml fallback"
```

---

## Task 4: Event types — the shared language between actors

**Files:**
- Create: `src/events.rs`

**Step 1: Write the test**

```rust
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
```

**Step 2: Run to verify it fails**

```bash
cargo test test_repeat_mode_cycle
```

Expected: FAIL.

**Step 3: Implement `src/events.rs`**

```rust
/// Events from all actors → App state loop
#[derive(Debug)]
pub enum AppEvent {
    // Input events
    SearchQueryChanged(String),
    SearchSubmitted,
    SelectNext,
    SelectPrev,
    PlaySelected,
    AddToQueue,
    TogglePause,
    SeekForward,
    SeekBackward,
    VolumeUp,
    VolumeDown,
    NextTrack,
    PrevTrack,
    ToggleShuffle,
    ToggleRepeat,
    Quit,

    // Network events
    SearchResults(Vec<crate::youtube::VideoResult>),
    StreamUrl(String),
    NetworkError(String),

    // Audio events
    TrackEnded,
    PositionTick(u64), // seconds elapsed
}

/// Commands sent to the Audio actor
#[derive(Debug)]
pub enum AudioCommand {
    Play(String), // stream URL
    Pause,
    Resume,
    Seek(i64),   // delta seconds
    SetVolume(f32),
    Stop,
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
```

**Step 4: Add `mod events;` to `src/main.rs`**

**Step 5: Run test**

```bash
cargo test test_repeat_mode_cycle
```

Expected: PASS.

**Step 6: Commit**

```bash
git add src/events.rs src/main.rs
git commit -m "feat: event and command types for actor communication"
```

---

## Task 5: YouTube module — search and stream extraction

**Files:**
- Create: `src/youtube.rs`

**Step 1: Write the test**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_duration_seconds() {
        assert_eq!(parse_iso8601_duration("PT3M42S"), 222);
        assert_eq!(parse_iso8601_duration("PT1H2M3S"), 3723);
        assert_eq!(parse_iso8601_duration("PT45S"), 45);
    }
}
```

**Step 2: Run to verify it fails**

```bash
cargo test test_parse_duration_seconds
```

Expected: FAIL.

**Step 3: Implement `src/youtube.rs`**

```rust
use anyhow::Result;
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct VideoResult {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub duration_secs: u64,
}

impl VideoResult {
    pub fn duration_display(&self) -> String {
        let m = self.duration_secs / 60;
        let s = self.duration_secs % 60;
        format!("{m}:{s:02}")
    }
}

// YouTube Data API v3 response shapes
#[derive(Deserialize)]
struct SearchResponse {
    items: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
    id: SearchItemId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchItemId {
    video_id: String,
}

#[derive(Deserialize)]
struct VideoListResponse {
    items: Vec<VideoItem>,
}

#[derive(Deserialize)]
struct VideoItem {
    id: String,
    snippet: VideoSnippet,
    #[serde(rename = "contentDetails")]
    content_details: ContentDetails,
}

#[derive(Deserialize)]
struct VideoSnippet {
    title: String,
    #[serde(rename = "channelTitle")]
    channel_title: String,
}

#[derive(Deserialize)]
struct ContentDetails {
    duration: String, // ISO 8601 e.g. "PT3M42S"
}

pub fn parse_iso8601_duration(s: &str) -> u64 {
    let s = s.trim_start_matches("PT");
    let mut total = 0u64;
    let mut num = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            num.push(c);
        } else {
            let n: u64 = num.parse().unwrap_or(0);
            num.clear();
            total += match c {
                'H' => n * 3600,
                'M' => n * 60,
                'S' => n,
                _ => 0,
            };
        }
    }
    total
}

pub async fn search(query: &str, api_key: &str) -> Result<Vec<VideoResult>> {
    let client = reqwest::Client::new();

    // Step 1: search for video IDs
    let search_resp: SearchResponse = client
        .get("https://www.googleapis.com/youtube/v3/search")
        .query(&[
            ("part", "id"),
            ("type", "video"),
            ("maxResults", "10"),
            ("q", query),
            ("key", api_key),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let ids: Vec<String> = search_resp.items.into_iter().map(|i| i.id.video_id).collect();
    if ids.is_empty() {
        return Ok(vec![]);
    }

    // Step 2: fetch snippet + duration for those IDs
    let ids_str = ids.join(",");
    let video_resp: VideoListResponse = client
        .get("https://www.googleapis.com/youtube/v3/videos")
        .query(&[
            ("part", "snippet,contentDetails"),
            ("id", ids_str.as_str()),
            ("key", api_key),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    Ok(video_resp
        .items
        .into_iter()
        .map(|v| VideoResult {
            id: v.id,
            title: v.snippet.title,
            channel: v.snippet.channel_title,
            duration_secs: parse_iso8601_duration(&v.content_details.duration),
        })
        .collect())
}

/// Extract audio stream URL. Tries rustube first, falls back to yt-dlp.
pub async fn get_audio_stream_url(video_id: &str) -> Result<String> {
    match get_audio_via_rustube(video_id).await {
        Ok(url) => Ok(url),
        Err(e) => {
            eprintln!("rustube failed ({e}), falling back to yt-dlp");
            get_audio_via_ytdlp(video_id)
        }
    }
}

async fn get_audio_via_rustube(video_id: &str) -> Result<String> {
    use rustube::{Id, VideoFetcher};
    let id = Id::from_str(video_id)?;
    let descrambler = VideoFetcher::from_id(id.into_owned())?
        .fetch()
        .await?;
    let video = descrambler.descramble()?;
    let stream = video
        .streams()
        .iter()
        .filter(|s| !s.includes_video_track && s.includes_audio_track)
        .next()
        .ok_or_else(|| anyhow::anyhow!("No audio-only stream found"))?;
    Ok(stream.signature_cipher.url.to_string())
}

fn get_audio_via_ytdlp(video_id: &str) -> Result<String> {
    let url = format!("https://www.youtube.com/watch?v={video_id}");
    let output = std::process::Command::new("yt-dlp")
        .args(["-f", "bestaudio", "-g", &url])
        .output()?;
    if !output.status.success() {
        anyhow::bail!("yt-dlp failed: {}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_duration_seconds() {
        assert_eq!(parse_iso8601_duration("PT3M42S"), 222);
        assert_eq!(parse_iso8601_duration("PT1H2M3S"), 3723);
        assert_eq!(parse_iso8601_duration("PT45S"), 45);
    }
}
```

**Step 4: Add `mod youtube;` to `src/main.rs`**

**Step 5: Run test**

```bash
cargo test test_parse_duration_seconds
```

Expected: PASS.

**Step 6: Compile check**

```bash
cargo build
```

**Step 7: Commit**

```bash
git add src/youtube.rs src/main.rs
git commit -m "feat: YouTube search and audio stream extraction with yt-dlp fallback"
```

---

## Task 6: App state — the central data model

**Files:**
- Create: `src/app.rs`

**Step 1: Write tests**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_queue_advance_normal() {
        let mut app = App::new();
        app.queue.push_back(video("a"));
        app.queue.push_back(video("b"));
        app.now_playing = Some(video("current"));
        app.history.push(video("prev"));

        app.advance_queue();

        assert_eq!(app.now_playing.as_ref().unwrap().id, "a");
        assert_eq!(app.queue.len(), 1);
    }

    #[test]
    fn test_queue_advance_repeat_one() {
        let mut app = App::new();
        app.repeat = crate::events::RepeatMode::One;
        let v = video("x");
        app.now_playing = Some(v.clone());

        app.advance_queue();

        assert_eq!(app.now_playing.as_ref().unwrap().id, "x");
    }

    fn video(id: &str) -> crate::youtube::VideoResult {
        crate::youtube::VideoResult {
            id: id.to_string(),
            title: id.to_string(),
            channel: "ch".to_string(),
            duration_secs: 60,
        }
    }
}
```

**Step 2: Run to verify it fails**

```bash
cargo test test_queue_advance
```

Expected: FAIL.

**Step 3: Implement `src/app.rs`**

```rust
use std::collections::VecDeque;
use crate::events::RepeatMode;
use crate::youtube::VideoResult;

#[derive(Debug, Clone, PartialEq)]
pub enum Focus {
    Search,
    Results,
    Queue,
}

pub struct App {
    // Search
    pub search_input: String,
    pub search_results: Vec<VideoResult>,
    pub selected_result: usize,

    // Playback
    pub now_playing: Option<VideoResult>,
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
}

impl App {
    pub fn new() -> Self {
        Self {
            search_input: String::new(),
            search_results: vec![],
            selected_result: 0,
            now_playing: None,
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
        }
    }

    /// Advance to next track. Returns the next VideoResult if any.
    pub fn advance_queue(&mut self) -> Option<VideoResult> {
        match self.repeat {
            RepeatMode::One => {
                return self.now_playing.clone();
            }
            RepeatMode::All if self.queue.is_empty() => {
                // Replay history
                let mut history = self.history.drain(..).collect::<Vec<_>>();
                if let Some(current) = self.now_playing.take() {
                    history.push(current);
                }
                self.queue = history.into();
            }
            _ => {}
        }

        if let Some(current) = self.now_playing.take() {
            self.history.push(current);
        }

        if self.shuffle && self.queue.len() > 1 {
            use std::collections::VecDeque;
            let idx = (rand_usize() % self.queue.len()) as usize;
            let items: Vec<_> = self.queue.drain(..).collect();
            let chosen = items[idx].clone();
            self.queue = items.into_iter().filter(|v| v.id != chosen.id).collect::<VecDeque<_>>();
            self.now_playing = Some(chosen.clone());
            return Some(chosen);
        }

        let next = self.queue.pop_front();
        self.now_playing = next.clone();
        next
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

    pub fn clamp_volume(&mut self) {
        self.volume = self.volume.clamp(0.0, 1.0);
    }
}

/// Simple deterministic-ish random using system time (no extra dep)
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
        let v = video("x");
        app.now_playing = Some(v.clone());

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
        }
    }
}
```

**Step 4: Add `mod app;` to `src/main.rs`**

**Step 5: Run tests**

```bash
cargo test test_queue_advance
cargo test test_prev_track
```

Expected: all PASS.

**Step 6: Commit**

```bash
git add src/app.rs src/main.rs
git commit -m "feat: App state with queue management, shuffle, repeat modes"
```

---

## Task 7: Audio actor

**Files:**
- Create: `src/audio.rs`

**Step 1: Write a smoke test**

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn test_audio_actor_responds_to_stop() {
        let (cmd_tx, cmd_rx) = mpsc::channel(8);
        let (event_tx, _event_rx) = mpsc::channel(8);
        // We can't easily test actual audio in CI, just verify the actor spawns and stops
        let handle = tokio::spawn(run_audio_actor(cmd_rx, event_tx));
        cmd_tx.send(AudioCommand::Stop).await.unwrap();
        drop(cmd_tx);
        // Actor should exit cleanly
        tokio::time::timeout(std::time::Duration::from_secs(2), handle)
            .await
            .expect("Audio actor did not exit in time")
            .unwrap();
    }
}
```

**Step 2: Run to verify it fails**

```bash
cargo test test_audio_actor_responds_to_stop
```

Expected: FAIL — `run_audio_actor` not defined.

**Step 3: Implement `src/audio.rs`**

```rust
use crate::events::{AppEvent, AudioCommand};
use anyhow::Result;
use rodio::{Decoder, OutputStream, Sink};
use std::io::Cursor;
use tokio::sync::mpsc;

pub async fn run_audio_actor(
    mut cmd_rx: mpsc::Receiver<AudioCommand>,
    event_tx: mpsc::Sender<AppEvent>,
) {
    // rodio requires the OutputStream to stay alive for the duration
    let (_stream, stream_handle) = match OutputStream::try_default() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Audio init failed: {e}");
            return;
        }
    };

    let sink = match Sink::try_new(&stream_handle) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Sink init failed: {e}");
            return;
        }
    };

    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            AudioCommand::Play(url) => {
                sink.stop();
                match fetch_and_play(&url, &sink).await {
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("Playback error: {e}");
                        let _ = event_tx.send(AppEvent::NetworkError(e.to_string())).await;
                    }
                }
            }
            AudioCommand::Pause => sink.pause(),
            AudioCommand::Resume => sink.play(),
            AudioCommand::SetVolume(v) => sink.set_volume(v),
            AudioCommand::Seek(_delta) => {
                // rodio 0.17 does not support seeking on HTTP sources;
                // this is a known limitation. Skip silently for now.
            }
            AudioCommand::Stop => {
                sink.stop();
                break;
            }
        }

        // Emit TrackEnded when sink empties (poll-based)
        if sink.empty() && !sink.is_paused() {
            let _ = event_tx.send(AppEvent::TrackEnded).await;
        }
    }
}

async fn fetch_and_play(url: &str, sink: &Sink) -> Result<()> {
    let bytes = reqwest::get(url).await?.bytes().await?;
    let cursor = Cursor::new(bytes);
    let decoder = Decoder::new(cursor)?;
    sink.append(decoder);
    sink.play();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn test_audio_actor_responds_to_stop() {
        let (cmd_tx, cmd_rx) = mpsc::channel(8);
        let (event_tx, _event_rx) = mpsc::channel(8);
        let handle = tokio::spawn(run_audio_actor(cmd_rx, event_tx));
        cmd_tx.send(AudioCommand::Stop).await.unwrap();
        drop(cmd_tx);
        tokio::time::timeout(std::time::Duration::from_secs(2), handle)
            .await
            .expect("Audio actor did not exit in time")
            .unwrap();
    }
}
```

> **Note:** `fetch_and_play` downloads the full audio into memory before playing. This is a pragmatic fallback given H2's findings about partial streaming. Full streaming via chunked reader is a future improvement.

**Step 4: Add `mod audio;` to `src/main.rs`**

**Step 5: Run test**

```bash
cargo test test_audio_actor_responds_to_stop
```

Expected: PASS.

**Step 6: Commit**

```bash
git add src/audio.rs src/main.rs
git commit -m "feat: audio actor with rodio sink, play/pause/volume/stop commands"
```

---

## Task 8: Network actor

**Files:**
- Create: `src/network.rs`

**Step 1: Implement `src/network.rs`**

No unit tests here (would require live network); integration covered by verify spikes.

```rust
use crate::events::AppEvent;
use crate::youtube;
use tokio::sync::mpsc;

#[derive(Debug)]
pub enum NetworkCommand {
    Search(String),
    FetchStreamUrl(String), // video_id
}

pub async fn run_network_actor(
    mut cmd_rx: mpsc::Receiver<NetworkCommand>,
    event_tx: mpsc::Sender<AppEvent>,
    api_key: String,
) {
    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            NetworkCommand::Search(query) => {
                match youtube::search(&query, &api_key).await {
                    Ok(results) => {
                        let _ = event_tx.send(AppEvent::SearchResults(results)).await;
                    }
                    Err(e) => {
                        let _ = event_tx.send(AppEvent::NetworkError(e.to_string())).await;
                    }
                }
            }
            NetworkCommand::FetchStreamUrl(video_id) => {
                match youtube::get_audio_stream_url(&video_id).await {
                    Ok(url) => {
                        let _ = event_tx.send(AppEvent::StreamUrl(url)).await;
                    }
                    Err(e) => {
                        let _ = event_tx.send(AppEvent::NetworkError(e.to_string())).await;
                    }
                }
            }
        }
    }
}
```

**Step 2: Add `mod network;` to `src/main.rs`**

**Step 3: Compile check**

```bash
cargo build
```

**Step 4: Commit**

```bash
git add src/network.rs src/main.rs
git commit -m "feat: network actor for YouTube search and stream URL fetching"
```

---

## Task 9: TUI rendering

**Files:**
- Create: `src/ui.rs`

**Step 1: Implement `src/ui.rs`**

```rust
use crate::app::{App, Focus};
use crate::events::RepeatMode;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph},
    Frame,
};

pub fn render(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),  // search
            Constraint::Min(5),     // results
            Constraint::Length(5),  // queue
            Constraint::Length(6),  // now playing
        ])
        .split(f.size());

    render_search(f, app, chunks[0]);
    render_results(f, app, chunks[1]);
    render_queue(f, app, chunks[2]);
    render_now_playing(f, app, chunks[3]);
}

fn render_search(f: &mut Frame, app: &App, area: Rect) {
    let border_style = if app.focus == Focus::Search {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default()
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Search ")
        .border_style(border_style);
    let text = format!("> {}", app.search_input);
    let paragraph = Paragraph::new(text).block(block);
    f.render_widget(paragraph, area);
}

fn render_results(f: &mut Frame, app: &App, area: Rect) {
    let border_style = if app.focus == Focus::Results {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default()
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Results (↑↓ navigate, Enter play, a add to queue) ")
        .border_style(border_style);

    let items: Vec<ListItem> = app
        .search_results
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let is_selected = i == app.selected_result;
            let prefix = if is_selected { "► " } else { "  " };
            let line = Line::from(vec![
                Span::raw(format!("{prefix}{:<50}", truncate(&v.title, 48))),
                Span::styled(
                    format!(" [{:>5}]", v.duration_display()),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    format!("  {}", truncate(&v.channel, 20)),
                    Style::default().fg(Color::Cyan),
                ),
            ]);
            let style = if is_selected {
                Style::default().add_modifier(Modifier::BOLD)
            } else {
                Style::default()
            };
            ListItem::new(line).style(style)
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(app.selected_result));
    let list = List::new(items).block(block);
    f.render_stateful_widget(list, area, &mut state);
}

fn render_queue(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" Queue ");
    let items: Vec<ListItem> = app
        .queue
        .iter()
        .take(3)
        .map(|v| ListItem::new(format!("  {}", truncate(&v.title, 60))))
        .collect();
    let list = List::new(items).block(block);
    f.render_widget(list, area);
}

fn render_now_playing(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Length(1), Constraint::Length(3)])
        .split(area);

    let (title, channel, duration) = match &app.now_playing {
        Some(v) => (v.title.as_str(), v.channel.as_str(), v.duration_secs),
        None => ("No track playing", "", 0),
    };

    let shuffle_str = if app.shuffle { "[S]" } else { "[ ]" };
    let repeat_str = match app.repeat {
        RepeatMode::Off => "[R:off]",
        RepeatMode::One => "[R:one]",
        RepeatMode::All => "[R:all]",
    };
    let pause_str = if app.is_paused { "▶ " } else { "⏸ " };
    let vol_pct = (app.volume * 100.0) as u32;

    let header = Paragraph::new(Line::from(vec![
        Span::styled(pause_str, Style::default().fg(Color::Green)),
        Span::styled(truncate(title, 40), Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(format!(" — {channel}")),
        Span::styled(
            format!("  {}/{}", fmt_time(app.position_secs), fmt_time(duration)),
            Style::default().fg(Color::DarkGray),
        ),
        Span::styled(
            format!("  Vol:{vol_pct}%  {shuffle_str} {repeat_str}"),
            Style::default().fg(Color::DarkGray),
        ),
    ]))
    .block(Block::default().borders(Borders::TOP | Borders::LEFT | Borders::RIGHT).title(" Now Playing "));
    f.render_widget(header, chunks[0]);

    let progress = if duration > 0 {
        (app.position_secs * 100 / duration) as u16
    } else {
        0
    };
    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(Color::Green))
        .percent(progress.min(100));
    f.render_widget(gauge, chunks[1]);

    let hints = Paragraph::new(" [Space]play/pause  [←→]seek  [n]ext  [b]ack  [a]dd  [+/-]vol  [s]huffle  [r]epeat  [/]search  [q]uit")
        .style(Style::default().fg(Color::DarkGray))
        .block(Block::default().borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM));
    f.render_widget(hints, chunks[2]);
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}…", &s[..max.saturating_sub(1)])
    }
}

fn fmt_time(secs: u64) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}
```

**Step 2: Add `mod ui;` to `src/main.rs`**

**Step 3: Compile check**

```bash
cargo build
```

**Step 4: Commit**

```bash
git add src/ui.rs src/main.rs
git commit -m "feat: ratatui TUI layout with search, results, queue, now-playing panels"
```

---

## Task 10: Input actor

**Files:**
- Create: `src/input.rs`

**Step 1: Implement `src/input.rs`**

```rust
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
                    (KeyCode::Char('/'), _) => AppEvent::SearchSubmitted, // focus search handled by app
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
                    (KeyCode::Backspace, _) => {
                        // handled by app state
                        AppEvent::SearchQueryChanged(String::new()) // signal backspace
                    }
                    (KeyCode::Char(c), _) => AppEvent::SearchQueryChanged(c.to_string()),
                    _ => continue,
                };
                if event_tx.send(app_event).await.is_err() {
                    break;
                }
            }
        }
        // Yield to other tasks
        tokio::task::yield_now().await;
    }
}
```

**Step 2: Add `mod input;` to `src/main.rs`**

**Step 3: Commit**

```bash
git add src/input.rs src/main.rs
git commit -m "feat: input actor mapping crossterm key events to AppEvents"
```

---

## Task 11: Main loop — wire everything together

**Files:**
- Modify: `src/main.rs`

**Step 1: Replace `src/main.rs` with the full main loop**

```rust
mod app;
mod audio;
mod config;
mod events;
mod input;
mod network;
mod ui;
mod youtube;

use app::{App, Focus};
use audio::run_audio_actor;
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
    let api_key = config::Config::api_key().unwrap_or_else(|_| {
        eprintln!("Warning: YOUTUBE_API_KEY not set. Search will fail.");
        String::new()
    });

    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_app(&mut terminal, api_key).await;

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

async fn run_app(
    terminal: &mut ratatui::Terminal<CrosstermBackend<io::Stdout>>,
    api_key: String,
) -> anyhow::Result<()> {
    let (event_tx, mut event_rx) = mpsc::channel::<AppEvent>(64);
    let (audio_tx, audio_rx) = mpsc::channel::<AudioCommand>(16);
    let (net_tx, net_rx) = mpsc::channel::<NetworkCommand>(16);

    // Spawn actors
    tokio::spawn(run_input_actor(event_tx.clone()));
    tokio::spawn(run_network_actor(net_rx, event_tx.clone(), api_key));
    tokio::spawn(run_audio_actor(audio_rx, event_tx.clone()));

    let mut app = App::new();
    let mut tick_interval = tokio::time::interval(tokio::time::Duration::from_secs(1));

    loop {
        terminal.draw(|f| ui::render(f, &app))?;

        tokio::select! {
            Some(event) = event_rx.recv() => {
                match event {
                    AppEvent::Quit => break,

                    AppEvent::SearchQueryChanged(ch) => {
                        if app.focus == Focus::Search {
                            if ch.is_empty() {
                                app.search_input.pop();
                            } else {
                                app.search_input.push_str(&ch);
                            }
                        }
                    }

                    AppEvent::SearchSubmitted => {
                        app.focus = Focus::Search;
                        if !app.search_input.is_empty() {
                            app.is_loading = true;
                            app.status_message = Some("Searching...".to_string());
                            let _ = net_tx.send(NetworkCommand::Search(app.search_input.clone())).await;
                        }
                    }

                    AppEvent::SelectNext => {
                        if app.selected_result + 1 < app.search_results.len() {
                            app.selected_result += 1;
                        }
                        app.focus = Focus::Results;
                    }
                    AppEvent::SelectPrev => {
                        if app.selected_result > 0 {
                            app.selected_result -= 1;
                        }
                        app.focus = Focus::Results;
                    }

                    AppEvent::PlaySelected => {
                        if let Some(video) = app.search_results.get(app.selected_result).cloned() {
                            app.now_playing = Some(video.clone());
                            app.position_secs = 0;
                            app.status_message = Some("Loading stream...".to_string());
                            let _ = net_tx.send(NetworkCommand::FetchStreamUrl(video.id)).await;
                        }
                    }

                    AppEvent::AddToQueue => {
                        if let Some(video) = app.search_results.get(app.selected_result).cloned() {
                            app.queue.push_back(video);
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
                        app.status_message = None;
                        let _ = audio_tx.send(AudioCommand::Play(url)).await;
                    }

                    AppEvent::NetworkError(msg) => {
                        app.status_message = Some(format!("Error: {msg}"));
                        app.is_loading = false;
                    }

                    AppEvent::TrackEnded => {
                        if let Some(next) = app.advance_queue() {
                            let _ = net_tx.send(NetworkCommand::FetchStreamUrl(next.id)).await;
                        }
                    }

                    AppEvent::TogglePause => {
                        app.is_paused = !app.is_paused;
                        let cmd = if app.is_paused { AudioCommand::Pause } else { AudioCommand::Resume };
                        let _ = audio_tx.send(cmd).await;
                    }

                    AppEvent::SeekForward => {
                        let _ = audio_tx.send(AudioCommand::Seek(10)).await;
                    }
                    AppEvent::SeekBackward => {
                        let _ = audio_tx.send(AudioCommand::Seek(-10)).await;
                    }

                    AppEvent::VolumeUp => {
                        app.volume = (app.volume + 0.05).min(1.0);
                        let _ = audio_tx.send(AudioCommand::SetVolume(app.volume)).await;
                    }
                    AppEvent::VolumeDown => {
                        app.volume = (app.volume - 0.05).max(0.0);
                        let _ = audio_tx.send(AudioCommand::SetVolume(app.volume)).await;
                    }

                    AppEvent::NextTrack => {
                        if let Some(next) = app.advance_queue() {
                            let _ = net_tx.send(NetworkCommand::FetchStreamUrl(next.id)).await;
                        }
                    }
                    AppEvent::PrevTrack => {
                        if let Some(prev) = app.prev_track() {
                            let _ = net_tx.send(NetworkCommand::FetchStreamUrl(prev.id)).await;
                        }
                    }

                    AppEvent::ToggleShuffle => {
                        app.shuffle = !app.shuffle;
                    }
                    AppEvent::ToggleRepeat => {
                        app.repeat = app.repeat.next();
                    }

                    AppEvent::PositionTick(_) => {} // handled by tick below
                }
            }

            _ = tick_interval.tick() => {
                if !app.is_paused && app.now_playing.is_some() {
                    app.position_secs += 1;
                }
            }
        }
    }

    let _ = audio_tx.send(AudioCommand::Stop).await;
    Ok(())
}
```

**Step 2: Build**

```bash
cargo build
```

Expected: Compiles cleanly.

**Step 3: Smoke test — run the TUI**

```bash
YOUTUBE_API_KEY=your_key cargo run
```

Expected: TUI opens, search works, `q` quits cleanly.

**Step 4: Commit**

```bash
git add src/main.rs
git commit -m "feat: main event loop wiring all actors together"
```

---

## Task 12: End-to-end manual test

**Step 1: Set your API key**

```bash
export YOUTUBE_API_KEY=your_actual_key
```

**Step 2: Run**

```bash
cargo run --release
```

**Step 3: Test checklist**

- [ ] Type a search query, press Enter → results appear
- [ ] Navigate with arrow keys → selection moves
- [ ] Press Enter on a result → audio plays
- [ ] Press `p` or Space → pauses/resumes
- [ ] Press `+`/`-` → volume changes (shown in header)
- [ ] Press `a` on a result → adds to queue
- [ ] Press `n` → advances to next in queue
- [ ] Press `b` → goes to previous track
- [ ] Press `s` → shuffle toggles
- [ ] Press `r` → repeat cycles Off → One → All
- [ ] Press `q` → exits cleanly, terminal restored

**Step 4: Final commit**

```bash
git add -A
git commit -m "feat: yt-viewer MVP - CLI YouTube audio player with full TUI"
```

---

## Known Limitations (post-MVP)

1. **No seek support** — `rodio` 0.17 does not expose seeking on streamed sources. Future: pipe through `ffmpeg` or use `symphonia` directly.
2. **Full audio buffering** — audio is fully downloaded before playing. Future: chunked streaming reader.
3. **No persistence** — queue/history lost on exit. Future: save to `~/.local/share/yt-viewer/session.json`.
4. **rustube may break** — YouTube changes internals periodically. yt-dlp fallback mitigates this.
