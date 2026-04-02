use crate::events::{AppEvent, AudioCommand};
use rodio::{OutputStream, Sink, buffer::SamplesBuffer};
use std::io::Read;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

type ChildHandle = Arc<Mutex<Option<std::process::Child>>>;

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
    let (_stream, stream_handle) = match OutputStream::try_default() {
        Ok(v) => v,
        Err(e) => { eprintln!("Audio init failed: {e}"); return; }
    };
    let sink = Arc::new(match Sink::try_new(&stream_handle) {
        Ok(s) => s,
        Err(e) => { eprintln!("Sink init failed: {e}"); return; }
    });
    let current_child: ChildHandle = Arc::new(Mutex::new(None));

    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            AudioCommand::Play(url) => {
                kill_child(&current_child);
                sink.stop();
                sink.play();

                let child_ref = current_child.clone();
                let sink_ref = sink.clone();
                let tx = event_tx.clone();

                tokio::task::spawn_blocking(move || {
                    stream_via_ffmpeg(&url, &sink_ref, child_ref, tx);
                });
            }
            AudioCommand::Pause => sink.pause(),
            AudioCommand::Resume => sink.play(),
            AudioCommand::SetVolume(v) => sink.set_volume(v),
            AudioCommand::Seek(_) => {}
            AudioCommand::Stop => {
                kill_child(&current_child);
                sink.stop();
                break;
            }
        }
    }
}

fn kill_child(child: &ChildHandle) {
    if let Some(mut c) = child.lock().unwrap().take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// Pipe audio URL through ffmpeg → raw PCM → rodio sink, chunk by chunk.
/// Audio starts playing within ~1 second regardless of file size.
fn stream_via_ffmpeg(
    url: &str,
    sink: &Arc<Sink>,
    child_ref: ChildHandle,
    event_tx: mpsc::Sender<AppEvent>,
) {
    let mut child = match std::process::Command::new("ffmpeg")
        .args([
            "-i", url,
            "-f", "s16le",      // signed 16-bit little-endian PCM
            "-ar", "44100",     // 44100 Hz
            "-ac", "2",         // stereo
            "-loglevel", "quiet",
            "pipe:1",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = event_tx.blocking_send(AppEvent::NetworkError(
                format!("ffmpeg not found or failed to start: {e}"),
            ));
            return;
        }
    };

    let stdout = child.stdout.take().expect("ffmpeg stdout");
    *child_ref.lock().unwrap() = Some(child);

    // 16KB ≈ 46ms of stereo 44100Hz i16 audio — small enough for low latency
    let mut reader = std::io::BufReader::new(stdout);
    let mut buf = [0u8; 16384];

    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let samples: Vec<f32> = buf[..n]
                    .chunks_exact(2)
                    .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
                    .collect();
                sink.append(SamplesBuffer::new(2, 44100, samples));
            }
            Err(_) => break, // process was killed (Stop/Skip)
        }
    }

    // Clean up
    if let Some(mut c) = child_ref.lock().unwrap().take() {
        let _ = c.kill();
        let _ = c.wait();
    }

    let _ = event_tx.blocking_send(AppEvent::TrackEnded);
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
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
}
