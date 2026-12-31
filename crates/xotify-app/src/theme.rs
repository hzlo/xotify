use gpui_kit::{BoxShadow, FontWeight, Hsla, Pixels, point, px, rgba};
use xotify_core::model::{
    AppConfig, CornerStyle, FontWeightOption, LyricsDisplayMode, ThemeMode, ToastSource,
    ToastUrgency,
};

pub const ACCENT_SWATCHES: [&str; 5] = [
    "#3B82F6", // Blue
    "#8B5CF6", // Violet
    "#10B981", // Emerald
    "#F59E0B", // Amber
    "#EC4899", // Rose
];

#[derive(Clone, Copy)]
pub struct Palette {
    pub is_dark: bool,
    pub card_bg: Hsla,
    pub card_bg_hover: Hsla,
    pub card_border: Hsla,
    pub card_rim_top: Hsla,
    pub drawer_bg: Hsla,
    pub chip_bg: Hsla,
    pub divider: Hsla,
    pub text_1: Hsla,
    pub text_2: Hsla,
    pub text_3: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub green: Hsla,
    pub amber: Hsla,
    pub red: Hsla,
    pub purple: Hsla,
    pub wechat: Hsla,
    pub dingtalk: Hsla,
    pub media_pink: Hsla,
}

#[derive(Clone, Copy)]
pub struct BlockMetrics {
    pub card_width: f32,
    pub scale: f32,
    pub stage_pad: f32,
    pub stack_gap: f32,
    pub pad_x: f32,
    pub pad_y: f32,
    pub icon_size: f32,
    pub title_px: f32,
    pub body_px: f32,
    pub meta_px: f32,
    pub title_weight: FontWeight,
    pub body_weight: FontWeight,
    pub meta_weight: FontWeight,
    pub radius_card: Pixels,
    pub radius_icon: Pixels,
}

pub fn to_gpui_weight(w: FontWeightOption) -> FontWeight {
    match w {
        FontWeightOption::Light => FontWeight::LIGHT,
        FontWeightOption::Normal => FontWeight::NORMAL,
        FontWeightOption::Medium => FontWeight::MEDIUM,
        FontWeightOption::Semibold => FontWeight::SEMIBOLD,
        FontWeightOption::Bold => FontWeight::BOLD,
    }
}

impl BlockMetrics {
    pub fn from_config(cfg: &AppConfig) -> Self {
        let s = cfg.card_scale.clamp(0.80, 1.40);
        let w = cfg.card_width.clamp(260.0, 560.0);
        let (rc, ri) = match cfg.corner_style {
            CornerStyle::Rounded => ((18.0 * s.min(1.15)).round(), (11.0 * s.min(1.15)).round()),
            CornerStyle::Normal => (12.0, 8.0),
            CornerStyle::Sharp => (6.0, 5.0),
        };
        Self {
            card_width: w,
            scale: s,
            stage_pad: 10.0,
            stack_gap: (8.0 * s).round(),
            pad_x: (14.0 * s).round(),
            pad_y: (12.0 * s).round(),
            icon_size: (36.0 * s).round(),
            title_px: (cfg.title_font_px * s).clamp(10.0, 28.0),
            body_px: (cfg.body_font_px * s).clamp(9.5, 26.0),
            meta_px: (cfg.meta_font_px * s).clamp(8.5, 22.0),
            title_weight: to_gpui_weight(cfg.title_weight),
            body_weight: to_gpui_weight(cfg.body_weight),
            meta_weight: to_gpui_weight(cfg.meta_weight),
            radius_card: px(rc),
            radius_icon: px(ri),
        }
    }

    pub fn stage_width(&self) -> f32 {
        self.card_width + self.stage_pad * 2.0 + 4.0
    }

    pub fn edge_pill_size(&self) -> f32 {
        (38.0 * self.scale).round().clamp(34.0, 50.0)
    }

    pub fn edge_stage_width(&self) -> f32 {
        self.edge_pill_size() + self.stage_pad * 2.0 + 4.0
    }

    pub fn estimate_media_dock_height(&self, collapsed: bool, lyrics_mode: LyricsDisplayMode) -> f32 {
        if collapsed {
            return self.edge_pill_size();
        }
        let pad_y = (self.pad_y * 0.80).round();
        let header_h = (self.title_px * 1.45).max(20.0);
        let lyrics_h = match lyrics_mode {
            LyricsDisplayMode::Off => 0.0,
            LyricsDisplayMode::Single => (self.body_px * 1.50) + 12.0,
            LyricsDisplayMode::Dual => (self.body_px * 2.85) + 15.0,
        };
        let ctrl_h = (24.0 * self.scale).round().clamp(22.0, 32.0) + 7.0;
        let prog_h = 16.0;
        (pad_y * 2.0 + header_h + lyrics_h + ctrl_h + prog_h + 10.0).ceil()
    }

    pub fn estimate_agent_dock_height(&self, collapsed: bool) -> f32 {
        if collapsed {
            return self.edge_pill_size();
        }
        let meta_h = (self.meta_px * 1.45).max(20.0);
        let title_h = self.title_px * 1.5;
        let body_h = self.body_px * 1.55;
        let content_h = (meta_h + title_h + body_h + 10.0).max(self.icon_size + 6.0);
        (self.pad_y * 2.0 + content_h + 6.0).ceil()
    }

    pub fn estimate_card_height(&self, has_body: bool, is_media: bool, body_chars: usize) -> f32 {
        let meta_h = (self.meta_px * 1.45).max(20.0);
        let title_h = self.title_px * 1.5;
        let chars_per_line = ((self.card_width - self.pad_x * 2.0 - self.icon_size - 16.0)
            / (self.body_px * 0.90))
            .max(10.0) as usize;
        let body_lines = if !has_body {
            0
        } else if body_chars > chars_per_line {
            2
        } else {
            1
        };
        let body_h = (body_lines as f32) * (self.body_px * 1.5);
        let media_ctrl_h = if is_media {
            (26.0 * self.scale).round().clamp(22.0, 34.0) + 10.0
        } else {
            0.0
        };
        let content_h = (meta_h + title_h + body_h + media_ctrl_h + 10.0).max(self.icon_size + 6.0);
        (self.pad_y * 2.0 + content_h + 6.0).ceil()
    }
}

pub fn parse_hex_color(hex: &str, alpha: u8) -> Option<Hsla> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let rgb = u32::from_str_radix(h, 16).ok()?;
    let val = (rgb << 8) | (alpha as u32);
    Some(rgba(val).into())
}

pub fn palette(cfg: &AppConfig) -> Palette {
    let accent = parse_hex_color(&cfg.accent, 0xFF).unwrap_or_else(|| rgba(0x3B82F6FF).into());
    let accent_soft = parse_hex_color(&cfg.accent, 0x29).unwrap_or_else(|| rgba(0x3B82F629).into());
    let is_dark = cfg.theme == ThemeMode::Dark;

    if is_dark {
        let card_alpha = if cfg.translucent { 0xEC } else { 0xFF };
        let card_hover_alpha = if cfg.translucent { 0xF7 } else { 0xFF };
        let drawer_alpha = if cfg.translucent { 0xF2 } else { 0xFF };
        Palette {
            is_dark: true,
            card_bg: rgba(0x161A2400 | card_alpha).into(),
            card_bg_hover: rgba(0x1D223000 | card_hover_alpha).into(),
            card_border: rgba(0xFFFFFF22).into(),
            card_rim_top: rgba(0xFFFFFF30).into(),
            drawer_bg: rgba(0x13172200 | drawer_alpha).into(),
            chip_bg: rgba(0xFFFFFF14).into(),
            divider: rgba(0xFFFFFF16).into(),
            text_1: rgba(0xF8FAFCFF).into(),
            text_2: rgba(0xCBD5E1FF).into(),
            text_3: rgba(0x94A3B8FF).into(),
            accent,
            accent_soft,
            green: rgba(0x10B981FF).into(),
            amber: rgba(0xF59E0BFF).into(),
            red: rgba(0xEF4444FF).into(),
            purple: rgba(0x8B5CF6FF).into(),
            wechat: rgba(0x07C160FF).into(),
            dingtalk: rgba(0x0089FFFF).into(),
            media_pink: rgba(0xEC4899FF).into(),
        }
    } else {
        let card_alpha = if cfg.translucent { 0xF2 } else { 0xFF };
        let card_hover_alpha = if cfg.translucent { 0xFC } else { 0xFF };
        let drawer_alpha = if cfg.translucent { 0xF5 } else { 0xFF };
        Palette {
            is_dark: false,
            card_bg: rgba(0xFFFFFF00 | card_alpha).into(),
            card_bg_hover: rgba(0xFFFFFF00 | card_hover_alpha).into(),
            card_border: rgba(0x0F172A1C).into(),
            card_rim_top: rgba(0xFFFFFFEE).into(),
            drawer_bg: rgba(0xF8FAFC00 | drawer_alpha).into(),
            chip_bg: rgba(0x0F172A0E).into(),
            divider: rgba(0x0F172A14).into(),
            text_1: rgba(0x0F172AFF).into(),
            text_2: rgba(0x475569FF).into(),
            text_3: rgba(0x64748BFF).into(),
            accent,
            accent_soft,
            green: rgba(0x059669FF).into(),
            amber: rgba(0xD97706FF).into(),
            red: rgba(0xDC2626FF).into(),
            purple: rgba(0x7C3AEDFF).into(),
            wechat: rgba(0x07C160FF).into(),
            dingtalk: rgba(0x0089FFFF).into(),
            media_pink: rgba(0xDB2777FF).into(),
        }
    }
}

pub fn source_color(src: ToastSource, p: &Palette) -> Hsla {
    match src {
        ToastSource::WinToast => p.accent,
        ToastSource::Antigravity => p.purple,
        ToastSource::Media => p.media_pink,
        ToastSource::WeChat => p.wechat,
        ToastSource::DingTalk => p.dingtalk,
        ToastSource::XonPipe => rgba(0x0EA5E9FF).into(),
        ToastSource::System => p.accent,
    }
}

pub fn urgency_color(u: ToastUrgency, p: &Palette) -> Option<Hsla> {
    match u {
        ToastUrgency::Normal => None,
        ToastUrgency::Success => Some(p.green),
        ToastUrgency::Warning => Some(p.amber),
        ToastUrgency::Error => Some(p.red),
    }
}

pub fn card_shadows(p: &Palette) -> Vec<BoxShadow> {
    if p.is_dark {
        vec![
            BoxShadow {
                color: rgba(0x00000038).into(),
                offset: point(px(0.), px(2.)),
                blur_radius: px(6.),
                spread_radius: px(0.),
                inset: false,
            },
            BoxShadow {
                color: p.card_rim_top.opacity(0.65),
                offset: point(px(0.), px(1.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            },
        ]
    } else {
        vec![
            BoxShadow {
                color: rgba(0x0F172A18).into(),
                offset: point(px(0.), px(2.)),
                blur_radius: px(6.),
                spread_radius: px(0.),
                inset: false,
            },
            BoxShadow {
                color: p.card_rim_top,
                offset: point(px(0.), px(1.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            },
        ]
    }
}
