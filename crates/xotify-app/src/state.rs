use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};

use tokio::sync::mpsc;
use xotify_core::{
    agy_watch, config, im_flash, lyrics,
    model::{
        ActivateTarget, AgentLivePhase, AgentLiveSnapshot, AppConfig, BlockSizePreset, CoreSignal,
        CornerStyle, DockExpandMode, HistoryItem, LyricLine, LyricsColorMode, LyricsDisplayMode,
        LyricsTrack, MediaCommand, MediaSnapshot, NotificationEvent, ThemeMode, ToastPosition,
        ToastSource, ToastUrgency, WinToastAccessState,
    },
    pipe_server, smtc_media, win_toast,
};

use crate::{theme::BlockMetrics, win_overlay};

#[derive(Debug, Clone)]
pub struct ActiveToast {
    pub event: NotificationEvent,
    pub count: u32,
    pub total_ttl_secs: f64,
    pub remaining_secs: f64,
    pub paused: bool,
    pub last_tick: Instant,
}

impl ActiveToast {
    pub fn is_sticky(&self) -> bool {
        self.total_ttl_secs <= 0.0
    }

    pub fn ttl_ratio(&self) -> f32 {
        if self.total_ttl_secs > 0.0 {
            (self.remaining_secs / self.total_ttl_secs).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone)]
pub struct LiveMedia {
    pub snapshot: MediaSnapshot,
    pub synced_at: Instant,
    pub track_key: String,
    pub lyrics: Option<LyricsTrack>,
    pub lyrics_loading: bool,
    pub hidden_until_next_track: bool,
}

impl LiveMedia {
    pub fn current_position_ms_f64(&self) -> f64 {
        let base = self.snapshot.position_ms as f64;
        let pos = if self.snapshot.is_playing {
            base + self.synced_at.elapsed().as_secs_f64() * 1000.0
        } else {
            base
        };
        if self.snapshot.duration_ms > 0 {
            pos.min(self.snapshot.duration_ms as f64)
        } else {
            pos
        }
    }

    pub fn progress_ratio(&self) -> f32 {
        if self.snapshot.duration_ms == 0 {
            return 0.0;
        }
        (self.current_position_ms_f64() / self.snapshot.duration_ms as f64).clamp(0.0, 1.0) as f32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerTab {
    History,
    Sources,
    Appearance,
    Typography,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoKind {
    AgyRunning,
    AgyDone,
    Media,
    WinToast,
    WeChat,
    DingTalk,
    XonError,
}

pub struct SourceFlags {
    pub win_toast: Arc<AtomicBool>,
    pub antigravity: Arc<AtomicBool>,
    pub media: Arc<AtomicBool>,
    pub wechat: Arc<AtomicBool>,
    pub dingtalk: Arc<AtomicBool>,
    pub xon_pipe: Arc<AtomicBool>,
    pub pin_media: Arc<AtomicBool>,
    pub pin_agent: Arc<AtomicBool>,
    pub stop: Arc<AtomicBool>,
}

impl SourceFlags {
    fn from_config(cfg: &AppConfig) -> Self {
        Self {
            win_toast: Arc::new(AtomicBool::new(cfg.sources.win_toast)),
            antigravity: Arc::new(AtomicBool::new(cfg.sources.antigravity)),
            media: Arc::new(AtomicBool::new(cfg.sources.media)),
            wechat: Arc::new(AtomicBool::new(cfg.sources.wechat)),
            dingtalk: Arc::new(AtomicBool::new(cfg.sources.dingtalk)),
            xon_pipe: Arc::new(AtomicBool::new(cfg.sources.xon_pipe)),
            pin_media: Arc::new(AtomicBool::new(cfg.pin_media)),
            pin_agent: Arc::new(AtomicBool::new(cfg.pin_agent)),
            stop: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn sync(&self, cfg: &AppConfig) {
        self.win_toast.store(cfg.sources.win_toast, Ordering::Relaxed);
        self.antigravity.store(cfg.sources.antigravity, Ordering::Relaxed);
        self.media.store(cfg.sources.media, Ordering::Relaxed);
        self.wechat.store(cfg.sources.wechat, Ordering::Relaxed);
        self.dingtalk.store(cfg.sources.dingtalk, Ordering::Relaxed);
        self.xon_pipe.store(cfg.sources.xon_pipe, Ordering::Relaxed);
        self.pin_media.store(cfg.pin_media, Ordering::Relaxed);
        self.pin_agent.store(cfg.pin_agent, Ordering::Relaxed);
    }
}

pub struct XotifyState {
    pub config: AppConfig,
    /// Layer 1: Ephemeral event notifications (never crowded by live dock items).
    pub active: Vec<ActiveToast>,
    /// Layer 2: Superordinate bottom Live Dock — active music player & synced lyrics.
    pub live_media: Option<LiveMedia>,
    /// Layer 2: Superordinate bottom Live Dock — active Antigravity task(s), auto-clears when idle.
    pub live_agent: Option<AgentLiveSnapshot>,
    pub media_hover_expanded: bool,
    pub agent_hover_expanded: bool,
    pub history: Vec<HistoryItem>,
    pub cards_hidden: bool,
    pub suppressed_by_fullscreen: bool,
    pub auto_start_enabled: bool,
    pub drawer_open: bool,
    pub drawer_tab: DrawerTab,
    pub history_filter: Option<ToastSource>,
    pub stage_hwnd: isize,
    pub drawer_hwnd: isize,
    pub win_toast_status: Arc<Mutex<WinToastAccessState>>,
    pub flags: SourceFlags,
    pub signal_tx: mpsc::UnboundedSender<CoreSignal>,
    pub media_cmd_tx: mpsc::UnboundedSender<MediaCommand>,
    _runtime: tokio::runtime::Runtime,
    demo_counter: usize,
}

impl XotifyState {
    pub fn new(signal_tx: mpsc::UnboundedSender<CoreSignal>) -> Self {
        let cfg = config::load_config();
        let history = config::load_history();
        let flags = SourceFlags::from_config(&cfg);
        let win_toast_status = Arc::new(Mutex::new(WinToastAccessState::Unknown));
        let (media_cmd_tx, media_cmd_rx) = mpsc::unbounded_channel();

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("failed to build xotify tokio runtime");

        win_toast::spawn_win_toast_watcher(
            signal_tx.clone(),
            flags.win_toast.clone(),
            flags.stop.clone(),
            win_toast_status.clone(),
        );
        agy_watch::spawn_agy_watcher(
            signal_tx.clone(),
            flags.antigravity.clone(),
            flags.pin_agent.clone(),
            flags.stop.clone(),
        );
        smtc_media::spawn_media_watcher(
            signal_tx.clone(),
            media_cmd_rx,
            flags.media.clone(),
            flags.pin_media.clone(),
            flags.stop.clone(),
        );
        im_flash::spawn_im_flash_watcher(
            signal_tx.clone(),
            flags.wechat.clone(),
            flags.dingtalk.clone(),
            flags.stop.clone(),
        );
        pipe_server::spawn_pipe_server(
            runtime.handle(),
            signal_tx.clone(),
            flags.xon_pipe.clone(),
            flags.stop.clone(),
        );

        Self {
            config: cfg,
            active: Vec::new(),
            live_media: None,
            live_agent: None,
            media_hover_expanded: false,
            agent_hover_expanded: false,
            history,
            cards_hidden: false,
            suppressed_by_fullscreen: false,
            auto_start_enabled: win_overlay::is_auto_start_enabled(),
            drawer_open: false,
            drawer_tab: DrawerTab::History,
            history_filter: None,
            stage_hwnd: 0,
            drawer_hwnd: 0,
            win_toast_status,
            flags,
            signal_tx,
            media_cmd_tx,
            _runtime: runtime,
            demo_counter: 0,
        }
    }

    pub fn shutdown(&self) {
        self.flags.stop.store(true, Ordering::Relaxed);
        let _ = config::save_config(&self.config);
        let _ = config::save_history(&self.history);
    }

    pub fn save_config(&mut self) {
        self.config.clamp();
        self.flags.sync(&self.config);
        let _ = config::save_config(&self.config);
        self.sync_stage_window();
    }

    pub fn win_toast_access_label(&self) -> String {
        self.win_toast_status
            .lock()
            .map(|g| g.label())
            .unwrap_or_else(|_| "未知".into())
    }

    pub fn is_win_toast_allowed(&self) -> bool {
        self.win_toast_status
            .lock()
            .map(|g| *g == WinToastAccessState::Allowed)
            .unwrap_or(false)
    }

    pub fn request_win_toast_access(&self) {
        win_toast::request_access_now(self.win_toast_status.clone());
    }

    pub fn send_media_command(&self, cmd: MediaCommand) {
        let _ = self.media_cmd_tx.send(cmd);
    }

    pub fn handle_signal(&mut self, sig: CoreSignal) {
        match sig {
            CoreSignal::Toast(ev) => self.push_event(ev),
            CoreSignal::MediaLive(snap) => self.update_live_media(snap),
            CoreSignal::AgentLive(snap) => self.update_live_agent(snap),
            CoreSignal::LyricsLoaded { track_key, track } => {
                if let Some(lm) = self.live_media.as_mut() {
                    if lm.track_key == track_key {
                        lm.lyrics = track;
                        lm.lyrics_loading = false;
                        self.sync_stage_window();
                    }
                }
            }
        }
    }

    fn update_live_media(&mut self, snap: Option<MediaSnapshot>) {
        let Some(snap) = snap else {
            if self.live_media.is_some() {
                self.live_media = None;
                self.media_hover_expanded = false;
                self.sync_stage_window();
            }
            return;
        };

        let key = snap.track_key();
        let now = Instant::now();
        let same_track = self
            .live_media
            .as_ref()
            .is_some_and(|lm| lm.track_key == key);

        if same_track {
            if let Some(lm) = self.live_media.as_mut() {
                lm.snapshot = snap;
                lm.synced_at = now;
            }
        } else {
            let need_lyrics = self.config.lyrics_mode != LyricsDisplayMode::Off;
            self.live_media = Some(LiveMedia {
                snapshot: snap.clone(),
                synced_at: now,
                track_key: key.clone(),
                lyrics: None,
                lyrics_loading: need_lyrics,
                hidden_until_next_track: false,
            });
            if need_lyrics {
                self.spawn_lyrics_fetch(snap);
            }
        }
        self.sync_stage_window();
    }

    fn spawn_lyrics_fetch(&self, snap: MediaSnapshot) {
        let tx = self.signal_tx.clone();
        let allow_online = self.config.lyrics_online;
        let track_key = snap.track_key();
        std::thread::Builder::new()
            .name("xotify-lyrics".into())
            .spawn(move || {
                let track = lyrics::fetch_lyrics_for_track(&snap, allow_online);
                let _ = tx.send(CoreSignal::LyricsLoaded { track_key, track });
            })
            .ok();
    }

    fn update_live_agent(&mut self, snap: Option<AgentLiveSnapshot>) {
        if snap.is_none() {
            self.agent_hover_expanded = false;
        }
        self.live_agent = snap;
        self.sync_stage_window();
    }

    pub fn has_visible_live_media(&self) -> bool {
        self.config.pin_media
            && self.config.sources.media
            && self
                .live_media
                .as_ref()
                .is_some_and(|m| !m.hidden_until_next_track)
    }

    pub fn has_visible_live_agent(&self) -> bool {
        self.config.pin_agent && self.config.sources.antigravity && self.live_agent.is_some()
    }

    pub fn is_media_collapsed(&self) -> bool {
        match self.config.dock_expand_mode {
            DockExpandMode::Click => self.config.media_collapsed,
            DockExpandMode::Hover => self.config.media_collapsed && !self.media_hover_expanded,
        }
    }

    pub fn is_agent_collapsed(&self) -> bool {
        match self.config.dock_expand_mode {
            DockExpandMode::Click => self.config.agent_collapsed,
            DockExpandMode::Hover => self.config.agent_collapsed && !self.agent_hover_expanded,
        }
    }

    pub fn set_media_collapsed(&mut self, collapsed: bool) {
        self.config.media_collapsed = collapsed;
        if collapsed {
            self.media_hover_expanded = false;
        }
        self.save_config();
    }

    pub fn set_agent_collapsed(&mut self, collapsed: bool) {
        self.config.agent_collapsed = collapsed;
        if collapsed {
            self.agent_hover_expanded = false;
        }
        self.save_config();
    }

    pub fn set_media_hover(&mut self, hovered: bool) {
        if self.config.dock_expand_mode != DockExpandMode::Hover || !self.config.media_collapsed {
            return;
        }
        if self.media_hover_expanded != hovered {
            self.media_hover_expanded = hovered;
            self.sync_stage_window();
        }
    }

    pub fn set_agent_hover(&mut self, hovered: bool) {
        if self.config.dock_expand_mode != DockExpandMode::Hover || !self.config.agent_collapsed {
            return;
        }
        if self.agent_hover_expanded != hovered {
            self.agent_hover_expanded = hovered;
            self.sync_stage_window();
        }
    }

    pub fn dismiss_live_media_until_next(&mut self) {
        if let Some(lm) = self.live_media.as_mut() {
            lm.hidden_until_next_track = true;
            self.media_hover_expanded = false;
            self.sync_stage_window();
        }
    }

    pub fn peek_media(&mut self) {
        if let Some(lm) = self.live_media.as_mut() {
            lm.hidden_until_next_track = false;
            self.config.media_collapsed = false;
            self.sync_stage_window();
        }
        self.send_media_command(MediaCommand::PeekCurrent);
    }

    pub fn seek_media_to(&mut self, target_ms: u64) {
        if let Some(lm) = self.live_media.as_mut() {
            let clamped = if lm.snapshot.duration_ms > 0 {
                target_ms.min(lm.snapshot.duration_ms)
            } else {
                target_ms
            };
            lm.snapshot.position_ms = clamped;
            lm.synced_at = Instant::now();
            self.send_media_command(MediaCommand::SeekToMs(clamped));
        }
    }

    pub fn push_event(&mut self, ev: NotificationEvent) {
        if ev.dismiss_only {
            if let Some(ref gk) = ev.group_key {
                let before = self.active.len();
                self.active
                    .retain(|t| t.event.group_key.as_deref() != Some(gk.as_str()));
                if self.active.len() != before {
                    self.sync_stage_window();
                }
            }
            return;
        }

        if ev.source != ToastSource::System
            && self
                .config
                .should_mute(&ev.app_name, ev.app_id.as_deref(), &ev.title, &ev.body)
        {
            return;
        }

        // Avoid duplicate / premature Antigravity WinToast when direct AGY DB watcher is enabled
        if self.config.sources.antigravity
            && ev.win_toast_id.is_some()
            && ev
                .app_id
                .as_deref()
                .is_some_and(|id| id.to_ascii_lowercase().contains("antigravity"))
        {
            return;
        }

        // During fullscreen/game DND, keep history intact without queuing stale popups
        if self.suppressed_by_fullscreen {
            self.record_history(&ev, 1, false);
            return;
        }

        let now = Instant::now();
        let pinned = ev.ttl_ms == Some(0)
            || self.config.matches_pinned_keyword(
                &ev.title,
                &ev.body,
                ev.badge_text.as_deref(),
            );
        let ttl_secs = if pinned {
            0.0
        } else {
            let ms = ev.ttl_ms.unwrap_or(if ev.source == ToastSource::Media {
                self.config.media_ttl_ms
            } else {
                self.config.default_ttl_ms
            });
            ms as f64 / 1000.0
        };

        if let Some(ref gk) = ev.group_key {
            let mut updated_hist: Option<(NotificationEvent, u32)> = None;
            if let Some(existing) = self
                .active
                .iter_mut()
                .find(|t| t.event.group_key.as_deref() == Some(gk.as_str()))
            {
                let is_media = ev.source == ToastSource::Media;
                if !is_media && ev.source != ToastSource::Antigravity {
                    existing.count = existing.count.saturating_add(1);
                }
                let keep_pinned = existing.is_sticky();
                existing.event = ev.clone();
                if existing.count > 1 && matches!(ev.source, ToastSource::WeChat | ToastSource::DingTalk) {
                    existing.event.body = format!("收到 {} 次新消息提醒 · 点击卡片唤回窗口", existing.count);
                }
                let next_ttl = if keep_pinned || ttl_secs <= 0.0 { 0.0 } else { ttl_secs };
                existing.total_ttl_secs = next_ttl;
                existing.remaining_secs = next_ttl;
                existing.last_tick = now;
                updated_hist = Some((existing.event.clone(), existing.count));
            }
            if let Some((ev_hist, cnt)) = updated_hist {
                self.record_history(&ev_hist, cnt, true);
                self.sync_stage_window();
                return;
            }
        }

        self.record_history(&ev, 1, false);
        self.active.insert(
            0,
            ActiveToast {
                event: ev,
                count: 1,
                total_ttl_secs: ttl_secs,
                remaining_secs: ttl_secs,
                paused: false,
                last_tick: now,
            },
        );
        self.sync_stage_window();
    }

    fn record_history(&mut self, ev: &NotificationEvent, count: u32, coalesce: bool) {
        if ev.source == ToastSource::Media {
            return;
        }
        let item = HistoryItem {
            id: ev.id.clone(),
            source: ev.source,
            group_key: ev.group_key.clone(),
            app_name: ev.app_name.clone(),
            badge_text: ev.badge_text.clone(),
            title: ev.title.clone(),
            body: ev.body.clone(),
            urgency: ev.urgency,
            created_at_ms: ev.created_at_ms,
            count,
            activate_target: ev.activate_target.clone(),
        };
        if coalesce {
            if let Some(first) = self.history.first_mut() {
                if first.group_key.is_some() && first.group_key == item.group_key {
                    *first = item;
                    let _ = config::save_history(&self.history);
                    return;
                }
            }
        }
        self.history.insert(0, item);
        self.history.truncate(config::MAX_HISTORY);
        let _ = config::save_history(&self.history);
    }

    pub fn dismiss(&mut self, id: &str, also_remove_win_toast: bool) {
        if let Some(pos) = self.active.iter().position(|t| t.event.id == id) {
            let removed = self.active.remove(pos);
            if also_remove_win_toast {
                if let Some(wid) = removed.event.win_toast_id {
                    win_toast::remove_toast(wid);
                }
            }
            self.sync_stage_window();
        }
    }

    pub fn activate_and_dismiss(&mut self, id: &str) {
        if let Some(pos) = self.active.iter().position(|t| t.event.id == id) {
            let removed = self.active.remove(pos);
            if let Some(wid) = removed.event.win_toast_id {
                win_toast::remove_toast(wid);
            }
            let target = removed.event.activate_target.clone();
            std::thread::spawn(move || {
                im_flash::activate_target(&target);
            });
            self.sync_stage_window();
        }
    }

    pub fn toggle_pin_card(&mut self, id: &str) {
        let now = Instant::now();
        let def_ttl = self.config.default_ttl_ms as f64 / 1000.0;
        let media_ttl = self.config.media_ttl_ms as f64 / 1000.0;
        if let Some(t) = self.active.iter_mut().find(|t| t.event.id == id) {
            if t.is_sticky() {
                let ttl = if t.event.source == ToastSource::Media {
                    media_ttl
                } else {
                    def_ttl
                };
                t.total_ttl_secs = ttl;
                t.remaining_secs = ttl;
                t.last_tick = now;
            } else {
                t.total_ttl_secs = 0.0;
                t.remaining_secs = 0.0;
                t.last_tick = now;
            }
        }
    }

    pub fn toggle_cards_hidden(&mut self) {
        self.cards_hidden = !self.cards_hidden;
        if !self.cards_hidden {
            let now = Instant::now();
            for t in &mut self.active {
                t.last_tick = now;
            }
        }
        self.sync_stage_window();
    }

    pub fn toggle_auto_start(&mut self) {
        let target = !self.auto_start_enabled;
        let _ = win_overlay::set_auto_start(target);
        self.auto_start_enabled = win_overlay::is_auto_start_enabled();
    }

    pub fn toggle_pin_media(&mut self) {
        self.config.pin_media = !self.config.pin_media;
        if !self.config.pin_media {
            self.live_media = None;
            self.media_hover_expanded = false;
        }
        self.save_config();
    }

    pub fn toggle_pin_agent(&mut self) {
        self.config.pin_agent = !self.config.pin_agent;
        if !self.config.pin_agent {
            self.live_agent = None;
            self.agent_hover_expanded = false;
        }
        self.save_config();
    }

    pub fn set_dock_expand_mode(&mut self, mode: DockExpandMode) {
        self.config.dock_expand_mode = mode;
        self.media_hover_expanded = false;
        self.agent_hover_expanded = false;
        self.save_config();
    }

    pub fn set_lyrics_mode(&mut self, mode: LyricsDisplayMode) {
        self.config.lyrics_mode = mode;
        if mode != LyricsDisplayMode::Off {
            if let Some(lm) = self.live_media.as_mut() {
                if lm.lyrics.is_none() && !lm.lyrics_loading {
                    lm.lyrics_loading = true;
                    let snap = lm.snapshot.clone();
                    self.spawn_lyrics_fetch(snap);
                }
            }
        }
        self.save_config();
    }

    pub fn set_lyrics_color(&mut self, color: LyricsColorMode) {
        self.config.lyrics_color = color;
        self.save_config();
    }

    pub fn needs_vsync_frame(&self) -> bool {
        if self.cards_hidden || self.suppressed_by_fullscreen {
            return false;
        }
        let toast_anim = self
            .active
            .iter()
            .take(self.config.max_visible)
            .any(|t| !t.is_sticky() && !t.paused);
        if toast_anim {
            return true;
        }
        // Smooth progress bar & synced lyrics while music dock is expanded and playing
        if self.has_visible_live_media() && !self.is_media_collapsed() {
            if let Some(ref lm) = self.live_media {
                if lm.snapshot.is_playing {
                    return true;
                }
            }
        }
        false
    }

    pub fn set_paused(&mut self, id: &str, paused: bool) {
        let now = Instant::now();
        if let Some(t) = self.active.iter_mut().find(|t| t.event.id == id) {
            t.paused = paused;
            t.last_tick = now;
        }
    }

    pub fn clear_active(&mut self) {
        self.active.clear();
        self.sync_stage_window();
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        let _ = config::save_history(&self.history);
    }

    /// Advances countdowns using high-resolution monotonic `Instant` (supports 60-240Hz+ VSync).
    pub fn tick_toasts(&mut self) -> bool {
        if self.cards_hidden || self.suppressed_by_fullscreen {
            return false;
        }
        let now = Instant::now();
        let max_vis = self.config.max_visible;
        let mut expired = Vec::new();
        let mut changed = false;

        for (idx, t) in self.active.iter_mut().enumerate() {
            if idx >= max_vis || t.is_sticky() || t.paused {
                t.last_tick = now;
                continue;
            }
            let dt = now.saturating_duration_since(t.last_tick).as_secs_f64();
            t.last_tick = now;
            if dt > 0.0 {
                t.remaining_secs = (t.remaining_secs - dt).max(0.0);
                changed = true;
                if t.remaining_secs <= 0.0 {
                    expired.push(t.event.id.clone());
                }
            }
        }

        if !expired.is_empty() {
            self.active.retain(|t| !expired.contains(&t.event.id));
            self.sync_stage_window();
            changed = true;
        }

        if self.has_visible_live_media()
            && !self.is_media_collapsed()
            && self
                .live_media
                .as_ref()
                .is_some_and(|m| m.snapshot.is_playing)
        {
            changed = true;
        }
        changed
    }

    pub fn capture_stage_hwnd(&mut self) {
        if let Some(h) = win_overlay::find_own_hwnd("XotifyStage") {
            self.stage_hwnd = h;
            win_overlay::apply_frameless_popup(h, true);
        }
    }

    pub fn capture_drawer_hwnd(&mut self) {
        if let Some(h) = win_overlay::find_own_hwnd("XotifyDrawer") {
            self.drawer_hwnd = h;
        }
    }

    pub fn poll_fullscreen_state(&mut self) -> bool {
        let next = if self.config.fullscreen_dnd {
            win_overlay::is_fullscreen_or_game_active()
        } else {
            false
        };
        if next != self.suppressed_by_fullscreen {
            self.suppressed_by_fullscreen = next;
            if !next {
                let now = Instant::now();
                for t in &mut self.active {
                    t.last_tick = now;
                }
            }
            self.sync_stage_window();
            return true;
        }
        false
    }

    pub fn has_any_stage_item(&self) -> bool {
        !self.cards_hidden
            && !self.suppressed_by_fullscreen
            && (!self.active.is_empty()
                || self.has_visible_live_agent()
                || self.has_visible_live_media())
    }

    pub fn desired_stage_layout(&self) -> (f32, f32, Vec<(f32, f32, f32, f32)>) {
        if !self.has_any_stage_item() {
            return (120.0, 64.0, Vec::new());
        }
        let m = BlockMetrics::from_config(&self.config);
        let vis_toasts = self.active.len().min(self.config.max_visible);
        let show_agent = self.has_visible_live_agent();
        let show_media = self.has_visible_live_media();
        let agent_col = self.is_agent_collapsed();
        let media_col = self.is_media_collapsed();

        let any_full_width =
            vis_toasts > 0 || (show_agent && !agent_col) || (show_media && !media_col);

        let stage_w = if any_full_width {
            m.stage_width()
        } else {
            m.edge_stage_width()
        };

        let mut items: Vec<(f32, f32)> = Vec::new();
        let bottom_up = self.config.position == ToastPosition::BottomRight;
        if bottom_up {
            for t in self.active.iter().take(vis_toasts).rev() {
                items.push((
                    m.card_width,
                    m.estimate_card_height(
                        !t.event.body.is_empty(),
                        t.event.media.is_some(),
                        t.event.body.chars().count(),
                    ),
                ));
            }
        } else {
            for t in self.active.iter().take(vis_toasts) {
                items.push((
                    m.card_width,
                    m.estimate_card_height(
                        !t.event.body.is_empty(),
                        t.event.media.is_some(),
                        t.event.body.chars().count(),
                    ),
                ));
            }
        }
        if self.active.len() > vis_toasts {
            items.push((m.card_width - 20.0, 28.0));
        }
        if show_agent {
            items.push((
                if agent_col { m.edge_pill_size() } else { m.card_width },
                m.estimate_agent_dock_height(agent_col),
            ));
        }
        if show_media {
            items.push((
                if media_col { m.edge_pill_size() } else { m.card_width },
                m.estimate_media_dock_height(media_col, self.config.lyrics_mode),
            ));
        }

        let mut total_h = m.stage_pad * 2.0;
        let mut rects = Vec::with_capacity(items.len());
        let mut y = m.stage_pad;
        for (idx, (iw, ih)) in items.into_iter().enumerate() {
            if idx > 0 {
                y += m.stack_gap;
                total_h += m.stack_gap;
            }
            let x = match self.config.position {
                ToastPosition::TopRight | ToastPosition::BottomRight => stage_w - m.stage_pad - iw,
                ToastPosition::TopLeft => m.stage_pad,
                ToastPosition::TopCenter => (stage_w - iw) * 0.5,
            };
            rects.push((x, y, x + iw, y + ih));
            y += ih;
            total_h += ih;
        }

        (stage_w, (total_h + 4.0).ceil(), rects)
    }

    pub fn desired_stage_size(&self) -> (f32, f32) {
        let (w, h, _) = self.desired_stage_layout();
        (w, h)
    }

    pub fn sync_stage_window(&mut self) {
        if !win_overlay::is_valid_hwnd(self.stage_hwnd) {
            if let Some(h) = win_overlay::find_own_hwnd("XotifyStage") {
                self.stage_hwnd = h;
                win_overlay::apply_frameless_popup(h, true);
            } else {
                return;
            }
        }

        if !self.has_any_stage_item() {
            win_overlay::set_stage_hit_rects(Vec::new());
            win_overlay::position_stage(
                self.stage_hwnd,
                self.config.position,
                120.0,
                64.0,
                self.config.margin_x,
                self.config.margin_y,
                false,
            );
            return;
        }

        let (w, h, rects) = self.desired_stage_layout();
        win_overlay::set_stage_hit_rects(rects);
        win_overlay::position_stage(
            self.stage_hwnd,
            self.config.position,
            w,
            h,
            self.config.margin_x,
            self.config.margin_y,
            true,
        );
    }

    pub fn set_drawer_open(&mut self, open: bool) {
        self.drawer_open = open;
        if !win_overlay::is_valid_hwnd(self.drawer_hwnd) {
            if let Some(h) = win_overlay::find_own_hwnd("XotifyDrawer") {
                self.drawer_hwnd = h;
            }
        }
        if self.drawer_hwnd != 0 {
            win_overlay::position_drawer(self.drawer_hwnd, 740.0, open);
        }
    }

    pub fn set_position(&mut self, pos: ToastPosition) {
        self.config.position = pos;
        self.save_config();
    }

    pub fn set_theme(&mut self, theme: ThemeMode) {
        self.config.theme = theme;
        self.save_config();
    }

    pub fn set_corner(&mut self, corner: CornerStyle) {
        self.config.corner_style = corner;
        self.save_config();
    }

    pub fn set_block_preset(&mut self, preset: BlockSizePreset) {
        self.config.apply_block_preset(preset);
        self.save_config();
    }

    pub fn adjust_width(&mut self, delta: f32) {
        self.config.card_width = (self.config.card_width + delta).clamp(260.0, 560.0);
        self.save_config();
    }

    pub fn adjust_scale(&mut self, delta: f32) {
        let next = ((self.config.card_scale + delta) * 100.0).round() / 100.0;
        self.config.card_scale = next.clamp(0.80, 1.40);
        self.save_config();
    }

    pub fn set_font_family(&mut self, family: String) {
        self.config.font_family = family;
        self.save_config();
    }

    pub fn adjust_title_font(&mut self, delta: f32) {
        let next = ((self.config.title_font_px + delta) * 2.0).round() / 2.0;
        self.config.title_font_px = next.clamp(10.0, 24.0);
        self.save_config();
    }

    pub fn adjust_body_font(&mut self, delta: f32) {
        let next = ((self.config.body_font_px + delta) * 2.0).round() / 2.0;
        self.config.body_font_px = next.clamp(9.5, 22.0);
        self.save_config();
    }

    pub fn adjust_meta_font(&mut self, delta: f32) {
        let next = ((self.config.meta_font_px + delta) * 2.0).round() / 2.0;
        self.config.meta_font_px = next.clamp(8.5, 18.0);
        self.save_config();
    }

    pub fn reset_typography(&mut self) {
        self.config.reset_typography();
        self.save_config();
    }

    pub fn fire_next_demo(&mut self) {
        let kinds = [
            DemoKind::WinToast,
            DemoKind::AgyRunning,
            DemoKind::AgyDone,
            DemoKind::WeChat,
            DemoKind::Media,
            DemoKind::DingTalk,
            DemoKind::XonError,
        ];
        let kind = kinds[self.demo_counter % kinds.len()];
        self.demo_counter += 1;
        self.fire_demo(kind);
    }

    pub fn fire_demo(&mut self, kind: DemoKind) {
        let now = config::now_ms();
        match kind {
            DemoKind::AgyRunning => {
                self.update_live_agent(Some(AgentLiveSnapshot {
                    conversation_id: "demo-agy".into(),
                    title: "xotify 双层常驻与歌词引擎".into(),
                    workspace: Some("xotify".into()),
                    phase: AgentLivePhase::Running,
                    active_count: 1,
                    started_at_ms: now,
                }));
                return;
            }
            DemoKind::AgyDone => {
                // Close live agent dock, then emit a brand-new transient completion toast above!
                self.update_live_agent(None);
                self.push_event(NotificationEvent {
                    id: format!("demo-agy-d-{now}"),
                    source: ToastSource::Antigravity,
                    group_key: None,
                    app_name: "Antigravity".into(),
                    app_id: None,
                    badge_text: Some("已完成".into()),
                    title: "任务已完成 · xotify 双层常驻与歌词引擎".into(),
                    body: "工作区: xotify · 编译通过 0 警告，点击切回查看".into(),
                    urgency: ToastUrgency::Success,
                    ttl_ms: None,
                    created_at_ms: now,
                    activate_target: ActivateTarget::Antigravity,
                    media: None,
                    win_toast_id: None,
                    dismiss_only: false,
                });
                return;
            }
            DemoKind::Media if self.config.pin_media => {
                let snap = MediaSnapshot {
                    app_name: "EchoMusic".into(),
                    title: "晴天".into(),
                    artist: "周杰伦".into(),
                    album: "叶惠美".into(),
                    is_playing: true,
                    position_ms: 28_000,
                    duration_ms: 269_000,
                    updated_at_ms: now,
                };
                let key = snap.track_key();
                self.live_media = Some(LiveMedia {
                    snapshot: snap,
                    synced_at: Instant::now(),
                    track_key: key,
                    lyrics: Some(LyricsTrack {
                        source: "demo".into(),
                        lines: vec![
                            LyricLine {
                                time_ms: 25_000,
                                end_ms: 31_500,
                                text: "故事的小黄花 从出生那年就飘着".into(),
                                translation: None,
                                words: Vec::new(),
                            },
                            LyricLine {
                                time_ms: 31_500,
                                end_ms: 38_000,
                                text: "童年的荡秋千 随记忆一直晃到现在".into(),
                                translation: None,
                                words: Vec::new(),
                            },
                            LyricLine {
                                time_ms: 38_000,
                                end_ms: 45_000,
                                text: "吹着前奏望着天空 我想起花瓣试着掉落".into(),
                                translation: None,
                                words: Vec::new(),
                            },
                        ],
                    }),
                    lyrics_loading: false,
                    hidden_until_next_track: false,
                });
                self.sync_stage_window();
                return;
            }
            _ => {}
        }

        let ev = match kind {
            DemoKind::Media => NotificationEvent {
                id: format!("demo-media-{now}"),
                source: ToastSource::Media,
                group_key: Some("media:now".into()),
                app_name: "EchoMusic".into(),
                app_id: None,
                badge_text: Some("播放中".into()),
                title: "晴天".into(),
                body: "周杰伦 · 叶惠美".into(),
                urgency: ToastUrgency::Normal,
                ttl_ms: Some(self.config.media_ttl_ms),
                created_at_ms: now,
                activate_target: ActivateTarget::None,
                media: Some(MediaSnapshot {
                    app_name: "EchoMusic".into(),
                    title: "晴天".into(),
                    artist: "周杰伦".into(),
                    album: "叶惠美".into(),
                    is_playing: true,
                    position_ms: 28_000,
                    duration_ms: 269_000,
                    updated_at_ms: now,
                }),
                win_toast_id: None,
                dismiss_only: false,
            },
            DemoKind::WinToast => NotificationEvent {
                id: format!("demo-win-{now}"),
                source: ToastSource::WinToast,
                group_key: None,
                app_name: "Chrome".into(),
                app_id: Some("Chrome".into()),
                badge_text: Some("系统通知".into()),
                title: "下载完成".into(),
                body: "xotify-portable-windows-x64.zip 已保存至下载目录".into(),
                urgency: ToastUrgency::Normal,
                ttl_ms: None,
                created_at_ms: now,
                activate_target: ActivateTarget::ProcessName("chrome.exe".into()),
                media: None,
                win_toast_id: None,
                dismiss_only: false,
            },
            DemoKind::WeChat => NotificationEvent {
                id: format!("demo-wx-{now}"),
                source: ToastSource::WeChat,
                group_key: Some("im:wechat".into()),
                app_name: "微信".into(),
                app_id: Some("weixin.exe".into()),
                badge_text: Some("新消息".into()),
                title: "微信有新消息".into(),
                body: "点击卡片直接唤回微信主窗口".into(),
                urgency: ToastUrgency::Normal,
                ttl_ms: None,
                created_at_ms: now,
                activate_target: ActivateTarget::WeChat,
                media: None,
                win_toast_id: None,
                dismiss_only: false,
            },
            DemoKind::DingTalk => NotificationEvent {
                id: format!("demo-dd-{now}"),
                source: ToastSource::DingTalk,
                group_key: Some("im:dingtalk".into()),
                app_name: "钉钉".into(),
                app_id: Some("dingtalk.exe".into()),
                badge_text: Some("新消息".into()),
                title: "钉钉有新消息".into(),
                body: "点击卡片直接切换至钉钉主窗口".into(),
                urgency: ToastUrgency::Normal,
                ttl_ms: None,
                created_at_ms: now,
                activate_target: ActivateTarget::DingTalk,
                media: None,
                win_toast_id: None,
                dismiss_only: false,
            },
            DemoKind::XonError => NotificationEvent {
                id: format!("demo-xon-{now}"),
                source: ToastSource::XonPipe,
                group_key: Some("xon:mysql".into()),
                app_name: "XON".into(),
                app_id: None,
                badge_text: Some("异常退出".into()),
                title: "mysql (:3306) 进程异常退出".into(),
                body: "退出码 code=1 · 已自动归档崩溃快照".into(),
                urgency: ToastUrgency::Error,
                ttl_ms: Some(0),
                created_at_ms: now,
                activate_target: ActivateTarget::Xon,
                media: None,
                win_toast_id: None,
                dismiss_only: false,
            },
            DemoKind::AgyRunning | DemoKind::AgyDone => unreachable!(),
        };
        self.push_event(ev);
    }
}
