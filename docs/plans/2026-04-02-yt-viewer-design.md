# yt-viewer Design — Rust CLI YouTube Audio Player

**Date:** 2026-04-02  
**Status:** Approved

## Motivation

Browser-based YouTube is RAM-heavy. This project builds a lightweight, audio-only YouTube player that runs entirely in the terminal, written in Rust.

## Requirements

- Search YouTube by keyword OR play by URL/video ID
- Audio-only playback (no video window)
- Full TUI interface (like cmus/spotify-tui)
- YouTube Data API v3 for search
- `rustube` for stream extraction, `yt-dlp` as fallback
- Full playback controls: play/pause, seek, volume, next/prev, queue, shuffle, repeat

## Architecture

Event-driven, three async actors communicating via `tokio::sync::mpsc` channels. A central `App` state struct is owned by the render loop; actors send events to mutate it.

```
┌─────────────┐     Event      ┌─────────────┐
│ Input Actor │ ─────────────► │             │
├─────────────┤                │  App State  │  ──► ratatui render
│Network Actor│ ─────────────► │  (main loop)│
├─────────────┤  PlaybackEvent │             │
│ Audio Actor │ ─────────────► │             │
└─────────────┘                └─────────────┘
```

## Components

### Input Actor
Reads crossterm key events, maps to `AppEvent` enum (Search, PlaySelected, Pause, Skip, VolumeUp, NextTrack, etc.)

### Network Actor
Handles two jobs:
1. YouTube Data API v3 search (`reqwest` + JSON) → returns `Vec<VideoResult>`
2. Stream URL extraction: tries `rustube` first, falls back to `yt-dlp` subprocess if it fails

### Audio Actor
Owns a `rodio::Sink`. Receives `AudioCommand` (Play(url), Pause, Resume, Seek, SetVolume, Skip). Emits `TrackEnded` events so the main loop can advance the queue.

### App State
Holds: search results, queue (`VecDeque<Video>`), now-playing, playback position (polled via tick), volume, shuffle/repeat flags.

## TUI Layout

```
┌─ Search ──────────────────────────────────┐
│ > [search input]                          │
├─ Results ─────────────────────────────────┤
│   1. Video title        [3:42]  channel   │
│ ► 2. Video title        [5:11]  channel   │
├─ Queue ───────────────────────────────────┤
│   next up: ...                            │
├─ Now Playing ─────────────────────────────┤
│  ♪ Title — Channel   [1:23 / 3:42]  🔊 80%│
│  [=========>                    ]         │
│  [p]ause  [n]ext  [q]ueue  [s]huffle [r]epeat
└───────────────────────────────────────────┘
```

## Playback Controls

| Key | Action |
|-----|--------|
| `p` / `Space` | Play/Pause |
| `←` / `→` | Seek ±10s |
| `n` / `b` | Next / Previous |
| `+` / `-` | Volume |
| `a` | Add to queue |
| `s` | Toggle shuffle |
| `r` | Toggle repeat (off/one/all) |
| `/` | Focus search |
| `q` | Quit |

## Data Flow: Play a Video

1. User searches → Network Actor calls YouTube API → results rendered
2. User selects → Network Actor calls `rustube` for audio stream URL (fallback: `yt-dlp`)
3. URL sent to Audio Actor → `rodio` begins streaming
4. Audio Actor emits position ticks → progress bar updates
5. `TrackEnded` → App auto-advances queue (respecting shuffle/repeat)

## Error Handling

- API key missing → clear error panel, prompt to set `YOUTUBE_API_KEY` env var
- `rustube` fails → silent fallback to `yt-dlp`; if both fail → error shown in TUI, queue advances
- Network timeout → retry once, then error

## Crate Stack

| Purpose | Crate |
|---------|-------|
| TUI | `ratatui` + `crossterm` |
| Async | `tokio` |
| HTTP | `reqwest` |
| YouTube extraction | `rustube` (+ `yt-dlp` fallback via `std::process::Command`) |
| Audio | `rodio` |
| Config | `dirs` + `serde`/`toml` for API key storage |

## Hypotheses

**Hypothesis 1:** IF `rustube` is used to fetch a YouTube video's stream info, THEN it will correctly expose an audio-only adaptive stream (opus/aac) separate from the video stream, allowing us to avoid downloading video data entirely.

*Verification:* Write a small standalone test that calls `rustube` on a known video ID and asserts that at least one `Stream` with `includes_video_track = false` is returned.

**Hypothesis 2:** IF we pass an HTTP URL (the audio stream URL) to `rodio` via `rodio::Decoder`, THEN it will correctly stream and decode the audio without requiring the full file to be buffered in memory first.

*Verification:* Write a spike that fetches a `rustube` audio stream URL and passes it to `rodio` via a streaming HTTP reader (`reqwest` byte stream wrapped in a `Read` impl); measure memory usage vs. file size.
