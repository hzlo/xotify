use gpui_kit::{
    Context, Entity, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    WindowControlArea, div, prelude::FluentBuilder as _, px, rgba,
};
use xotify_core::{
    config::format_hhmm,
    im_flash,
    model::{
        BlockSizePreset, CornerStyle, DockExpandMode, FontWeightOption, LyricsColorMode,
        LyricsDisplayMode, ThemeMode, ToastPosition, ToastSource,
    },
};

use crate::{
    state::{DemoKind, DrawerTab, XotifyState},
    theme::{self, ACCENT_SWATCHES, Palette},
};

pub struct DrawerView {
    pub state: Entity<XotifyState>,
    available_fonts: Vec<String>,
}

const PREFERRED_FONTS: [&str; 14] = [
    "Microsoft YaHei UI",
    "Noto Sans SC",
    "Segoe UI",
    "PingFang SC",
    "HarmonyOS Sans SC",
    "MiSans",
    "Sarasa UI SC",
    "Source Han Sans SC",
    "LXGW WenKai",
    "Inter",
    "DengXian",
    "SimHei",
    "Cascadia Code",
    "Consolas",
];

impl DrawerView {
    pub fn new(state: Entity<XotifyState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let installed: Vec<String> = cx.text_system().all_font_names();
        let mut picked = Vec::new();
        for pref in PREFERRED_FONTS {
            if let Some(exact) = installed.iter().find(|n| n.eq_ignore_ascii_case(pref)) {
                if !picked.contains(exact) {
                    picked.push(exact.clone());
                }
            }
        }
        // Also append up to 10 extra non-symbol installed fonts for variety
        for name in installed {
            if picked.len() >= 18 {
                break;
            }
            let low = name.to_ascii_lowercase();
            if low.contains("symbol")
                || low.contains("emoji")
                || low.contains("wingding")
                || low.contains("webding")
                || low.contains("mdl2")
                || low.contains("marlett")
                || name.starts_with('@')
            {
                continue;
            }
            if !picked.contains(&name) {
                picked.push(name);
            }
        }
        Self {
            state,
            available_fonts: picked,
        }
    }

    fn pill_seg(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        active: bool,
        p: &Palette,
        on_click: impl Fn(&mut XotifyState, &mut Context<XotifyState>) + 'static,
        state: Entity<XotifyState>,
    ) -> impl IntoElement {
        let bg = if active { p.accent } else { p.chip_bg };
        let fg = if active { rgba(0xFFFFFFFF).into() } else { p.text_2 };
        div()
            .id(id.into())
            .flex_1()
            .h(px(28.))
            .px(px(8.))
            .rounded(px(9.))
            .bg(bg)
            .text_color(fg)
            .text_size(px(12.))
            .font_weight(FontWeight::NORMAL)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| {
                if active {
                    s.bg(p.accent.opacity(0.88))
                } else {
                    s.bg(p.accent_soft).text_color(p.accent)
                }
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                state.update(cx, |s, cx| {
                    on_click(s, cx);
                    cx.notify();
                });
            })
            .child(label.into())
    }

    fn toggle_switch(
        id: impl Into<SharedString>,
        on: bool,
        p: &Palette,
        state: Entity<XotifyState>,
        on_toggle: impl Fn(&mut XotifyState) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id.into())
            .w(px(38.))
            .h(px(22.))
            .rounded(px(999.))
            .bg(if on { p.accent } else { p.divider })
            .p(px(2.))
            .flex()
            .flex_row()
            .items_center()
            .justify_end()
            .when(!on, |d| d.justify_start())
            .cursor_pointer()
            .flex_shrink_0()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                state.update(cx, |s, cx| {
                    on_toggle(s);
                    s.save_config();
                    cx.notify();
                });
            })
            .child(
                div()
                    .w(px(18.))
                    .h(px(18.))
                    .rounded(px(999.))
                    .bg(rgba(0xFFFFFFFF)),
            )
    }

    fn render_history(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let cur_filter = s.history_filter;
        let items: Vec<_> = s
            .history
            .iter()
            .filter(|h| cur_filter.is_none() || Some(h.source) == cur_filter)
            .cloned()
            .collect();
        let _ = s;

        let filters: [(Option<ToastSource>, &str); 6] = [
            (None, "全部"),
            (Some(ToastSource::WinToast), "系统"),
            (Some(ToastSource::Antigravity), "AGY"),
            (Some(ToastSource::WeChat), "微信"),
            (Some(ToastSource::DingTalk), "钉钉"),
            (Some(ToastSource::XonPipe), "XON"),
        ];

        let mut bar = div().flex().flex_row().flex_wrap().gap(px(5.)).mb(px(10.));
        for (idx, (src, label)) in filters.into_iter().enumerate() {
            let active = cur_filter == src;
            let st = self.state.clone();
            bar = bar.child(
                div()
                    .id(SharedString::from(format!("hfilt-{idx}")))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(999.))
                    .bg(if active { p.accent } else { p.chip_bg })
                    .text_color(if active {
                        rgba(0xFFFFFFFF).into()
                    } else {
                        p.text_2
                    })
                    .text_size(px(11.5))
                    .font_weight(FontWeight::NORMAL)
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        st.update(cx, |s, cx| {
                            s.history_filter = src;
                            cx.notify();
                        });
                    })
                    .child(label),
            );
        }

        let mut list = div().flex().flex_col().gap(px(8.));
        if items.is_empty() {
            list = list.child(
                div()
                    .py(px(64.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.5))
                    .text_color(p.text_3)
                    .child("暂无历史通知"),
            );
        } else {
            for (idx, item) in items.into_iter().enumerate() {
                let sc = theme::source_color(item.source, p);
                let target = item.activate_target.clone();
                let st_close = self.state.clone();
                let count = item.count;
                list = list.child(
                    div()
                        .id(SharedString::from(format!("hist-row-{idx}")))
                        .p(px(10.))
                        .rounded(px(14.))
                        .bg(p.chip_bg)
                        .border_1()
                        .border_color(p.divider)
                        .hover(|s| s.bg(p.card_bg_hover).border_color(p.accent.opacity(0.4)))
                        .cursor_pointer()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(10.))
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            let tgt = target.clone();
                            std::thread::spawn(move || im_flash::activate_target(&tgt));
                            st_close.update(cx, |s, cx| {
                                s.set_drawer_open(false);
                                cx.notify();
                            });
                        })
                        .child(
                            div()
                                .w(px(30.))
                                .h(px(30.))
                                .rounded(px(9.))
                                .bg(sc)
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(12.))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(rgba(0xFFFFFFFF))
                                .child(item.source.short_icon()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(
                                                    div()
                                                        .text_size(px(11.))
                                                        .font_weight(FontWeight::NORMAL)
                                                        .text_color(p.text_3)
                                                        .child(item.app_name),
                                                )
                                                .when(count > 1, |d| {
                                                    d.child(
                                                        div()
                                                            .px(px(5.))
                                                            .rounded(px(999.))
                                                            .bg(p.accent_soft)
                                                            .text_color(p.accent)
                                                            .text_size(px(10.))
                                                            .font_weight(FontWeight::NORMAL)
                                                            .child(format!("×{count}")),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.5))
                                                .text_color(p.text_3)
                                                .child(format_hhmm(item.created_at_ms)),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(p.text_1)
                                        .truncate()
                                        .child(item.title),
                                )
                                .when(!item.body.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(p.text_2)
                                            .line_clamp(2)
                                            .child(item.body),
                                    )
                                }),
                        ),
                );
            }
        }

        div().flex().flex_col().child(bar).child(list)
    }

    fn render_sources(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let sw = s.config.sources.clone();
        let pin_media = s.config.pin_media;
        let pin_agent = s.config.pin_agent;
        let fullscreen_dnd = s.config.fullscreen_dnd;
        let auto_start = s.auto_start_enabled;
        let expand_mode = s.config.dock_expand_mode;
        let lyrics_mode = s.config.lyrics_mode;
        let lyrics_color = s.config.lyrics_color;
        let lyrics_online = s.config.lyrics_online;
        let access_label = s.win_toast_access_label();
        let access_ok = s.is_win_toast_allowed();
        let _ = s;

        let make_row = |id: &'static str,
                        title: &'static str,
                        sub: &'static str,
                        on: bool,
                        is_last: bool,
                        toggle: fn(&mut XotifyState)| {
            let st = self.state.clone();
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .py(px(10.))
                .when(!is_last, |d| d.border_b_1().border_color(p.divider))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(p.text_1)
                                .child(title),
                        )
                        .child(div().text_size(px(11.)).text_color(p.text_3).child(sub)),
                )
                .child(Self::toggle_switch(id, on, p, st, toggle))
        };

        let st_auth = self.state.clone();
        let auth_card = div()
            .p(px(12.))
            .rounded(px(14.))
            .bg(p.chip_bg)
            .border_1()
            .border_color(p.divider)
            .mb(px(10.))
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(p.text_1)
                            .child("Windows 通知权限"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(if access_ok { p.green } else { p.amber })
                            .child(access_label),
                    ),
            )
            .when(!access_ok, |d| {
                d.child(
                    div()
                        .id("btn-req-win-auth")
                        .px(px(10.))
                        .py(px(5.))
                        .rounded(px(999.))
                        .bg(p.accent)
                        .text_color(rgba(0xFFFFFFFF))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::NORMAL)
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            cx.stop_propagation();
                            st_auth.read(cx).request_win_toast_access();
                        })
                        .child("请求授权"),
                )
            });

        let pin_card = div()
            .px(px(12.))
            .rounded(px(14.))
            .bg(p.chip_bg)
            .border_1()
            .border_color(p.divider)
            .mb(px(10.))
            .flex()
            .flex_col()
            .child(make_row(
                "sw-auto-start",
                "开机自启",
                "随 Windows 登录静默启动到托盘（写入当前用户启动项，免管理员权限）",
                auto_start,
                false,
                |s| s.toggle_auto_start(),
            ))
            .child(make_row(
                "sw-fullscreen-dnd",
                "全屏 / 游戏免打扰",
                "LOL 等全屏游戏或全屏视频时自动隐藏浮窗，通知照常记入历史",
                fullscreen_dnd,
                false,
                |s| {
                    s.config.fullscreen_dnd = !s.config.fullscreen_dnd;
                    s.poll_fullscreen_state();
                    s.save_config();
                },
            ))
            .child(make_row(
                "pin-agent",
                "Agent 在办沉底常驻",
                "有任务在跑时沉底常驻，跑完自动撤掉并弹完成通知",
                pin_agent,
                false,
                |s| s.toggle_pin_agent(),
            ))
            .child(make_row(
                "pin-media",
                "音乐播放器沉底常驻",
                "始终锚定最底，可缩成边缘小图标，退出播放器自动收起",
                pin_media,
                false,
                |s| s.toggle_pin_media(),
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(p.divider)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(p.text_1)
                                    .child("贴边图标展开"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(p.text_3)
                                    .child("点卡片右上角 − 可收起贴边"),
                            ),
                    )
                    .child(
                        div()
                            .w(px(146.))
                            .flex()
                            .flex_row()
                            .gap(px(4.))
                            .child(Self::pill_seg(
                                "exp-click",
                                DockExpandMode::Click.label(),
                                expand_mode == DockExpandMode::Click,
                                p,
                                |s, _| s.set_dock_expand_mode(DockExpandMode::Click),
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "exp-hover",
                                DockExpandMode::Hover.label(),
                                expand_mode == DockExpandMode::Hover,
                                p,
                                |s, _| s.set_dock_expand_mode(DockExpandMode::Hover),
                                self.state.clone(),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(p.divider)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(p.text_1)
                                    .child("同步歌词显示"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(p.text_3)
                                    .child("双行优先显示译文或下一句"),
                            ),
                    )
                    .child(
                        div()
                            .w(px(146.))
                            .flex()
                            .flex_row()
                            .gap(px(4.))
                            .child(Self::pill_seg(
                                "lyr-off",
                                LyricsDisplayMode::Off.label(),
                                lyrics_mode == LyricsDisplayMode::Off,
                                p,
                                |s, _| s.set_lyrics_mode(LyricsDisplayMode::Off),
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "lyr-1",
                                LyricsDisplayMode::Single.label(),
                                lyrics_mode == LyricsDisplayMode::Single,
                                p,
                                |s, _| s.set_lyrics_mode(LyricsDisplayMode::Single),
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "lyr-2",
                                LyricsDisplayMode::Dual.label(),
                                lyrics_mode == LyricsDisplayMode::Dual,
                                p,
                                |s, _| s.set_lyrics_mode(LyricsDisplayMode::Dual),
                                self.state.clone(),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .py(px(10.))
                    .border_b_1()
                    .border_color(p.divider)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(p.text_1)
                                    .child("歌词高亮色"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(p.text_3)
                                    .child("扫色高亮与进度条配色"),
                            ),
                    )
                    .child(
                        div()
                            .w(px(176.))
                            .flex()
                            .flex_row()
                            .gap(px(4.))
                            .child(Self::pill_seg(
                                "lc-acc",
                                LyricsColorMode::FollowAccent.label(),
                                lyrics_color == LyricsColorMode::FollowAccent,
                                p,
                                |s, _| s.set_lyrics_color(LyricsColorMode::FollowAccent),
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "lc-white",
                                LyricsColorMode::White.label(),
                                lyrics_color == LyricsColorMode::White,
                                p,
                                |s, _| s.set_lyrics_color(LyricsColorMode::White),
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "lc-pink",
                                LyricsColorMode::MediaPink.label(),
                                lyrics_color == LyricsColorMode::MediaPink,
                                p,
                                |s, _| s.set_lyrics_color(LyricsColorMode::MediaPink),
                                self.state.clone(),
                            )),
                    ),
            )
            .child(make_row(
                "sw-lyrics-online",
                "在线歌词源（酷狗 KRC + 网易云 + LRCLIB）",
                "优先匹配酷狗逐字 KRC，缓存至本地 lyrics-cache",
                lyrics_online,
                true,
                |s| s.config.lyrics_online = !s.config.lyrics_online,
            ));

        let switches_card = div()
            .px(px(12.))
            .rounded(px(14.))
            .bg(p.chip_bg)
            .border_1()
            .border_color(p.divider)
            .mb(px(10.))
            .flex()
            .flex_col()
            .child(make_row(
                "sw-win",
                "Windows 原生通知接管",
                "配合系统请勿打扰替代原生横幅",
                sw.win_toast,
                false,
                |s| s.config.sources.win_toast = !s.config.sources.win_toast,
            ))
            .child(make_row(
                "sw-agy",
                "Antigravity 状态监听",
                "只读本地会话库，完成/等待/报错时提醒",
                sw.antigravity,
                false,
                |s| s.config.sources.antigravity = !s.config.sources.antigravity,
            ))
            .child(make_row(
                "sw-media",
                "EchoMusic 媒体切歌浮窗",
                "Windows SMTC，切歌时短时显示并可播控",
                sw.media,
                false,
                |s| s.config.sources.media = !s.config.sources.media,
            ))
            .child(make_row(
                "sw-wx",
                "微信提醒",
                "安全任务栏闪动捕获，不修改微信内存",
                sw.wechat,
                false,
                |s| s.config.sources.wechat = !s.config.sources.wechat,
            ))
            .child(make_row(
                "sw-dd",
                "钉钉提醒",
                "任务栏闪动捕获，点击直达钉钉窗口",
                sw.dingtalk,
                false,
                |s| s.config.sources.dingtalk = !s.config.sources.dingtalk,
            ))
            .child(make_row(
                "sw-xon",
                "XON 本地管道推送",
                r"\\.\pipe\xotify 接收外部服务通知",
                sw.xon_pipe,
                true,
                |s| s.config.sources.xon_pipe = !s.config.sources.xon_pipe,
            ));

        // Quick test buttons
        let demos: [(&str, DemoKind); 6] = [
            ("AGY 运行中", DemoKind::AgyRunning),
            ("AGY 完成", DemoKind::AgyDone),
            ("EchoMusic", DemoKind::Media),
            ("系统通知", DemoKind::WinToast),
            ("微信聚合", DemoKind::WeChat),
            ("XON 报错", DemoKind::XonError),
        ];
        let mut demo_grid = div().flex().flex_row().flex_wrap().gap(px(6.));
        for (i, (label, kind)) in demos.into_iter().enumerate() {
            let st = self.state.clone();
            demo_grid = demo_grid.child(
                div()
                    .id(SharedString::from(format!("demo-btn-{i}")))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(10.))
                    .bg(p.chip_bg)
                    .border_1()
                    .border_color(p.divider)
                    .hover(|s| s.bg(p.accent_soft).text_color(p.accent))
                    .text_size(px(11.5))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(p.text_1)
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        st.update(cx, |s, cx| {
                            s.fire_demo(kind);
                            cx.notify();
                        });
                    })
                    .child(label),
            );
        }

        div()
            .flex()
            .flex_col()
            .child(auth_card)
            .child(pin_card)
            .child(switches_card)
            .child(
                div()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(p.text_3)
                    .mb(px(6.))
                    .child("快速发送测试卡片"),
            )
            .child(demo_grid)
    }

    fn render_appearance(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let cfg = self.state.read(cx).config.clone();

        let step_btn = |id: &'static str,
                        label: &'static str,
                        on_click: fn(&mut XotifyState)| {
            let st = self.state.clone();
            div()
                .id(id)
                .w(px(28.))
                .h(px(26.))
                .rounded(px(8.))
                .bg(p.chip_bg)
                .border_1()
                .border_color(p.divider)
                .hover(|s| s.bg(p.accent_soft).text_color(p.accent))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .font_weight(FontWeight::NORMAL)
                .text_color(p.text_1)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        on_click(s);
                        cx.notify();
                    });
                })
                .child(label)
        };

        // Block size card (User specifically requested adjustable block size!)
        let block_card = div()
            .p(px(12.))
            .rounded(px(14.))
            .bg(p.chip_bg)
            .border_1()
            .border_color(p.divider)
            .mb(px(10.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(p.text_1)
                    .child("卡片块大小"),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(5.))
                    .child(Self::pill_seg(
                        "bs-compact",
                        BlockSizePreset::Compact.label(),
                        cfg.block_size == BlockSizePreset::Compact,
                        p,
                        |s, _| s.set_block_preset(BlockSizePreset::Compact),
                        self.state.clone(),
                    ))
                    .child(Self::pill_seg(
                        "bs-normal",
                        BlockSizePreset::Normal.label(),
                        cfg.block_size == BlockSizePreset::Normal,
                        p,
                        |s, _| s.set_block_preset(BlockSizePreset::Normal),
                        self.state.clone(),
                    ))
                    .child(Self::pill_seg(
                        "bs-large",
                        BlockSizePreset::Large.label(),
                        cfg.block_size == BlockSizePreset::Large,
                        p,
                        |s, _| s.set_block_preset(BlockSizePreset::Large),
                        self.state.clone(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.text_2)
                            .child("卡片宽度"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(step_btn("w-dec", "−", |s| s.adjust_width(-20.0)))
                            .child(
                                div()
                                    .w(px(56.))
                                    .text_center()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(p.text_1)
                                    .child(format!("{} px", cfg.card_width.round() as i32)),
                            )
                            .child(step_btn("w-inc", "+", |s| s.adjust_width(20.0))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.text_2)
                            .child("内容比例"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(step_btn("sc-dec", "−", |s| s.adjust_scale(-0.05)))
                            .child(
                                div()
                                    .w(px(56.))
                                    .text_center()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(p.text_1)
                                    .child(format!("{}%", (cfg.card_scale * 100.0).round() as i32)),
                            )
                            .child(step_btn("sc-inc", "+", |s| s.adjust_scale(0.05))),
                    ),
            );

        // Position + Theme + Corner + Accent card
        let mut swatches = div().flex().flex_row().items_center().gap(px(8.));
        for (i, hex) in ACCENT_SWATCHES.iter().enumerate() {
            let active = cfg.accent.eq_ignore_ascii_case(hex);
            let col = theme::parse_hex_color(hex, 0xFF).unwrap_or(p.accent);
            let st = self.state.clone();
            let hex_s = (*hex).to_string();
            swatches = swatches.child(
                div()
                    .id(SharedString::from(format!("acc-{i}")))
                    .w(px(20.))
                    .h(px(20.))
                    .rounded(px(999.))
                    .bg(col)
                    .border_2()
                    .border_color(if active {
                        p.text_1
                    } else {
                        rgba(0x00000000).into()
                    })
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let h = hex_s.clone();
                        st.update(cx, |s, cx| {
                            s.config.accent = h.clone();
                            s.save_config();
                            cx.notify();
                        });
                    }),
            );
        }

        let style_card = div()
            .p(px(12.))
            .rounded(px(14.))
            .bg(p.chip_bg)
            .border_1()
            .border_color(p.divider)
            .mb(px(10.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_size(px(12.)).text_color(p.text_2).child("弹出位置"))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(5.))
                            .child(Self::pill_seg(
                                "pos-tr",
                                ToastPosition::TopRight.label(),
                                cfg.position == ToastPosition::TopRight,
                                p,
                                |s, _| s.set_position(ToastPosition::TopRight),
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "pos-br",
                                ToastPosition::BottomRight.label(),
                                cfg.position == ToastPosition::BottomRight,
                                p,
                                |s, _| s.set_position(ToastPosition::BottomRight),
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "pos-tc",
                                ToastPosition::TopCenter.label(),
                                cfg.position == ToastPosition::TopCenter,
                                p,
                                |s, _| s.set_position(ToastPosition::TopCenter),
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "pos-tl",
                                ToastPosition::TopLeft.label(),
                                cfg.position == ToastPosition::TopLeft,
                                p,
                                |s, _| s.set_position(ToastPosition::TopLeft),
                                self.state.clone(),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(5.))
                    .child(Self::pill_seg(
                        "th-dark",
                        "深色",
                        cfg.theme == ThemeMode::Dark,
                        p,
                        |s, _| s.set_theme(ThemeMode::Dark),
                        self.state.clone(),
                    ))
                    .child(Self::pill_seg(
                        "th-light",
                        "浅色",
                        cfg.theme == ThemeMode::Light,
                        p,
                        |s, _| s.set_theme(ThemeMode::Light),
                        self.state.clone(),
                    ))
                    .child(Self::pill_seg(
                        "mat-trans",
                        if cfg.translucent { "半透明" } else { "纯色" },
                        cfg.translucent,
                        p,
                        |s, _| {
                            s.config.translucent = !s.config.translucent;
                            s.save_config();
                        },
                        self.state.clone(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(5.))
                    .child(Self::pill_seg(
                        "cr-round",
                        "圆润",
                        cfg.corner_style == CornerStyle::Rounded,
                        p,
                        |s, _| s.set_corner(CornerStyle::Rounded),
                        self.state.clone(),
                    ))
                    .child(Self::pill_seg(
                        "cr-norm",
                        "标准",
                        cfg.corner_style == CornerStyle::Normal,
                        p,
                        |s, _| s.set_corner(CornerStyle::Normal),
                        self.state.clone(),
                    ))
                    .child(Self::pill_seg(
                        "cr-sharp",
                        "硬朗",
                        cfg.corner_style == CornerStyle::Sharp,
                        p,
                        |s, _| s.set_corner(CornerStyle::Sharp),
                        self.state.clone(),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(12.)).text_color(p.text_2).child("强调色"))
                    .child(swatches),
            );

        // TTL & Max visible
        let behavior_card = div()
            .p(px(12.))
            .rounded(px(14.))
            .bg(p.chip_bg)
            .border_1()
            .border_color(p.divider)
            .mb(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(12.)).text_color(p.text_2).child("停留时长"))
                    .child(
                        div()
                            .w(px(156.))
                            .flex()
                            .flex_row()
                            .gap(px(4.))
                            .child(Self::pill_seg(
                                "ttl-3",
                                "3s",
                                cfg.default_ttl_ms == 3000,
                                p,
                                |s, _| {
                                    s.config.default_ttl_ms = 3000;
                                    s.save_config();
                                },
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "ttl-5",
                                "5s",
                                cfg.default_ttl_ms == 5000,
                                p,
                                |s, _| {
                                    s.config.default_ttl_ms = 5000;
                                    s.save_config();
                                },
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "ttl-8",
                                "8s",
                                cfg.default_ttl_ms == 8000,
                                p,
                                |s, _| {
                                    s.config.default_ttl_ms = 8000;
                                    s.save_config();
                                },
                                self.state.clone(),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(12.)).text_color(p.text_2).child("同屏上限"))
                    .child(
                        div()
                            .w(px(156.))
                            .flex()
                            .flex_row()
                            .gap(px(4.))
                            .child(Self::pill_seg(
                                "mv-2",
                                "2",
                                cfg.max_visible == 2,
                                p,
                                |s, _| {
                                    s.config.max_visible = 2;
                                    s.save_config();
                                },
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "mv-3",
                                "3",
                                cfg.max_visible == 3,
                                p,
                                |s, _| {
                                    s.config.max_visible = 3;
                                    s.save_config();
                                },
                                self.state.clone(),
                            ))
                            .child(Self::pill_seg(
                                "mv-4",
                                "4",
                                cfg.max_visible == 4,
                                p,
                                |s, _| {
                                    s.config.max_visible = 4;
                                    s.save_config();
                                },
                                self.state.clone(),
                            )),
                    ),
            );

        let st_preview = self.state.clone();
        let preview_btn = div()
            .id("btn-preview-card")
            .w_full()
            .h(px(34.))
            .rounded(px(11.))
            .bg(p.accent)
            .hover(|s| s.bg(p.accent.opacity(0.88)))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.5))
            .font_weight(FontWeight::NORMAL)
            .text_color(rgba(0xFFFFFFFF))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                st_preview.update(cx, |s, cx| {
                    s.fire_next_demo();
                    cx.notify();
                });
            })
            .child("发一条预览卡片");

        div()
            .flex()
            .flex_col()
            .child(block_card)
            .child(style_card)
            .child(behavior_card)
            .child(preview_btn)
    }

    fn render_typography(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let cfg = self.state.read(cx).config.clone();

        let step_btn = |id: &'static str, label: &'static str, on_click: fn(&mut XotifyState)| {
            let st = self.state.clone();
            div()
                .id(id)
                .w(px(28.))
                .h(px(26.))
                .rounded(px(8.))
                .bg(p.chip_bg)
                .border_1()
                .border_color(p.divider)
                .hover(|s| s.bg(p.accent_soft).text_color(p.accent))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .font_weight(FontWeight::NORMAL)
                .text_color(p.text_1)
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        on_click(s);
                        cx.notify();
                    });
                })
                .child(label)
        };

        // 1. Font family selector (System default + auto-detected installed fonts)
        let mut font_pills = div().flex().flex_row().flex_wrap().gap(px(6.));
        let st_def = self.state.clone();
        let is_default = cfg.font_family.is_empty();
        font_pills = font_pills.child(
            div()
                .id("font-opt-default")
                .px(px(10.))
                .py(px(5.))
                .rounded(px(9.))
                .bg(if is_default { p.accent } else { p.chip_bg })
                .text_color(if is_default {
                    rgba(0xFFFFFFFF).into()
                } else {
                    p.text_2
                })
                .border_1()
                .border_color(if is_default { p.accent } else { p.divider })
                .text_size(px(11.5))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st_def.update(cx, |s, cx| {
                        s.set_font_family(String::new());
                        cx.notify();
                    });
                })
                .child("系统默认"),
        );

        for (i, fname) in self.available_fonts.iter().enumerate() {
            let active = cfg.font_family.eq_ignore_ascii_case(fname);
            let st = self.state.clone();
            let f_clone = fname.clone();
            font_pills = font_pills.child(
                div()
                    .id(SharedString::from(format!("font-opt-{i}")))
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(9.))
                    .bg(if active { p.accent } else { p.chip_bg })
                    .text_color(if active {
                        rgba(0xFFFFFFFF).into()
                    } else {
                        p.text_2
                    })
                    .border_1()
                    .border_color(if active { p.accent } else { p.divider })
                    .font_family(SharedString::from(fname.clone()))
                    .text_size(px(11.5))
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        let f = f_clone.clone();
                        st.update(cx, |s, cx| {
                            s.set_font_family(f.clone());
                            cx.notify();
                        });
                    })
                    .child(fname.clone()),
            );
        }

        let font_card = div()
            .p(px(12.))
            .rounded(px(14.))
            .bg(p.chip_bg)
            .border_1()
            .border_color(p.divider)
            .mb(px(10.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(12.)).text_color(p.text_1).child("界面与卡片字体"))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.text_3)
                            .child(if cfg.font_family.is_empty() {
                                "当前: 系统默认".into()
                            } else {
                                format!("当前: {}", cfg.font_family)
                            }),
                    ),
            )
            .child(font_pills);

        // 2. Per-role Font Sizes (Title / Body & Lyrics / Meta)
        let size_row = |label: &'static str,
                        sub: &'static str,
                        val: f32,
                        dec_id: &'static str,
                        inc_id: &'static str,
                        dec_fn: fn(&mut XotifyState),
                        inc_fn: fn(&mut XotifyState),
                        is_last: bool| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .py(px(8.))
                .when(!is_last, |d| d.border_b_1().border_color(p.divider))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(div().text_size(px(12.)).text_color(p.text_1).child(label))
                        .child(div().text_size(px(10.5)).text_color(p.text_3).child(sub)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(step_btn(dec_id, "−", dec_fn))
                        .child(
                            div()
                                .w(px(54.))
                                .text_center()
                                .text_size(px(12.))
                                .text_color(p.text_1)
                                .child(format!("{val:.1} px")),
                        )
                        .child(step_btn(inc_id, "+", inc_fn)),
                )
        };

        let sizes_card = div()
            .px(px(12.))
            .py(px(4.))
            .rounded(px(14.))
            .bg(p.chip_bg)
            .border_1()
            .border_color(p.divider)
            .mb(px(10.))
            .flex()
            .flex_col()
            .child(size_row(
                "标题字号",
                "通知标题、歌名、Agent 会话名",
                cfg.title_font_px,
                "fs-t-dec",
                "fs-t-inc",
                |s| s.adjust_title_font(-0.5),
                |s| s.adjust_title_font(0.5),
                false,
            ))
            .child(size_row(
                "正文与歌词字号",
                "通知正文、逐字歌词、工作区说明",
                cfg.body_font_px,
                "fs-b-dec",
                "fs-b-inc",
                |s| s.adjust_body_font(-0.5),
                |s| s.adjust_body_font(0.5),
                false,
            ))
            .child(size_row(
                "辅助信息字号",
                "应用名、歌手名、时间、状态标签",
                cfg.meta_font_px,
                "fs-m-dec",
                "fs-m-inc",
                |s| s.adjust_meta_font(-0.5),
                |s| s.adjust_meta_font(0.5),
                true,
            ));

        // 3. Per-role Font Weights
        let all_weights = [
            FontWeightOption::Light,
            FontWeightOption::Normal,
            FontWeightOption::Medium,
            FontWeightOption::Semibold,
            FontWeightOption::Bold,
        ];
        let weight_row = |prefix: &'static str,
                          label: &'static str,
                          current: FontWeightOption,
                          setter: fn(&mut XotifyState, FontWeightOption),
                          is_last: bool| {
            let mut seg = div().w(px(268.)).flex().flex_row().gap(px(4.));
            for (idx, wopt) in all_weights.into_iter().enumerate() {
                let st = self.state.clone();
                seg = seg.child(Self::pill_seg(
                    SharedString::from(format!("fw-{prefix}-{idx}")),
                    wopt.label(),
                    current == wopt,
                    p,
                    move |s, _| {
                        setter(s, wopt);
                        s.save_config();
                    },
                    st,
                ));
            }
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .py(px(9.))
                .when(!is_last, |d| d.border_b_1().border_color(p.divider))
                .child(div().text_size(px(12.)).text_color(p.text_1).child(label))
                .child(seg)
        };

        let weights_card = div()
            .px(px(12.))
            .py(px(4.))
            .rounded(px(14.))
            .bg(p.chip_bg)
            .border_1()
            .border_color(p.divider)
            .mb(px(12.))
            .flex()
            .flex_col()
            .child(weight_row(
                "title",
                "标题字重",
                cfg.title_weight,
                |s, w| s.config.title_weight = w,
                false,
            ))
            .child(weight_row(
                "body",
                "正文与歌词字重",
                cfg.body_weight,
                |s, w| s.config.body_weight = w,
                false,
            ))
            .child(weight_row(
                "meta",
                "辅助信息字重",
                cfg.meta_weight,
                |s, w| s.config.meta_weight = w,
                true,
            ));

        let st_reset = self.state.clone();
        let reset_btn = div()
            .id("btn-reset-typo")
            .w_full()
            .h(px(32.))
            .rounded(px(10.))
            .bg(p.chip_bg)
            .border_1()
            .border_color(p.divider)
            .hover(|s| s.bg(p.accent_soft).text_color(p.accent))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.))
            .text_color(p.text_2)
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                st_reset.update(cx, |s, cx| {
                    s.reset_typography();
                    cx.notify();
                });
            })
            .child("恢复默认字体与排版");

        div()
            .flex()
            .flex_col()
            .child(font_card)
            .child(sizes_card)
            .child(weights_card)
            .child(reset_btn)
    }
}

impl Render for DrawerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let cfg = s.config.clone();
        let tab = s.drawer_tab;
        let cards_hidden = s.cards_hidden;
        let hist_count = s.history.len();
        let _ = s;
        let p = theme::palette(&cfg);

        let st_clear = self.state.clone();
        let st_hide = self.state.clone();
        let st_preview = self.state.clone();
        let st_close = self.state.clone();
        let st_esc = self.state.clone();

        let page_title = match tab {
            DrawerTab::History => format!("历史通知 ({hist_count})"),
            DrawerTab::Sources => "数据源与沉底常驻".into(),
            DrawerTab::Appearance => "卡片尺寸与外观".into(),
            DrawerTab::Typography => "字体与排版".into(),
        };

        // Standard draggable desktop titlebar
        let titlebar = div()
            .h(px(40.))
            .w_full()
            .px(px(14.))
            .border_b_1()
            .border_color(p.divider)
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .w(px(20.))
                            .h(px(20.))
                            .rounded(px(6.))
                            .bg(p.accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(rgba(0xFFFFFFFF))
                            .child("Xo"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(p.text_1)
                            .child("Xotify"),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.text_3)
                            .child(format!("·  {page_title}")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .when(tab == DrawerTab::History && hist_count > 0, |d| {
                        d.child(
                            div()
                                .id("btn-clear-hist")
                                .px(px(10.))
                                .h(px(24.))
                                .rounded(px(999.))
                                .bg(p.chip_bg)
                                .hover(|s| s.bg(p.red.opacity(0.18)).text_color(p.red))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.5))
                                .text_color(p.text_2)
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                    cx.stop_propagation();
                                    st_clear.update(cx, |s, cx| {
                                        s.clear_history();
                                        cx.notify();
                                    });
                                })
                                .child("清空历史"),
                        )
                    })
                    .child(
                        div()
                            .id("btn-min-drawer")
                            .w(px(26.))
                            .h(px(24.))
                            .rounded(px(6.))
                            .hover(|s| s.bg(p.chip_bg))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(p.text_2)
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, win, cx| {
                                cx.stop_propagation();
                                win.minimize_window();
                            })
                            .child("−"),
                    )
                    .child(
                        div()
                            .id("btn-close-drawer")
                            .w(px(26.))
                            .h(px(24.))
                            .rounded(px(6.))
                            .hover(|s| s.bg(p.red.opacity(0.22)).text_color(p.red))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.))
                            .text_color(p.text_2)
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                st_close.update(cx, |s, cx| {
                                    s.set_drawer_open(false);
                                    cx.notify();
                                });
                            })
                            .child("×"),
                    ),
            );

        let nav_item = |id: &'static str, label: &'static str, target: DrawerTab| {
            let active = tab == target;
            let st = self.state.clone();
            div()
                .id(id)
                .w_full()
                .h(px(34.))
                .px(px(12.))
                .rounded(px(9.))
                .bg(if active { p.accent_soft } else { rgba(0x00000000).into() })
                .text_color(if active { p.accent } else { p.text_2 })
                .hover(move |s| {
                    if active {
                        s.bg(p.accent_soft)
                    } else {
                        s.bg(p.chip_bg).text_color(p.text_1)
                    }
                })
                .flex()
                .flex_row()
                .items_center()
                .text_size(px(12.5))
                .font_weight(if active {
                    FontWeight::NORMAL
                } else {
                    FontWeight::NORMAL
                })
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| {
                        s.drawer_tab = target;
                        cx.notify();
                    });
                })
                .child(label)
        };

        let sidebar = div()
            .w(px(172.))
            .h_full()
            .p(px(12.))
            .border_r_1()
            .border_color(p.divider)
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(nav_item("nav-hist", "历史通知", DrawerTab::History))
                    .child(nav_item("nav-src", "数据源与常驻", DrawerTab::Sources))
                    .child(nav_item("nav-app", "尺寸与外观", DrawerTab::Appearance))
                    .child(nav_item("nav-typo", "字体与排版", DrawerTab::Typography)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(p.divider)
                    .child(
                        div()
                            .id("btn-toggle-hide")
                            .w_full()
                            .h(px(30.))
                            .rounded(px(9.))
                            .bg(if cards_hidden { p.accent_soft } else { p.chip_bg })
                            .hover(|s| s.bg(p.accent_soft).text_color(p.accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(if cards_hidden { p.accent } else { p.text_2 })
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                st_hide.update(cx, |s, cx| {
                                    s.toggle_cards_hidden();
                                    cx.notify();
                                });
                            })
                            .child(if cards_hidden {
                                "恢复浮窗 (Alt+H)"
                            } else {
                                "隐藏浮窗 (Alt+H)"
                            }),
                    )
                    .child(
                        div()
                            .id("btn-side-preview")
                            .w_full()
                            .h(px(30.))
                            .rounded(px(9.))
                            .bg(p.accent)
                            .hover(|s| s.bg(p.accent.opacity(0.88)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(rgba(0xFFFFFFFF))
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.stop_propagation();
                                st_preview.update(cx, |s, cx| {
                                    s.fire_next_demo();
                                    cx.notify();
                                });
                            })
                            .child("发一条测试卡片"),
                    ),
            );

        let body_content: gpui_kit::AnyElement = match tab {
            DrawerTab::History => self.render_history(&p, cx).into_any_element(),
            DrawerTab::Sources => self.render_sources(&p, cx).into_any_element(),
            DrawerTab::Appearance => self.render_appearance(&p, cx).into_any_element(),
            DrawerTab::Typography => self.render_typography(&p, cx).into_any_element(),
        };

        div()
            .id("xotify-drawer-root")
            .size_full()
            .bg(p.drawer_bg)
            .when(!cfg.font_family.is_empty(), |d| {
                d.font_family(SharedString::from(cfg.font_family.clone()))
            })
            .flex()
            .flex_col()
            .on_key_down(move |ev, _, cx| {
                if ev.keystroke.key == "escape" {
                    st_esc.update(cx, |s, cx| {
                        s.set_drawer_open(false);
                        cx.notify();
                    });
                }
            })
            .child(titlebar)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .child(sidebar)
                    .child(
                        div()
                            .id("drawer-scroll-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(px(16.))
                            .child(body_content),
                    ),
            )
    }
}
