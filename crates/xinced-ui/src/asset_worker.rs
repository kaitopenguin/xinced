use crate::assets::{prepare_track_assets_cpu, PreparedTrackAssets};
use crate::lyrics::{load_lyrics_for_track_meta, ParsedLyrics};
use crate::theme::{LyricsBlurLevel, ThemeId};
use std::sync::mpsc;
use std::thread;

#[derive(Clone, Debug)]
pub struct AssetRequest {
    pub track_id: u32,
    pub audio_path: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub theme: ThemeId,
    pub blur_level: LyricsBlurLevel,
    pub is_prewarm: bool,
}

pub struct PreparedTrackPayload {
    pub track_id: u32,
    pub theme: ThemeId,
    pub blur_level: LyricsBlurLevel,
    pub assets: PreparedTrackAssets,
    pub lyrics: Option<ParsedLyrics>,
}

/// Asynchronous asset preparation worker running on a dedicated OS thread.
/// Decodes cover art, generates rounded-corner SDF masks & StackBlur backdrops,
/// and parses LRC/TTML/embedded lyrics off the 60fps UI thread.
pub struct AssetWorker {
    tx: mpsc::Sender<AssetRequest>,
    rx: mpsc::Receiver<PreparedTrackPayload>,
    ready_cache: Vec<PreparedTrackPayload>,
    in_flight_active: Option<u32>,
    in_flight_prewarm: Option<u32>,
}

impl AssetWorker {
    pub fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<AssetRequest>();
        let (res_tx, res_rx) = mpsc::channel::<PreparedTrackPayload>();

        let _ = thread::Builder::new()
            .name("xinced-asset-worker".to_string())
            .spawn(move || {
                while let Ok(first_req) = req_rx.recv() {
                    // Coalesce rapid skips: keep the newest active request, or newest prewarm if no active request queued
                    let mut chosen = first_req;
                    while let Ok(next_req) = req_rx.try_recv() {
                        if !next_req.is_prewarm || chosen.is_prewarm {
                            chosen = next_req;
                        }
                    }

                    let assets = prepare_track_assets_cpu(
                        chosen.track_id,
                        &chosen.audio_path,
                        chosen.theme,
                        chosen.blur_level,
                    );
                    let lyrics = load_lyrics_for_track_meta(
                        &chosen.audio_path,
                        chosen.title.as_deref(),
                        chosen.artist.as_deref(),
                    )
                    .ok();

                    let payload = PreparedTrackPayload {
                        track_id: chosen.track_id,
                        theme: chosen.theme,
                        blur_level: chosen.blur_level,
                        assets,
                        lyrics,
                    };
                    if res_tx.send(payload).is_err() {
                        break;
                    }
                }
            });

        Self {
            tx: req_tx,
            rx: res_rx,
            ready_cache: Vec::with_capacity(2),
            in_flight_active: None,
            in_flight_prewarm: None,
        }
    }

    pub fn poll(&mut self) {
        while let Ok(payload) = self.rx.try_recv() {
            if self.in_flight_active == Some(payload.track_id) {
                self.in_flight_active = None;
            }
            if self.in_flight_prewarm == Some(payload.track_id) {
                self.in_flight_prewarm = None;
            }
            self.ready_cache.retain(|p| p.track_id != payload.track_id);
            if self.ready_cache.len() >= 2 {
                self.ready_cache.remove(0);
            }
            self.ready_cache.push(payload);
        }
    }

    pub fn has_ready(&self, track_id: u32, theme: ThemeId, blur_level: LyricsBlurLevel) -> bool {
        self.ready_cache
            .iter()
            .any(|p| p.track_id == track_id && p.theme == theme && p.blur_level == blur_level)
    }

    pub fn request_track(&mut self, req: AssetRequest) {
        self.poll();
        if self.has_ready(req.track_id, req.theme, req.blur_level) {
            return;
        }
        if req.is_prewarm {
            if self.in_flight_prewarm == Some(req.track_id)
                || self.in_flight_active == Some(req.track_id)
            {
                return;
            }
            self.in_flight_prewarm = Some(req.track_id);
        } else {
            if self.in_flight_active == Some(req.track_id) {
                return;
            }
            self.in_flight_active = Some(req.track_id);
        }
        let _ = self.tx.send(req);
    }

    pub fn take_ready(&mut self, track_id: u32) -> Option<PreparedTrackPayload> {
        self.poll();
        if let Some(pos) = self.ready_cache.iter().position(|p| p.track_id == track_id) {
            Some(self.ready_cache.remove(pos))
        } else {
            None
        }
    }
}
