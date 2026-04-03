use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize, Default)]
pub struct QuotaState {
    pub date: String,  // "YYYY-MM-DD"
    pub count: u32,
}

impl QuotaState {
    fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("yt-viewer")
            .join("quota.toml")
    }

    pub fn load() -> Self {
        let today = today_str();
        let path = Self::path();
        let state: QuotaState = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();
        // reset if it's a new day
        if state.date != today {
            QuotaState { date: today, count: 0 }
        } else {
            state
        }
    }

    pub fn increment(&mut self) {
        self.date = today_str();
        self.count += 1;
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, toml::to_string(self).unwrap_or_default());
    }
}

fn today_str() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = secs / 86400;
    // epoch day → rough YYYY-MM-DD (good enough for daily reset logic)
    let y400 = days / 146097;
    let rem = days % 146097;
    let y100 = (rem / 36524).min(3);
    let rem = rem - y100 * 36524;
    let y4 = rem / 1461;
    let rem = rem % 1461;
    let y1 = (rem / 365).min(3);
    let rem = rem - y1 * 365;
    let year = y400 * 400 + y100 * 100 + y4 * 4 + y1 + 1970;
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let months = [31u64, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut day = rem + 1;
    let mut month = 1u64;
    for m in months {
        if day <= m { break; }
        day -= m;
        month += 1;
    }
    format!("{year}-{month:02}-{day:02}")
}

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
        let content = std::fs::read_to_string(&path).with_context(|| {
            format!(
                "Config not found at {:?}. Set YOUTUBE_API_KEY env var or create config.",
                path
            )
        })?;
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
