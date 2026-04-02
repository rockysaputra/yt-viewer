use crate::events::AppEvent;
use crate::youtube;
use tokio::sync::mpsc;

#[derive(Debug)]
pub enum NetworkCommand {
    Search(String),
    FetchStreamUrl(String),
    FetchRelated { channel: String, title: String },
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
            NetworkCommand::FetchRelated { channel, title } => {
                let result = tokio::task::spawn_blocking(move || {
                    youtube::get_related(&channel, &title)
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!("spawn_blocking failed: {e}")));

                match result {
                    Ok(results) => {
                        let _ = event_tx.send(AppEvent::RelatedVideos(results)).await;
                    }
                    Err(e) => {
                        let _ = event_tx.send(AppEvent::NetworkError(e.to_string())).await;
                    }
                }
            }
            NetworkCommand::FetchStreamUrl(video_id) => {
                // yt-dlp is blocking, run in spawn_blocking to not block the runtime
                let result = tokio::task::spawn_blocking(move || {
                    youtube::get_audio_stream_url(&video_id)
                })
                .await
                .unwrap_or_else(|e| Err(anyhow::anyhow!("spawn_blocking failed: {e}")));

                match result {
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
