use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToastSource {
    WinToast,
    Antigravity,
    Media,
    WeChat,
    DingTalk,
    XonPipe,
    System,
}

impl ToastSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::WinToast => "系统",
            Self::Antigravity => "AGY",
            Self::Media => "媒体",
            Self::WeChat => "微信",
            Self::DingTalk => "钉钉",
            Self::XonPipe => "XON",
            Self::System => "Xotify",
        }
    }

    pub fn short_icon(self) -> &'static str {
        match self {
            Self::WinToast => "Win",
            Self::Antigravity => "AG",
            Self::Media => "♪",
            Self::WeChat => "微",
            Self::DingTalk => "钉",
            Self::XonPipe => "X",
            Self::System => "Xo",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToastUrgency {
    #[default]
    Normal,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToastPosition {
    #[default]
    TopRight,
    BottomRight,
    TopCenter,
    TopLeft,
}

impl ToastPosition {
    pub fn label(self) -> &'static str {
        match self {
            Self::TopRight => "右上",
            Self::BottomRight => "右下",
            Self::TopCenter => "顶中",
            Self::TopLeft => "左上",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CornerStyle {
    #[default]
    Rounded,
    Normal,
    Sharp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum BlockSizePreset {
    Compact,
    #[default]
    Normal,
    Large,
}

impl BlockSizePreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Compact => "紧凑",
            Self::Normal => "标准",
            Self::Large => "宽大",
        }
    }

    pub fn defaults(self) -> (f32, f32) {
        match self {
            Self::Compact => (300.0, 0.88),
            Self::Normal => (360.0, 1.00),
            Self::Large => (440.0, 1.15),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DockExpandMode {
    #[default]
    Click,
    Hover,
}

impl DockExpandMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Click => "点击展开",
            Self::Hover => "移入展开",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LyricsDisplayMode {
    Off,
    #[default]
    Single,
    Dual,
}

impl LyricsDisplayMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "关闭",
            Self::Single => "单行",
            Self::Dual => "双行",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FontWeightOption {
    Light,
    #[default]
    Normal,
    Medium,
    Semibold,
    Bold,
}

impl FontWeightOption {
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "细体",
            Self::Normal => "常规",
            Self::Medium => "中等",
            Self::Semibold => "半粗",
            Self::Bold => "粗体",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LyricsColorMode {
    #[default]
    FollowAccent,
    White,
    MediaPink,
}

impl LyricsColorMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::FollowAccent => "跟随主色",
            Self::White => "纯白",
            Self::MediaPink => "玫粉",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceSwitches {
    pub win_toast: bool,
    pub antigravity: bool,
    pub media: bool,
    pub wechat: bool,
    pub dingtalk: bool,
    pub xon_pipe: bool,
}

impl Default for SourceSwitches {
    fn default() -> Self {
        Self {
            win_toast: true,
            antigravity: true,
            media: true,
            wechat: true,
            dingtalk: true,
            xon_pipe: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: ThemeMode,
    pub accent: String,
    pub translucent: bool,
    pub corner_style: CornerStyle,
    pub position: ToastPosition,
    pub block_size: BlockSizePreset,
    pub card_width: f32,
    pub card_scale: f32,
    /// Custom UI font family name (empty string = system default).
    pub font_family: String,
    pub title_font_px: f32,
    pub body_font_px: f32,
    pub meta_font_px: f32,
    pub title_weight: FontWeightOption,
    pub body_weight: FontWeightOption,
    pub meta_weight: FontWeightOption,
    pub default_ttl_ms: u64,
    pub media_ttl_ms: u64,
    pub max_visible: usize,
    pub margin_x: i32,
    pub margin_y: i32,
    pub sources: SourceSwitches,
    /// Dedicated live dock at bottom for active music player.
    pub pin_media: bool,
    /// Dedicated live dock at bottom for active Antigravity tasks (auto-clears when idle).
    pub pin_agent: bool,
    /// Automatically hide overlay while in fullscreen games (e.g. LOL) or fullscreen video.
    pub fullscreen_dnd: bool,
    /// How collapsed edge dock icons expand (`Click` or `Hover`).
    pub dock_expand_mode: DockExpandMode,
    /// Synced lyrics display in the music dock (`Off`, `Single`, `Dual`).
    pub lyrics_mode: LyricsDisplayMode,
    /// Highlight sweep color for active lyrics (`FollowAccent`, `White`, `MediaPink`).
    pub lyrics_color: LyricsColorMode,
    /// Enable online lyrics fetch (NetEase + LRCLIB, cached locally in `lyrics-cache/`).
    pub lyrics_online: bool,
    /// Whether the media dock is tucked to an edge icon.
    pub media_collapsed: bool,
    /// Whether the agent dock is tucked to an edge icon.
    pub agent_collapsed: bool,
    pub muted_apps: Vec<String>,
    pub muted_keywords: Vec<String>,
    pub pinned_keywords: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            accent: "#3B82F6".to_string(),
            translucent: true,
            corner_style: CornerStyle::Rounded,
            position: ToastPosition::BottomRight,
            block_size: BlockSizePreset::Normal,
            card_width: 360.0,
            card_scale: 1.0,
            font_family: String::new(),
            title_font_px: 13.5,
            body_font_px: 12.0,
            meta_font_px: 10.5,
            title_weight: FontWeightOption::Normal,
            body_weight: FontWeightOption::Normal,
            meta_weight: FontWeightOption::Normal,
            default_ttl_ms: 5000,
            media_ttl_ms: 4000,
            max_visible: 3,
            margin_x: 18,
            margin_y: 18,
            sources: SourceSwitches::default(),
            pin_media: true,
            pin_agent: true,
            fullscreen_dnd: true,
            dock_expand_mode: DockExpandMode::Click,
            lyrics_mode: LyricsDisplayMode::Single,
            lyrics_color: LyricsColorMode::FollowAccent,
            lyrics_online: true,
            media_collapsed: false,
            agent_collapsed: false,
            muted_apps: Vec::new(),
            muted_keywords: Vec::new(),
            pinned_keywords: vec![
                "ERROR".to_string(),
                "异常退出".to_string(),
                "等待确认".to_string(),
                "构建失败".to_string(),
            ],
        }
    }
}

impl AppConfig {
    pub fn clamp(&mut self) {
        self.card_width = self.card_width.clamp(260.0, 560.0);
        self.card_scale = self.card_scale.clamp(0.80, 1.40);
        self.title_font_px = self.title_font_px.clamp(10.0, 24.0);
        self.body_font_px = self.body_font_px.clamp(9.5, 22.0);
        self.meta_font_px = self.meta_font_px.clamp(8.5, 18.0);
        self.max_visible = self.max_visible.clamp(1, 6);
        self.default_ttl_ms = self.default_ttl_ms.clamp(2000, 30000);
        self.media_ttl_ms = self.media_ttl_ms.clamp(2000, 15000);
        self.margin_x = self.margin_x.clamp(4, 120);
        self.margin_y = self.margin_y.clamp(4, 120);
    }

    pub fn reset_typography(&mut self) {
        self.font_family.clear();
        self.title_font_px = 13.5;
        self.body_font_px = 12.0;
        self.meta_font_px = 10.5;
        self.title_weight = FontWeightOption::Normal;
        self.body_weight = FontWeightOption::Normal;
        self.meta_weight = FontWeightOption::Normal;
    }

    pub fn apply_block_preset(&mut self, preset: BlockSizePreset) {
        self.block_size = preset;
        let (w, s) = preset.defaults();
        self.card_width = w;
        self.card_scale = s;
    }

    pub fn should_mute(&self, app_name: &str, app_id: Option<&str>, title: &str, body: &str) -> bool {
        let app_lower = app_name.to_ascii_lowercase();
        let id_lower = app_id.unwrap_or("").to_ascii_lowercase();
        for muted in &self.muted_apps {
            let m = muted.trim().to_ascii_lowercase();
            if m.is_empty() {
                continue;
            }
            if app_lower.contains(&m) || (!id_lower.is_empty() && id_lower.contains(&m)) {
                return true;
            }
        }
        let hay = format!("{} {}", title, body).to_ascii_lowercase();
        for kw in &self.muted_keywords {
            let k = kw.trim().to_ascii_lowercase();
            if !k.is_empty() && hay.contains(&k) {
                return true;
            }
        }
        false
    }

    pub fn matches_pinned_keyword(&self, title: &str, body: &str, badge: Option<&str>) -> bool {
        let hay = format!("{} {} {}", title, body, badge.unwrap_or("")).to_ascii_lowercase();
        self.pinned_keywords.iter().any(|kw| {
            let k = kw.trim().to_ascii_lowercase();
            !k.is_empty() && hay.contains(&k)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum ActivateTarget {
    #[default]
    None,
    WeChat,
    DingTalk,
    Antigravity,
    Xon,
    ProcessName(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaSnapshot {
    pub app_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    #[serde(default)]
    pub position_ms: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub updated_at_ms: i64,
}

impl MediaSnapshot {
    pub fn track_key(&self) -> String {
        format!(
            "{}||{}",
            self.title.trim().to_ascii_lowercase(),
            self.artist.trim().to_ascii_lowercase()
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
    PeekCurrent,
    SeekToMs(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentLivePhase {
    Running,
    Background,
    Waiting,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentLiveSnapshot {
    pub conversation_id: String,
    pub title: String,
    pub workspace: Option<String>,
    pub phase: AgentLivePhase,
    pub active_count: usize,
    pub started_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LyricWord {
    pub start_ms: u64,
    pub duration_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricLine {
    pub time_ms: u64,
    #[serde(default)]
    pub end_ms: u64,
    pub text: String,
    #[serde(default)]
    pub translation: Option<String>,
    #[serde(default)]
    pub words: Vec<LyricWord>,
}

impl LyricLine {
    fn visual_weight(text: &str) -> f64 {
        text.chars()
            .map(|c| {
                if c.is_ascii() {
                    if c.is_whitespace() { 0.55 } else { 1.0 }
                } else {
                    2.0
                }
            })
            .sum::<f64>()
            .max(0.5)
    }

    /// Computes continuous `0.0..=1.0` left-to-right sweep progress at sub-millisecond `pos_ms`.
    /// Uses exact word timestamps (`yrc`) with smooth intra-word interpolation when available,
    /// otherwise smoothly interpolates across the line duration.
    pub fn sweep_progress(&self, pos_ms: f64) -> f32 {
        if !self.words.is_empty() {
            let total_w: f64 = self.words.iter().map(|w| Self::visual_weight(&w.text)).sum();
            if total_w <= 0.0 {
                return 0.0;
            }
            let mut covered = 0.0;
            for w in &self.words {
                let ww = Self::visual_weight(&w.text);
                let start = w.start_ms as f64;
                let dur = (w.duration_ms.max(40)) as f64;
                if pos_ms >= start + dur {
                    covered += ww;
                } else if pos_ms > start {
                    let frac = ((pos_ms - start) / dur).clamp(0.0, 1.0);
                    covered += ww * frac;
                    break;
                } else {
                    break;
                }
            }
            return (covered / total_w).clamp(0.0, 1.0) as f32;
        }

        let start = self.time_ms as f64;
        if pos_ms <= start {
            return 0.0;
        }
        let dur = self.end_ms.saturating_sub(self.time_ms).clamp(1600, 8000) as f64;
        ((pos_ms - start) / dur).clamp(0.0, 1.0) as f32
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsTrack {
    pub source: String,
    pub lines: Vec<LyricLine>,
}

impl LyricsTrack {
    /// Returns `(active_line, secondary_line)` at `pos_ms`.
    /// `secondary_line` prefers translation of the current line, else falls back to next line.
    pub fn active_at(&self, pos_ms: u64) -> Option<(&LyricLine, Option<&str>)> {
        if self.lines.is_empty() {
            return None;
        }
        let probe = pos_ms.saturating_add(120);
        let idx = match self.lines.binary_search_by_key(&probe, |l| l.time_ms) {
            Ok(i) => i,
            Err(0) => {
                return Some((
                    &self.lines[0],
                    self.lines.get(1).map(|l| l.text.as_str()),
                ));
            }
            Err(i) => i - 1,
        };
        let cur = &self.lines[idx];
        let second = cur
            .translation
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.lines.get(idx + 1).map(|l| l.text.as_str()));
        Some((cur, second))
    }

    pub fn lines_at(&self, pos_ms: u64) -> (Option<&str>, Option<&str>) {
        match self.active_at(pos_ms) {
            Some((cur, sec)) => (Some(cur.text.as_str()), sec),
            None => (None, None),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationEvent {
    pub id: String,
    pub source: ToastSource,
    pub group_key: Option<String>,
    pub app_name: String,
    pub app_id: Option<String>,
    pub badge_text: Option<String>,
    pub title: String,
    pub body: String,
    pub urgency: ToastUrgency,
    /// `Some(0)` means pinned/sticky until manually closed. `None` uses config default TTL.
    pub ttl_ms: Option<u64>,
    pub created_at_ms: i64,
    pub activate_target: ActivateTarget,
    pub media: Option<MediaSnapshot>,
    /// Original Windows notification id if captured from WinRT UserNotificationListener.
    pub win_toast_id: Option<u32>,
    #[serde(default)]
    pub dismiss_only: bool,
}

#[derive(Debug, Clone)]
pub enum CoreSignal {
    Toast(NotificationEvent),
    MediaLive(Option<MediaSnapshot>),
    AgentLive(Option<AgentLiveSnapshot>),
    LyricsLoaded {
        track_key: String,
        track: Option<LyricsTrack>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryItem {
    pub id: String,
    pub source: ToastSource,
    pub group_key: Option<String>,
    pub app_name: String,
    pub badge_text: Option<String>,
    pub title: String,
    pub body: String,
    pub urgency: ToastUrgency,
    pub created_at_ms: i64,
    pub count: u32,
    pub activate_target: ActivateTarget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WinToastAccessState {
    Unknown,
    Allowed,
    Denied,
    Unspecified,
    Unavailable(String),
}

impl WinToastAccessState {
    pub fn label(&self) -> String {
        match self {
            Self::Unknown => "检测中".into(),
            Self::Allowed => "已授权".into(),
            Self::Denied => "未授权（需系统设置开启）".into(),
            Self::Unspecified => "待授权".into(),
            Self::Unavailable(e) => format!("不可用: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_preset_updates_dimensions() {
        let mut cfg = AppConfig::default();
        cfg.apply_block_preset(BlockSizePreset::Compact);
        assert_eq!(cfg.card_width, 300.0);
        assert!((cfg.card_scale - 0.88).abs() < 0.01);

        cfg.apply_block_preset(BlockSizePreset::Large);
        assert_eq!(cfg.card_width, 440.0);
        assert!((cfg.card_scale - 1.15).abs() < 0.01);
    }

    #[test]
    fn mute_and_pin_rules_match_case_insensitively() {
        let mut cfg = AppConfig::default();
        cfg.muted_apps.push("Chrome".into());
        cfg.muted_keywords.push("广告".into());
        assert!(cfg.should_mute("Google Chrome", None, "hello", "world"));
        assert!(cfg.should_mute("Other", None, "促销广告", ""));
        assert!(!cfg.should_mute("Antigravity", None, "构建完成", ""));
        assert!(cfg.matches_pinned_keyword("mysql error", "", None));
    }

    #[test]
    fn lyrics_lookup_returns_current_and_translation_or_next() {
        let track = LyricsTrack {
            source: "test".into(),
            lines: vec![
                LyricLine {
                    time_ms: 1000,
                    end_ms: 5000,
                    text: "第一句".into(),
                    translation: None,
                    words: Vec::new(),
                },
                LyricLine {
                    time_ms: 5000,
                    end_ms: 9000,
                    text: "Hello".into(),
                    translation: Some("你好".into()),
                    words: vec![
                        LyricWord { start_ms: 5000, duration_ms: 500, text: "Hel".into() },
                        LyricWord { start_ms: 5500, duration_ms: 500, text: "lo".into() },
                    ],
                },
                LyricLine {
                    time_ms: 9000,
                    end_ms: 13000,
                    text: "第三句".into(),
                    translation: None,
                    words: Vec::new(),
                },
            ],
        };
        assert_eq!(track.lines_at(2000), (Some("第一句"), Some("Hello")));
        assert_eq!(track.lines_at(5500), (Some("Hello"), Some("你好")));
        let p = track.lines[1].sweep_progress(5750.0);
        assert!(p > 0.7 && p < 0.9);
    }
}
