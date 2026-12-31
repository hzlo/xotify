use std::{cell::Cell, rc::Rc};

use gpui_kit::{
    Bounds, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, canvas, div, prelude::FluentBuilder as _, px, relative, rgba, svg,
};
use xotify_core::{
    config::{format_hhmm, now_ms},
    im_flash,
    model::{
        ActivateTarget, AgentLivePhase, AgentLiveSnapshot, DockExpandMode, LyricsColorMode,
        LyricsDisplayMode, MediaCommand, ToastPosition,
    },
};

use crate::{
    state::{ActiveToast, LiveMedia, XotifyState},
    theme::{self, BlockMetrics, Palette},
};

pub struct ToastStageView {
    pub state: Entity<XotifyState>,
    media_prog_bounds: Rc<Cell<Bounds<Pixels>>>,
    prog_hover_ratio: Rc<Cell<Option<f32>>>,
}

fn format_mmss(ms: u64) -> String {
    let secs = ms / 1000;
    let m = secs / 60;
    let s = secs % 60;
    format!("{m:02}:{s:02}")
}

impl ToastStageView {
    pub fn new(state: Entity<XotifyState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            media_prog_bounds: Rc::new(Cell::new(Bounds::default())),
            prog_hover_ratio: Rc::new(Cell::new(None)),
        }
    }

    fn render_card(
        &self,
        toast: &ActiveToast,
        p: &Palette,
        m: &BlockMetrics,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = toast.event.id.clone();
        let id_hover = id.clone();
        let id_click = id.clone();
        let id_rclick = id.clone();
        let id_pin = id.clone();
        let id_close = id.clone();

        let src_color = theme::source_color(toast.event.source, p);
        let urg_color = theme::urgency_color(toast.event.urgency, p);
        let is_sticky = toast.is_sticky();
        let is_media = toast.event.media.is_some();
        let time_label = if is_sticky {
            "常驻".to_string()
        } else {
            format_hhmm(toast.event.created_at_ms)
        };
        let ttl_ratio = toast.ttl_ratio();

        let border_col = match urg_color {
            Some(c) if is_sticky => c.opacity(0.52),
            _ => p.card_border,
        };

        let state_hover = self.state.clone();
        let state_click = self.state.clone();
        let state_rclick = self.state.clone();
        let state_pin = self.state.clone();
        let state_close = self.state.clone();

        let icon_text = toast.event.source.short_icon();
        let count = toast.count;

        let mut card = div()
            .id(SharedString::from(format!("toast-card-{}", id)))
            .relative()
            .flex_shrink_0()
            .w(px(m.card_width))
            .rounded(m.radius_card)
            .bg(if toast.paused { p.card_bg_hover } else { p.card_bg })
            .border_1()
            .border_color(border_col)
            .shadow(theme::card_shadows(p))
            .px(px(m.pad_x))
            .py(px(m.pad_y))
            .cursor_pointer()
            .on_hover(move |hovered, _, cx| {
                state_hover.update(cx, |s, cx| {
                    s.set_paused(&id_hover, *hovered);
                    cx.notify();
                });
            })
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                cx.stop_propagation();
                state_rclick.update(cx, |s, cx| {
                    s.dismiss(&id_rclick, true);
                    cx.notify();
                });
            });

        if !is_media {
            card = card.on_click(move |_, _, cx| {
                state_click.update(cx, |s, cx| {
                    s.activate_and_dismiss(&id_click);
                    cx.notify();
                });
            });
        }

        if let Some(uc) = urg_color {
            if is_sticky {
                card = card.child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(px(12.))
                        .bottom(px(12.))
                        .w(px(3.5))
                        .rounded_r(px(4.))
                        .bg(uc),
                );
            }
        }

        let mut row = div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px((11.0 * m.scale).round()));

        let mut icon_box = div()
            .relative()
            .w(px(m.icon_size))
            .h(px(m.icon_size))
            .rounded(m.radius_icon)
            .bg(src_color)
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .text_color(rgba(0xFFFFFFFF))
            .text_size(px((13.5 * m.scale).clamp(11.0, 19.0)))
            .font_weight(FontWeight::NORMAL)
            .child(icon_text);

        if count > 1 {
            icon_box = icon_box.child(
                div()
                    .absolute()
                    .top(px(-5.))
                    .right(px(-6.))
                    .min_w(px(18.))
                    .h(px(18.))
                    .px(px(4.))
                    .rounded(px(999.))
                    .bg(p.red)
                    .border_1()
                    .border_color(p.card_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(rgba(0xFFFFFFFF))
                    .text_size(px(10.))
                    .font_weight(FontWeight::NORMAL)
                    .child(format!("{count}")),
            );
        }

        row = row.child(icon_box);

        let mut meta_left = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .child(
                div()
                    .text_size(px(m.meta_px))
                    .font_weight(m.meta_weight)
                    .text_color(p.text_3)
                    .child(toast.event.app_name.clone()),
            );

        if let Some(ref badge) = toast.event.badge_text {
            let badge_fg = urg_color.unwrap_or(src_color);
            meta_left = meta_left.child(
                div()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(999.))
                    .bg(badge_fg.opacity(0.16))
                    .text_color(badge_fg)
                    .text_size(px((m.meta_px - 0.8).max(9.0)))
                    .font_weight(m.meta_weight)
                    .child(badge.clone()),
            );
        }

        let meta_row = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .w_full()
            .child(meta_left)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(5.))
                    .flex_shrink_0()
                    .child(
                        div()
                            .text_size(px(m.meta_px))
                            .text_color(p.text_3)
                            .child(time_label),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("toast-pin-{}", id_pin)))
                            .w(px(18.))
                            .h(px(18.))
                            .rounded(px(999.))
                            .bg(if is_sticky { p.accent_soft } else { p.chip_bg })
                            .hover(|s| s.bg(p.accent_soft).text_color(p.accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(if is_sticky { p.accent } else { p.text_3 })
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                state_pin.update(cx, |s, cx| {
                                    s.toggle_pin_card(&id_pin);
                                    cx.notify();
                                });
                            })
                            .child(
                                svg()
                                    .path("icons/pin.svg")
                                    .size(px(10.5))
                                    .text_color(if is_sticky { p.accent } else { p.text_3 }),
                            ),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("toast-close-{}", id_close)))
                            .w(px(18.))
                            .h(px(18.))
                            .rounded(px(999.))
                            .bg(p.chip_bg)
                            .hover(|s| s.bg(p.red.opacity(0.20)).text_color(p.red))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(p.text_3)
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                state_close.update(cx, |s, cx| {
                                    s.dismiss(&id_close, true);
                                    cx.notify();
                                });
                            })
                            .child(svg().path("icons/x.svg").size(px(11.)).text_color(p.text_3)),
                    ),
            );

        let mut content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            .child(meta_row)
            .child(
                div()
                    .text_size(px(m.title_px))
                    .font_weight(m.title_weight)
                    .text_color(p.text_1)
                    .truncate()
                    .child(toast.event.title.clone()),
            );

        if !toast.event.body.is_empty() {
            content = content.child(
                div()
                    .text_size(px(m.body_px))
                    .font_weight(m.body_weight)
                    .text_color(p.text_2)
                    .line_height(px(m.body_px * 1.42))
                    .line_clamp(2)
                    .child(toast.event.body.clone()),
            );
        }

        if let Some(ref media) = toast.event.media {
            content = content.child(self.render_transport_controls(&id, media.is_playing, p, m));
        }

        row = row.child(content);
        card = card.child(row);

        if !is_sticky {
            let bar_color = if toast.paused {
                p.accent.opacity(0.28)
            } else {
                p.accent.opacity(0.68)
            };
            card = card.child(
                div()
                    .absolute()
                    .left(px(14.))
                    .right(px(14.))
                    .bottom(px(0.))
                    .h(px(2.5))
                    .rounded(px(999.))
                    .bg(p.divider.opacity(0.4))
                    .child(
                        div()
                            .h_full()
                            .w(relative(ttl_ratio))
                            .rounded(px(999.))
                            .bg(bar_color),
                    ),
            );
        }

        let _ = cx;
        card
    }

    fn render_transport_controls(
        &self,
        id_prefix: &str,
        is_playing: bool,
        p: &Palette,
        m: &BlockMetrics,
    ) -> impl IntoElement {
        let s_prev = self.state.clone();
        let s_play = self.state.clone();
        let s_next = self.state.clone();
        let btn_sz = (26.0 * m.scale).round().clamp(22.0, 34.0);
        let ico_sz = (12.5 * m.scale).round().clamp(11.0, 17.0);
        let play_icon = if is_playing {
            "icons/pause.svg"
        } else {
            "icons/play.svg"
        };

        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .mt(px(6.))
            .child(
                div()
                    .id(SharedString::from(format!("m-prev-{id_prefix}")))
                    .w(px(btn_sz))
                    .h(px(btn_sz))
                    .rounded(px(999.))
                    .bg(p.chip_bg)
                    .hover(|s| s.bg(p.accent_soft))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        s_prev.read(cx).send_media_command(MediaCommand::Previous);
                    })
                    .child(
                        svg()
                            .path("icons/skip-back.svg")
                            .size(px(ico_sz))
                            .text_color(p.text_1),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("m-play-{id_prefix}")))
                    .w(px(btn_sz + 4.0))
                    .h(px(btn_sz))
                    .rounded(px(999.))
                    .bg(p.accent)
                    .hover(|s| s.bg(p.accent.opacity(0.86)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        s_play.read(cx).send_media_command(MediaCommand::PlayPause);
                    })
                    .child(
                        svg()
                            .path(play_icon)
                            .size(px(ico_sz))
                            .text_color(rgba(0xFFFFFFFF)),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("m-next-{id_prefix}")))
                    .w(px(btn_sz))
                    .h(px(btn_sz))
                    .rounded(px(999.))
                    .bg(p.chip_bg)
                    .hover(|s| s.bg(p.accent_soft))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        cx.stop_propagation();
                        s_next.read(cx).send_media_command(MediaCommand::Next);
                    })
                    .child(
                        svg()
                            .path("icons/skip-forward.svg")
                            .size(px(ico_sz))
                            .text_color(p.text_1),
                    ),
            )
    }

    fn render_agent_dock(
        &self,
        agent: &AgentLiveSnapshot,
        collapsed: bool,
        expand_mode: DockExpandMode,
        p: &Palette,
        m: &BlockMetrics,
    ) -> gpui_kit::AnyElement {
        let (phase_label, phase_color) = match agent.phase {
            AgentLivePhase::Running => ("运行中", p.purple),
            AgentLivePhase::Background => ("后台运行中", rgba(0x06B6D4FF).into()),
            AgentLivePhase::Waiting => ("等待确认", p.amber),
        };

        if collapsed {
            let sz = m.edge_pill_size();
            let st_click = self.state.clone();
            let st_hover = self.state.clone();
            return div()
                .id("dock-agent-edge")
                .relative()
                .flex_shrink_0()
                .w(px(sz))
                .h(px(sz))
                .rounded(px((sz * 0.32).round()))
                .bg(p.card_bg.opacity(0.88))
                .border_1()
                .border_color(p.card_border)
                .shadow(theme::card_shadows(p))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(p.card_bg_hover).border_color(phase_color.opacity(0.55)))
                .on_hover(move |hovered, _, cx| {
                    if *hovered && expand_mode == DockExpandMode::Hover {
                        st_hover.update(cx, |s, cx| {
                            s.set_agent_hover(true);
                            cx.notify();
                        });
                    }
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st_click.update(cx, |s, cx| {
                        s.set_agent_collapsed(false);
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .text_size(px((12.0 * m.scale).clamp(10.5, 16.0)))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(p.text_2)
                        .child("AG"),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .right(px(5.))
                        .w(px(6.))
                        .h(px(6.))
                        .rounded(px(999.))
                        .bg(phase_color),
                )
                .into_any_element();
        }

        let elapsed_ms = now_ms().saturating_sub(agent.started_at_ms).max(0) as u64;
        let elapsed_str = format_mmss(elapsed_ms);
        let mut sub = match &agent.workspace {
            Some(ws) => format!("工作区: {ws}"),
            None => "Antigravity 活跃会话".into(),
        };
        if agent.active_count > 1 {
            sub.push_str(&format!(" · 共 {} 个任务", agent.active_count));
        }

        let st_tuck = self.state.clone();
        let st_hover = self.state.clone();
        let st_rclick = self.state.clone();

        div()
            .id("dock-agent-card")
            .relative()
            .flex_shrink_0()
            .w(px(m.card_width))
            .rounded(m.radius_card)
            .bg(p.card_bg)
            .border_1()
            .border_color(phase_color.opacity(0.45))
            .shadow(theme::card_shadows(p))
            .px(px(m.pad_x))
            .py(px(m.pad_y))
            .cursor_pointer()
            .hover(|s| s.bg(p.card_bg_hover))
            .on_hover(move |hovered, _, cx| {
                if expand_mode == DockExpandMode::Hover {
                    st_hover.update(cx, |s, cx| {
                        s.set_agent_hover(*hovered);
                        cx.notify();
                    });
                }
            })
            .on_click(|_, _, _| {
                std::thread::spawn(|| im_flash::activate_target(&ActivateTarget::Antigravity));
            })
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                cx.stop_propagation();
                st_rclick.update(cx, |s, cx| {
                    s.set_agent_collapsed(true);
                    cx.notify();
                });
            })
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(12.))
                    .bottom(px(12.))
                    .w(px(3.5))
                    .rounded_r(px(4.))
                    .bg(phase_color),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px((11.0 * m.scale).round()))
                    .child(
                        div()
                            .w(px(m.icon_size))
                            .h(px(m.icon_size))
                            .rounded(m.radius_icon)
                            .bg(phase_color)
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgba(0xFFFFFFFF))
                            .text_size(px((13.0 * m.scale).clamp(11.0, 18.0)))
                            .font_weight(FontWeight::NORMAL)
                            .child("AG"),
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
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(
                                                div()
                                                    .text_size(px(m.meta_px))
                                                    .font_weight(m.meta_weight)
                                                    .text_color(p.text_3)
                                                    .child("Antigravity"),
                                            )
                                            .child(
                                                div()
                                                    .px(px(6.))
                                                    .py(px(1.))
                                                    .rounded(px(999.))
                                                    .bg(phase_color.opacity(0.18))
                                                    .text_color(phase_color)
                                                    .text_size(px((m.meta_px - 0.8).max(9.0)))
                                                    .font_weight(m.meta_weight)
                                                    .child(phase_label),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(5.))
                                            .child(
                                                div()
                                                    .text_size(px(m.meta_px))
                                                    .text_color(p.text_3)
                                                    .child(elapsed_str),
                                            )
                                            .child(
                                                div()
                                                    .id("dock-agent-tuck")
                                                    .w(px(18.))
                                                    .h(px(18.))
                                                    .rounded(px(999.))
                                                    .bg(p.chip_bg)
                                                    .hover(|s| s.bg(p.accent_soft))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .cursor_pointer()
                                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                                        cx.stop_propagation();
                                                        st_tuck.update(cx, |s, cx| {
                                                            s.set_agent_collapsed(true);
                                                            cx.notify();
                                                        });
                                                    })
                                                    .child(
                                                        svg()
                                                            .path("icons/minus.svg")
                                                            .size(px(11.))
                                                            .text_color(p.text_3),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(m.title_px))
                                    .font_weight(m.title_weight)
                                    .text_color(p.text_1)
                                    .truncate()
                                    .child(agent.title.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(m.body_px))
                                    .font_weight(m.body_weight)
                                    .text_color(p.text_2)
                                    .truncate()
                                    .child(sub),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_media_dock(
        &self,
        lm: &LiveMedia,
        collapsed: bool,
        expand_mode: DockExpandMode,
        lyrics_mode: LyricsDisplayMode,
        lyrics_color: LyricsColorMode,
        p: &Palette,
        m: &BlockMetrics,
    ) -> gpui_kit::AnyElement {
        let playing = lm.snapshot.is_playing;
        let dot_color = if playing { p.green } else { p.text_3 };
        let sweep_fg = match lyrics_color {
            LyricsColorMode::FollowAccent => p.accent,
            LyricsColorMode::White => p.text_1,
            LyricsColorMode::MediaPink => p.media_pink,
        };
        let prog_fg = match lyrics_color {
            LyricsColorMode::FollowAccent => p.accent,
            LyricsColorMode::White => p.accent,
            LyricsColorMode::MediaPink => p.media_pink,
        };

        if collapsed {
            let sz = m.edge_pill_size();
            let st_click = self.state.clone();
            let st_hover = self.state.clone();
            let st_rclick = self.state.clone();
            return div()
                .id("dock-media-edge")
                .relative()
                .flex_shrink_0()
                .w(px(sz))
                .h(px(sz))
                .rounded(px((sz * 0.32).round()))
                .bg(p.card_bg.opacity(0.88))
                .border_1()
                .border_color(p.card_border)
                .shadow(theme::card_shadows(p))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(p.card_bg_hover).border_color(prog_fg.opacity(0.55)))
                .on_hover(move |hovered, _, cx| {
                    if *hovered && expand_mode == DockExpandMode::Hover {
                        st_hover.update(cx, |s, cx| {
                            s.set_media_hover(true);
                            cx.notify();
                        });
                    }
                })
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    st_click.update(cx, |s, cx| {
                        s.set_media_collapsed(false);
                        cx.notify();
                    });
                })
                .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                    cx.stop_propagation();
                    st_rclick.update(cx, |s, cx| {
                        s.dismiss_live_media_until_next();
                        cx.notify();
                    });
                })
                .child(
                    svg()
                        .path("icons/music.svg")
                        .size(px((16.0 * m.scale).round().clamp(13.0, 21.0)))
                        .text_color(if playing { prog_fg } else { p.text_3 }),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .right(px(5.))
                        .w(px(5.5))
                        .h(px(5.5))
                        .rounded(px(999.))
                        .bg(dot_color.opacity(0.85)),
                )
                .into_any_element();
        }

        let pos_ms_f = lm.current_position_ms_f64();
        let pos_ms = pos_ms_f.round() as u64;
        let dur_ms = lm.snapshot.duration_ms;
        let prog_ratio = lm.progress_ratio();
        let hover_ratio = self.prog_hover_ratio.get();
        let hover_ms = hover_ratio.map(|r| (dur_ms as f64 * r as f64).round() as u64);
        let time_txt = if dur_ms > 0 {
            if let Some(hms) = hover_ms {
                format!("{} / {}", format_mmss(hms), format_mmss(dur_ms))
            } else {
                format!("{} / {}", format_mmss(pos_ms), format_mmss(dur_ms))
            }
        } else {
            String::new()
        };

        let sweep_and_sub: Option<(String, f32, Option<String>)> =
            if lyrics_mode == LyricsDisplayMode::Off {
                None
            } else if let Some(ref tr) = lm.lyrics {
                tr.active_at(pos_ms).map(|(cur, sec)| {
                    (
                        cur.text.clone(),
                        cur.sweep_progress(pos_ms_f),
                        if lyrics_mode == LyricsDisplayMode::Dual {
                            sec.map(str::to_string)
                        } else {
                            None
                        },
                    )
                })
            } else if lm.lyrics_loading {
                Some(("正在匹配歌词...".into(), 0.0, None))
            } else {
                None
            };

        let st_tuck = self.state.clone();
        let st_hide = self.state.clone();
        let st_hover = self.state.clone();
        let compact_pad_y = (m.pad_y * 0.80).round();

        let mut content = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(2.))
            // Single sleek header row: Title + muted Artist on left, Tuck/Close on right
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_baseline()
                            .gap(px(6.))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_size(px(m.title_px))
                                    .font_weight(m.title_weight)
                                    .text_color(p.text_1)
                                    .truncate()
                                    .child(lm.snapshot.title.clone()),
                            )
                            .when(!lm.snapshot.artist.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(px((m.body_px - 1.0).max(9.5)))
                                        .font_weight(m.meta_weight)
                                        .text_color(p.text_3)
                                        .truncate()
                                        .child(lm.snapshot.artist.clone()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(5.))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .id("dock-media-tuck")
                                    .w(px(18.))
                                    .h(px(18.))
                                    .rounded(px(999.))
                                    .bg(p.chip_bg)
                                    .hover(|s| s.bg(p.accent_soft))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        st_tuck.update(cx, |s, cx| {
                                            s.set_media_collapsed(true);
                                            cx.notify();
                                        });
                                    })
                                    .child(
                                        svg()
                                            .path("icons/minus.svg")
                                            .size(px(11.))
                                            .text_color(p.text_3),
                                    ),
                            )
                            .child(
                                div()
                                    .id("dock-media-hide")
                                    .w(px(18.))
                                    .h(px(18.))
                                    .rounded(px(999.))
                                    .bg(p.chip_bg)
                                    .hover(|s| s.bg(p.red.opacity(0.20)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                        cx.stop_propagation();
                                        st_hide.update(cx, |s, cx| {
                                            s.dismiss_live_media_until_next();
                                            cx.notify();
                                        });
                                    })
                                    .child(
                                        svg()
                                            .path("icons/x.svg")
                                            .size(px(11.))
                                            .text_color(p.text_3),
                                    ),
                            ),
                    ),
            );

        // Smooth continuous left-to-right sweep karaoke lyrics (identical font weight on both
        // layers so pixels align 1:1 while the top layer clips smoothly at monitor VSync rate).
        if let Some((line_text, sweep_ratio, lyric_secondary)) = sweep_and_sub {
            let sweep_row = div()
                .w_full()
                .overflow_hidden()
                .flex()
                .flex_row()
                .items_center()
                .child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .text_size(px(m.body_px))
                        .font_weight(m.body_weight)
                        .whitespace_nowrap()
                        // Base unsung layer (defines exact pixel width of the lyric string)
                        .child(div().text_color(p.text_3.opacity(0.65)).child(line_text.clone()))
                        // Clipped highlight sweep overlay (pixel-smooth left-to-right fill)
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .bottom_0()
                                .w(relative(sweep_ratio))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_color(sweep_fg)
                                .child(line_text),
                        ),
                );

            let mut lbox = div()
                .mt(px(4.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(8.))
                .bg(p.chip_bg)
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(sweep_row);

            if let Some(l2) = lyric_secondary {
                lbox = lbox.child(
                    div()
                        .text_size(px((m.body_px - 1.0).max(9.5)))
                        .font_weight(m.body_weight)
                        .text_color(p.text_3)
                        .truncate()
                        .child(l2),
                );
            }
            content = content.child(lbox);
        }

        // Controls + real playback progress bar
        let ctrl_row = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(self.render_transport_controls("live-media", playing, p, m))
            .when(!time_txt.is_empty(), |d| {
                d.child(
                    div()
                        .mt(px(5.))
                        .text_size(px((m.meta_px - 0.5).max(8.5)))
                        .font_weight(m.meta_weight)
                        .text_color(if hover_ms.is_some() { prog_fg } else { p.text_3 })
                        .child(time_txt),
                )
            });

        content = content.child(ctrl_row);

        if dur_ms > 0 {
            let bounds_cell = self.media_prog_bounds.clone();
            let bounds_move = self.media_prog_bounds.clone();
            let bounds_click = self.media_prog_bounds.clone();
            let hover_move = self.prog_hover_ratio.clone();
            let hover_leave = self.prog_hover_ratio.clone();
            let st_id_leave = self.state.entity_id();
            let st_id_move = self.state.entity_id();
            let st_seek = self.state.clone();
            let track_h = if hover_ratio.is_some() { 5.0 } else { 3.5 };
            let bar_w = f32::from(self.media_prog_bounds.get().size.width).max(120.0);

            content = content.child(
                div()
                    .id("dock-media-progress")
                    .relative()
                    .mt(px(3.))
                    .w_full()
                    .h(px(14.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .on_hover(move |hovered, _, cx| {
                        if !*hovered {
                            hover_leave.set(None);
                            cx.notify(st_id_leave);
                        }
                    })
                    .on_mouse_move(move |ev, _, cx| {
                        let b = bounds_move.get();
                        let w = f32::from(b.size.width);
                        if w > 4.0 {
                            let rel_x = f32::from(ev.position.x - b.origin.x);
                            let ratio = (rel_x / w).clamp(0.0, 1.0);
                            hover_move.set(Some(ratio));
                            cx.notify(st_id_move);
                        }
                    })
                    .on_mouse_down(MouseButton::Left, move |ev, _, cx| {
                        cx.stop_propagation();
                        let b = bounds_click.get();
                        let w = f32::from(b.size.width);
                        if w > 4.0 {
                            let rel_x = f32::from(ev.position.x - b.origin.x);
                            let ratio = (rel_x / w).clamp(0.0, 1.0) as f64;
                            let target_ms = (dur_ms as f64 * ratio).round() as u64;
                            st_seek.update(cx, |s, cx| {
                                s.seek_media_to(target_ms);
                                cx.notify();
                            });
                        }
                    })
                    .child(
                        div()
                            .w_full()
                            .h(px(track_h))
                            .rounded(px(999.))
                            .bg(p.divider)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(prog_ratio))
                                    .rounded(px(999.))
                                    .bg(prog_fg),
                            ),
                    )
                    .when_some(hover_ratio, |d, hr| {
                        let cx_px = (bar_w * hr).clamp(4.0, (bar_w - 4.0).max(4.0));
                        let tip_x = (cx_px - 20.0).clamp(0.0, (bar_w - 42.0).max(0.0));
                        let hms = (dur_ms as f64 * hr as f64).round() as u64;
                        d.child(
                            div()
                                .absolute()
                                .left(px(cx_px - 4.5))
                                .top(px(2.5))
                                .w(px(9.))
                                .h(px(9.))
                                .rounded(px(999.))
                                .bg(rgba(0xFFFFFFFF))
                                .border_1()
                                .border_color(prog_fg),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(px(tip_x))
                                .top(px(-20.))
                                .px(px(6.))
                                .py(px(1.5))
                                .rounded(px(6.))
                                .bg(p.card_bg_hover)
                                .border_1()
                                .border_color(p.card_border)
                                .text_size(px(10.))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(p.text_1)
                                .child(format_mmss(hms)),
                        )
                    })
                    .child(
                        canvas(
                            move |bounds, _, _| {
                                bounds_cell.set(bounds);
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    ),
            );
        }

        div()
            .id("dock-media-card")
            .relative()
            .flex_shrink_0()
            .w(px(m.card_width))
            .rounded(m.radius_card)
            .bg(p.card_bg)
            .border_1()
            .border_color(p.card_border)
            .shadow(theme::card_shadows(p))
            .px(px(m.pad_x))
            .py(px(compact_pad_y))
            .on_hover(move |hovered, _, cx| {
                if expand_mode == DockExpandMode::Hover {
                    st_hover.update(cx, |s, cx| {
                        s.set_media_hover(*hovered);
                        cx.notify();
                    });
                }
            })
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px((11.0 * m.scale).round()))
                    .child(
                        div()
                            .w(px(m.icon_size))
                            .h(px(m.icon_size))
                            .rounded(m.radius_icon)
                            .bg(p.media_pink)
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                svg()
                                    .path("icons/music.svg")
                                    .size(px((m.icon_size * 0.48).round().clamp(14.0, 22.0)))
                                    .text_color(rgba(0xFFFFFFFF)),
                            ),
                    )
                    .child(content),
            )
            .into_any_element()
    }
}

impl Render for ToastStageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let cfg = s.config.clone();
        let (target_w, target_h) = s.desired_stage_size();
        let stage_hwnd = s.stage_hwnd;
        let has_any = s.has_any_stage_item();
        let vsync_needed = s.needs_vsync_frame();
        let p = theme::palette(&cfg);
        let m = BlockMetrics::from_config(&cfg);
        let max_vis = cfg.max_visible;
        let visible_toasts: Vec<ActiveToast> = s.active.iter().take(max_vis).cloned().collect();
        let hidden_toasts = s.active.len().saturating_sub(max_vis);
        let live_agent = if s.has_visible_live_agent() {
            s.live_agent.clone()
        } else {
            None
        };
        let live_media = if s.has_visible_live_media() {
            s.live_media.clone()
        } else {
            None
        };
        let agent_collapsed = s.is_agent_collapsed();
        let media_collapsed = s.is_media_collapsed();
        let bottom_up = cfg.position == ToastPosition::BottomRight;
        let _ = s;

        if has_any {
            let vp = window.viewport_size();
            let dw = (f32::from(vp.width) - target_w).abs();
            let dh = (f32::from(vp.height) - target_h).abs();
            if dw > 1.5 || dh > 1.5 {
                // Never call GPUI's window.resize() on the frameless WS_POPUP stage:
                // gpui-pre-windows spawns an async SetWindowPos(..., SWP_NOMOVE) inflated by
                // stale WS_OVERLAPPED border_offset, pushing the right edge off-screen.
                crate::win_overlay::position_stage(
                    stage_hwnd,
                    cfg.position,
                    target_w,
                    target_h,
                    cfg.margin_x,
                    cfg.margin_y,
                    true,
                );
            }
        }

        if vsync_needed {
            let st_next = self.state.clone();
            window.on_next_frame(move |_, cx| {
                st_next.update(cx, |s, cx| {
                    if s.tick_toasts() {
                        cx.notify();
                    }
                });
            });
        }

        // Align tucked edge icons cleanly against the anchored screen edge
        let mut root = div()
            .size_full()
            .p(px(m.stage_pad))
            .flex()
            .flex_col()
            .gap(px(m.stack_gap))
            .when(!cfg.font_family.is_empty(), |d| {
                d.font_family(SharedString::from(cfg.font_family.clone()))
            });

        root = match cfg.position {
            ToastPosition::TopRight | ToastPosition::BottomRight => root.items_end(),
            ToastPosition::TopLeft => root.items_start(),
            ToastPosition::TopCenter => root.items_center(),
        };
        if bottom_up {
            root = root.justify_end();
        }

        // Layer 1 (Upper): Ephemeral Event Notification Stream
        if bottom_up {
            for toast in visible_toasts.iter().rev() {
                root = root.child(self.render_card(toast, &p, &m, cx));
            }
        } else {
            for toast in &visible_toasts {
                root = root.child(self.render_card(toast, &p, &m, cx));
            }
        }

        if hidden_toasts > 0 {
            let st_open = self.state.clone();
            root = root.child(
                div()
                    .id("toast-stack-more")
                    .flex_shrink_0()
                    .w(px(m.card_width - 20.0))
                    .h(px(28.))
                    .rounded(px(999.))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.card_border)
                    .shadow(theme::card_shadows(&p))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.5))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(p.text_2)
                    .hover(|st| st.text_color(p.accent).bg(p.card_bg_hover))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        st_open.update(cx, |s, cx| {
                            s.drawer_tab = crate::state::DrawerTab::History;
                            s.set_drawer_open(true);
                            cx.notify();
                        });
                    })
                    .child(format!("还有 {hidden_toasts} 条通知 · 点击查看全部")),
            );
        }

        // Layer 2 (Always Anchored at Bottom): Superordinate Live Dock (Agent + Music)
        if let Some(ref agent) = live_agent {
            root = root.child(self.render_agent_dock(
                agent,
                agent_collapsed,
                cfg.dock_expand_mode,
                &p,
                &m,
            ));
        }

        if let Some(ref lm) = live_media {
            root = root.child(self.render_media_dock(
                lm,
                media_collapsed,
                cfg.dock_expand_mode,
                cfg.lyrics_mode,
                cfg.lyrics_color,
                &p,
                &m,
            ));
        }

        root
    }
}
