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
