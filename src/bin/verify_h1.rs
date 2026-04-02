// src/bin/verify_h1.rs
// Verify yt-dlp can extract audio stream URLs.
// Run with: cargo run --bin verify_h1
fn main() -> anyhow::Result<()> {
    let url = "https://www.youtube.com/watch?v=YE7VzlLtp-4";
    let output = std::process::Command::new("yt-dlp")
        .args(["-f", "bestaudio", "-g", url])
        .output()?;

    if !output.status.success() {
        anyhow::bail!("yt-dlp failed: {}", String::from_utf8_lossy(&output.stderr));
    }

    let stream_url = String::from_utf8(output.stdout)?.trim().to_string();
    assert!(!stream_url.is_empty(), "H1 FAILED: yt-dlp returned empty URL");
    assert!(stream_url.starts_with("https://"), "H1 FAILED: not a valid URL: {stream_url}");

    println!("H1 PASSED: yt-dlp extracted audio stream URL.");
    println!("URL preview: {}...", &stream_url[..80.min(stream_url.len())]);
    Ok(())
}
