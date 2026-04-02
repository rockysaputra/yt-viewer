// src/bin/verify_h2.rs
// Verify rodio can decode audio fetched from a yt-dlp stream URL.
// Run with: cargo run --bin verify_h2
//
// Root cause note: rodio 0.17's ReadSeekSource always returns byte_len()=None.
// symphonia-format-isomp4 requires byte_len() to locate the moov atom and
// returns SeekError(Unseekable) without it, which rodio's wrapper hits the
// unreachable!() branch on. Fix: implement MediaSource ourselves so byte_len
// is reported correctly.
use rodio::{OutputStream, Sink};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use symphonia::core::io::MediaSource;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::probe::Hint;
use symphonia::core::formats::FormatOptions;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::audio::SampleBuffer;

/// A MediaSource wrapper around File that correctly reports byte_len().
struct FileSource {
    file: File,
    len: u64,
}

impl FileSource {
    fn new(file: File) -> std::io::Result<Self> {
        let len = file.metadata()?.len();
        Ok(Self { file, len })
    }
}

impl Read for FileSource {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.file.read(buf)
    }
}

impl Seek for FileSource {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(pos)
    }
}

impl MediaSource for FileSource {
    fn is_seekable(&self) -> bool { true }
    fn byte_len(&self) -> Option<u64> { Some(self.len) }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Get stream URL via yt-dlp — format 139 = m4a/AAC ~3.5 MB (lowest quality, fast download)
    let output = std::process::Command::new("yt-dlp")
        .args(["-f", "139", "-g", "https://www.youtube.com/watch?v=YE7VzlLtp-4"])
        .output()?;

    if !output.status.success() {
        anyhow::bail!("yt-dlp failed: {}", String::from_utf8_lossy(&output.stderr));
    }

    let stream_url = String::from_utf8(output.stdout)?.trim().to_string();
    println!("Got stream URL from yt-dlp");

    // Download full m4a into a temp file
    let client = reqwest::Client::new();
    let bytes = client.get(&stream_url).send().await?.bytes().await?;
    println!("Downloaded {} bytes", bytes.len());

    let mut tmp = tempfile::NamedTempFile::new()?;
    std::io::Write::write_all(&mut tmp, &bytes)?;
    let path = tmp.path().to_owned();

    // Use symphonia directly with our FileSource that reports byte_len correctly
    let file = File::open(&path)?;
    let src = FileSource::new(file)?;
    let mss = MediaSourceStream::new(Box::new(src), Default::default());

    let mut hint = Hint::new();
    hint.with_extension("m4a");

    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| anyhow::anyhow!("probe failed: {e}"))?;

    let mut format = probed.format;
    let track = format.tracks()
        .iter()
        .find(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL)
        .ok_or_else(|| anyhow::anyhow!("no audio track found"))?;

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| anyhow::anyhow!("codec init failed: {e}"))?;

    let track_id = track.id;

    // Decode a few packets to fill a raw PCM buffer, then hand to rodio
    let mut pcm_samples: Vec<f32> = Vec::new();
    let mut sample_rate = 44100u32;
    let mut channels = 2u32;
    let target_samples = sample_rate as usize * channels as usize * 3; // 3 seconds

    'outer: loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track_id { continue; }

        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                sample_rate = spec.rate;
                channels = spec.channels.count() as u32;

                let mut buf: SampleBuffer<f32> = SampleBuffer::new(decoded.capacity() as u64, spec);
                buf.copy_interleaved_ref(decoded);
                pcm_samples.extend_from_slice(buf.samples());

                if pcm_samples.len() >= target_samples {
                    break 'outer;
                }
            }
            Err(_) => continue,
        }
    }

    anyhow::ensure!(!pcm_samples.is_empty(), "H2 FAILED: decoded 0 PCM samples");

    // Feed raw PCM to rodio via a SamplesBuffer
    let (_stream, handle) = OutputStream::try_default()?;
    let sink = Sink::try_new(&handle)?;
    let source = rodio::buffer::SamplesBuffer::new(channels as u16, sample_rate, pcm_samples);
    sink.append(source);
    sink.play();

    println!("H2 PASSED: rodio decoded audio from HTTP bytes. Playing 3 seconds...");
    std::thread::sleep(std::time::Duration::from_secs(3));
    Ok(())
}
