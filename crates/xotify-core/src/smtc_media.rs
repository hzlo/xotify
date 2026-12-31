use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use tokio::sync::mpsc;

use crate::model::{CoreSignal, MediaCommand};

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::time::Duration;
    use windows::{
        Media::Control::{
            GlobalSystemMediaTransportControlsSession,
            GlobalSystemMediaTransportControlsSessionManager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus,
        },
        Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
    };

    use crate::{
        config::now_ms,
        model::{ActivateTarget, MediaSnapshot, NotificationEvent, ToastSource, ToastUrgency},
    };

    fn friendly_media_app(app_id: &str) -> String {
        let low = app_id.to_ascii_lowercase();
        if low.contains("echo") {
            "EchoMusic".into()
        } else if low.contains("cloudmusic") {
            "网易云音乐".into()
        } else if low.contains("qqmusic") {
            "QQ 音乐".into()
        } else if low.contains("spotify") {
            "Spotify".into()
        } else if low.contains("applemusic") {
            "Apple Music".into()
        } else if low.contains("chrome") {
            "Chrome 媒体".into()
        } else if low.contains("msedge") || low.contains("edge") {
            "Edge 媒体".into()
        } else if app_id.is_empty() {
            "媒体播放".into()
        } else {
            let base = app_id.rsplit(['\\', '/']).next().unwrap_or(app_id);
            base.strip_suffix(".exe")
                .or_else(|| base.strip_suffix(".EXE"))
                .unwrap_or(base)
                .chars()
                .take(22)
                .collect()
        }
    }

    fn read_session(session: &GlobalSystemMediaTransportControlsSession) -> Option<MediaSnapshot> {
        let props = session
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| pollster::block_on(op).ok())?;
        let title = props.Title().ok()?.to_string_lossy().trim().to_string();
        if title.is_empty() {
            return None;
        }
        let artist = props
            .Artist()
            .map(|s| s.to_string_lossy().trim().to_string())
            .unwrap_or_default();
        let album = props
            .AlbumTitle()
            .map(|s| s.to_string_lossy().trim().to_string())
            .unwrap_or_default();
        let is_playing = session
            .GetPlaybackInfo()
            .and_then(|p| p.PlaybackStatus())
            .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            .unwrap_or(false);
        let raw_app = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();

        // Read SMTC timeline (100-nanosecond ticks -> milliseconds)
        let (mut position_ms, duration_ms) = session
            .GetTimelineProperties()
            .ok()
            .map(|tl| {
                let pos = tl
                    .Position()
                    .map(|t| (t.Duration.max(0) / 10_000) as u64)
                    .unwrap_or(0);
                let end = tl
                    .EndTime()
                    .map(|t| (t.Duration.max(0) / 10_000) as u64)
                    .unwrap_or(0);
                // Extrapolate elapsed time since LastUpdatedTime when playing
                let adjusted_pos = if is_playing {
                    if let Ok(lut) = tl.LastUpdatedTime() {
                        // Windows FILETIME epoch (1601-01-01) -> Unix epoch (1970-01-01)
                        const EPOCH_DIFF_100NS: i64 = 116_444_736_000_000_000;
                        let lut_unix_ms = (lut.UniversalTime - EPOCH_DIFF_100NS) / 10_000;
                        let delta = now_ms().saturating_sub(lut_unix_ms);
                        if (0..300_000).contains(&delta) {
                            pos.saturating_add(delta as u64)
                        } else {
                            pos
                        }
                    } else {
                        pos
                    }
                } else {
                    pos
                };
                (
                    if end > 0 { adjusted_pos.min(end) } else { adjusted_pos },
                    end,
                )
            })
            .unwrap_or((0, 0));

        if duration_ms > 0 && position_ms > duration_ms {
            position_ms = duration_ms;
        }

        Some(MediaSnapshot {
            app_name: friendly_media_app(&raw_app),
            title,
            artist,
            album,
            is_playing,
            position_ms,
            duration_ms,
            updated_at_ms: now_ms(),
        })
    }

    fn emit_transient_toast(tx: &mpsc::UnboundedSender<CoreSignal>, snap: MediaSnapshot) {
        let body = if !snap.artist.is_empty() && !snap.album.is_empty() {
            format!("{} · {}", snap.artist, snap.album)
        } else if !snap.artist.is_empty() {
            snap.artist.clone()
        } else {
            snap.album.clone()
        };
        let ev = NotificationEvent {
            id: format!("media-{}", now_ms()),
            source: ToastSource::Media,
            group_key: Some("media:now".into()),
            app_name: snap.app_name.clone(),
            app_id: None,
            badge_text: Some(if snap.is_playing { "播放中" } else { "已暂停" }.into()),
            title: snap.title.clone(),
            body,
            urgency: ToastUrgency::Normal,
            ttl_ms: None,
            created_at_ms: now_ms(),
            activate_target: ActivateTarget::None,
            media: Some(snap),
            win_toast_id: None,
            dismiss_only: false,
        };
        let _ = tx.send(CoreSignal::Toast(ev));
    }

    pub fn spawn_media_watcher(
        tx: mpsc::UnboundedSender<CoreSignal>,
        mut cmd_rx: mpsc::UnboundedReceiver<MediaCommand>,
        enabled: Arc<AtomicBool>,
        pin_media: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
    ) {
        std::thread::Builder::new()
            .name("xotify-smtc".into())
            .spawn(move || {
                let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .ok()
                    .and_then(|op| pollster::block_on(op).ok());

                let mut last_key: Option<String> = None;
                let mut last_playing: Option<bool> = None;
                let mut last_pos_ms: u64 = 0;
                let mut had_live = false;
                let mut initialized = false;
                let mut last_pin = pin_media.load(Ordering::Relaxed);

                while !stop.load(Ordering::Relaxed) {
                    let pin_now = pin_media.load(Ordering::Relaxed);
                    let pin_toggled = pin_now != last_pin;
                    last_pin = pin_now;

                    if !pin_now && had_live {
                        let _ = tx.send(CoreSignal::MediaLive(None));
                        had_live = false;
                    }

                    let mut force_emit = pin_toggled && pin_now;
                    let mut user_cmd = false;
                    while let Ok(cmd) = cmd_rx.try_recv() {
                        user_cmd = true;
                        if let Some(ref mgr) = manager {
                            if let Ok(session) = mgr.GetCurrentSession() {
                                match cmd {
                                    MediaCommand::PlayPause => {
                                        if let Ok(op) = session.TryTogglePlayPauseAsync() {
                                            let _ = pollster::block_on(op);
                                        }
                                        force_emit = true;
                                    }
                                    MediaCommand::Next => {
                                        if let Ok(op) = session.TrySkipNextAsync() {
                                            let _ = pollster::block_on(op);
                                        }
                                        force_emit = true;
                                    }
                                    MediaCommand::Previous => {
                                        if let Ok(op) = session.TrySkipPreviousAsync() {
                                            let _ = pollster::block_on(op);
                                        }
                                        force_emit = true;
                                    }
                                    MediaCommand::PeekCurrent => {
                                        force_emit = true;
                                    }
                                    MediaCommand::SeekToMs(ms) => {
                                        let ticks = (ms as i64).saturating_mul(10_000);
                                        if let Ok(op) = session.TryChangePlaybackPositionAsync(ticks)
                                        {
                                            let _ = pollster::block_on(op);
                                        }
                                        force_emit = true;
                                    }
                                }
                            }
                        }
                    }

                    if user_cmd {
                        std::thread::sleep(Duration::from_millis(120));
                    }

                    if enabled.load(Ordering::Relaxed) || force_emit {
                        let mut found = None;
                        if let Some(ref mgr) = manager {
                            if let Ok(session) = mgr.GetCurrentSession() {
                                found = read_session(&session);
                            }
                        }

                        if let Some(snap) = found {
                            let key = snap.track_key();
                            let track_changed = last_key.as_deref() != Some(key.as_str());
                            let play_changed = last_playing != Some(snap.is_playing);
                            // Detect user seeking in the player (> 1.6s jump from expected position)
                            let pos_jumped = snap.position_ms.abs_diff(last_pos_ms) > 1_800;

                            last_key = Some(key);
                            last_playing = Some(snap.is_playing);
                            last_pos_ms = snap.position_ms;

                            if pin_now {
                                if !had_live
                                    || force_emit
                                    || track_changed
                                    || play_changed
                                    || pos_jumped
                                {
                                    let _ = tx.send(CoreSignal::MediaLive(Some(snap)));
                                    had_live = true;
                                }
                            } else if force_emit || (initialized && track_changed && snap.is_playing)
                            {
                                emit_transient_toast(&tx, snap);
                            }
                        } else {
                            last_key = None;
                            last_playing = None;
                            last_pos_ms = 0;
                            if had_live {
                                let _ = tx.send(CoreSignal::MediaLive(None));
                                had_live = false;
                            }
                        }
                        initialized = true;
                    } else if had_live {
                        let _ = tx.send(CoreSignal::MediaLive(None));
                        had_live = false;
                    }

                    std::thread::sleep(Duration::from_millis(450));
                }

                if hr.is_ok() {
                    unsafe { CoUninitialize() };
                }
            })
            .ok();
    }
}

#[cfg(windows)]
pub use win_impl::spawn_media_watcher;

#[cfg(not(windows))]
pub fn spawn_media_watcher(
    _tx: mpsc::UnboundedSender<CoreSignal>,
    _cmd_rx: mpsc::UnboundedReceiver<MediaCommand>,
    _enabled: Arc<AtomicBool>,
    _pin_media: Arc<AtomicBool>,
    _stop: Arc<AtomicBool>,
) {
}
