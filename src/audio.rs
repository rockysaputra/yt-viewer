use crate::events::{AppEvent, AudioCommand};
use rodio::{OutputStream, Sink};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use tokio::sync::mpsc;

/// MediaSource wrapper around File that correctly reports byte_len.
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
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// Spawn the audio actor in a dedicated OS thread (rodio's OutputStream is !Send).
pub fn spawn_audio_thread(
    cmd_rx: mpsc::Receiver<AudioCommand>,
    event_tx: mpsc::Sender<AppEvent>,
) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("audio runtime");
        rt.block_on(run_audio_actor(cmd_rx, event_tx));
    });
}

async fn run_audio_actor(
    mut cmd_rx: mpsc::Receiver<AudioCommand>,
    event_tx: mpsc::Sender<AppEvent>,
) {
    // OutputStream is !Send — kept entirely within this thread's runtime.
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
                let tx = event_tx.clone();
                match fetch_and_play(&url, &sink).await {
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("Playback error: {e}");
                        let _ = tx.send(AppEvent::NetworkError(e.to_string())).await;
                    }
                }
            }
            AudioCommand::Pause => sink.pause(),
            AudioCommand::Resume => sink.play(),
            AudioCommand::SetVolume(v) => sink.set_volume(v),
            AudioCommand::Seek(_delta) => {
                // Seeking not supported on downloaded sources in this MVP
            }
            AudioCommand::Stop => {
                sink.stop();
                break;
            }
        }

        if sink.empty() && !sink.is_paused() {
            let _ = event_tx.send(AppEvent::TrackEnded).await;
        }
    }
}

async fn fetch_and_play(url: &str, sink: &Sink) -> anyhow::Result<()> {
    // Download audio to a temp file
    let bytes = reqwest::get(url).await?.bytes().await?;

    let mut tmp = tempfile::NamedTempFile::new()?;
    tmp.write_all(&bytes)?;
    let path = tmp.path().to_owned();

    // Decode with symphonia — auto-detect format from content (no hardcoded hint)
    let file = File::open(&path)?;
    let src = FileSource::new(file)?;
    let mss = MediaSourceStream::new(Box::new(src), Default::default());

    // Try to extract extension hint from URL path (e.g. .m4a, .webm, .opus)
    let mut hint = Hint::new();
    if let Some(ext) = url.split('?').next().and_then(|p| p.rsplit('.').next()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| anyhow::anyhow!("probe failed: {e}"))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL)
        .ok_or_else(|| anyhow::anyhow!("no audio track found"))?;

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| anyhow::anyhow!("codec init failed: {e}"))?;

    let track_id = track.id;
    let mut pcm_samples: Vec<f32> = Vec::new();
    let mut sample_rate = 44100u32;
    let mut channels = 2u32;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                sample_rate = spec.rate;
                channels = spec.channels.count() as u32;
                let mut buf: SampleBuffer<f32> =
                    SampleBuffer::new(decoded.capacity() as u64, spec);
                buf.copy_interleaved_ref(decoded);
                pcm_samples.extend_from_slice(buf.samples());
            }
            Err(_) => continue,
        }
    }

    anyhow::ensure!(!pcm_samples.is_empty(), "Decoded 0 PCM samples");

    let source =
        rodio::buffer::SamplesBuffer::new(channels as u16, sample_rate, pcm_samples);
    sink.append(source);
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
        spawn_audio_thread(cmd_rx, event_tx);
        cmd_tx.send(AudioCommand::Stop).await.unwrap();
        drop(cmd_tx);
        // Give the thread time to exit cleanly
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}
