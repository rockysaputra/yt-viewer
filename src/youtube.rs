use anyhow::Result;
use serde::Deserialize;

#[derive(Debug, Clone)]
pub struct VideoResult {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub duration_secs: u64,
    pub published_at: String, // "YYYY-MM-DD"
}

impl VideoResult {
    pub fn duration_display(&self) -> String {
        let m = self.duration_secs / 60;
        let s = self.duration_secs % 60;
        format!("{m}:{s:02}")
    }
}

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
    video_id: Option<String>,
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
    #[serde(rename = "publishedAt", default)]
    published_at: String, // "2024-01-15T10:30:00Z"
}

#[derive(Deserialize)]
struct ContentDetails {
    duration: String,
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

    let raw_search = client
        .get("https://www.googleapis.com/youtube/v3/search")
        .query(&[
            ("part", "id"),
            ("type", "video"),
            ("maxResults", "25"),
            ("order","viewCount"),
            ("q", query),
            ("key", api_key),
        ])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;

    let search_resp: SearchResponse = serde_json::from_str(&raw_search)
        .map_err(|e| anyhow::anyhow!("Search JSON parse error: {e}\nRaw: {raw_search}"))?;

    let ids: Vec<String> = search_resp
        .items
        .into_iter()
        .filter_map(|i| i.id.video_id)
        .collect();

    if ids.is_empty() {
        return Ok(vec![]);
    }

    let ids_str = ids.join(",");
    let raw = client
        .get("https://www.googleapis.com/youtube/v3/videos")
        .query(&[
            ("part", "snippet,contentDetails"),
            ("id", ids_str.as_str()),
            ("key", api_key),
        ])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;

    let video_resp: VideoListResponse = serde_json::from_str(&raw)
        .map_err(|e| anyhow::anyhow!("JSON parse error: {e}\nRaw response: {raw}"))?;

    Ok(video_resp
        .items
        .into_iter()
        .map(|v| VideoResult {
            id: v.id,
            title: v.snippet.title,
            channel: v.snippet.channel_title,
            duration_secs: parse_iso8601_duration(&v.content_details.duration),
            published_at: v.snippet.published_at.get(..10).unwrap_or("").to_string(),
        })
        .collect())
}


/// Extract audio stream URL via yt-dlp.
pub fn get_audio_stream_url(video_id: &str) -> Result<String> {
    let url = format!("https://www.youtube.com/watch?v={video_id}");
    let output = std::process::Command::new("yt-dlp")
        .args(["-f", "bestaudio[ext=m4a]/bestaudio", "-g", &url])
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
