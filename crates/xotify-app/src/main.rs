#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod drawer;
mod state;
mod theme;
mod toast_stage;
mod tray;
mod win_overlay;

use std::time::Duration;

use gpui_kit::{
    AppContext as _, Bounds, TaskExt as _, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, point, px, size,
};
use tokio::sync::mpsc;
use xotify_core::{
    config::now_ms,
    model::{ActivateTarget, CoreSignal, NotificationEvent, ToastSource, ToastUrgency},
};

use crate::{
    drawer::DrawerView,
    state::XotifyState,
    toast_stage::ToastStageView,
    tray::TrayAction,
};

fn main() {
    if !tray::acquire_single_instance() {
        return;
    }
    let is_autostart = std::env::args().any(|a| a == "--autostart");

    let (tray_tx, mut tray_rx) = mpsc::unbounded_channel::<TrayAction>();
    tray::start_tray(tray_tx);

    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<CoreSignal>();

    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);

            let app_state = cx.new(|_| XotifyState::new(event_tx));

            // 1. Toast Stage Window (transparent, borderless, non-activating popup, hidden when idle)
            let stage_opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(-2000.), px(-2000.)),
                    size(px(388.), px(120.)),
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("XotifyStage".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                focus: false,
                show: false,
                kind: WindowKind::PopUp,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            };

            let stage_state = app_state.clone();
            cx.open_window(stage_opts, move |window, cx| {
                window.set_background_appearance(WindowBackgroundAppearance::Transparent);
                window.on_window_should_close(cx, |_, _| false);
                let view = cx.new(|cx| ToastStageView::new(stage_state.clone(), cx));
                stage_state.update(cx, |s, _| {
                    s.capture_stage_hwnd();
                    s.sync_stage_window();
                });
                view
            })
            .detach_and_log_err(cx);

            // 2. Main Desktop Settings & History Window (normal centered desktop window, hidden to tray on close)
            let drawer_opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(740.), px(540.)),
                    cx,
                ))),
                window_min_size: Some(size(px(620.), px(460.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("XotifyDrawer".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                focus: false,
                show: false,
                kind: WindowKind::Normal,
                is_movable: true,
                is_resizable: true,
                is_minimizable: true,
                window_background: WindowBackgroundAppearance::Opaque,
                ..Default::default()
            };

            let drawer_state = app_state.clone();
            cx.open_window(drawer_opts, move |window, cx| {
                let hide_st = drawer_state.clone();
                window.on_window_should_close(cx, move |_, cx| {
                    hide_st.update(cx, |s, cx| {
                        s.set_drawer_open(false);
                        cx.notify();
                    });
                    false
                });
                let view = cx.new(|cx| DrawerView::new(drawer_state.clone(), cx));
                drawer_state.update(cx, |s, _| {
                    s.capture_drawer_hwnd();
                });
                view
            })
            .detach_and_log_err(cx);

            // Quit cleanup
            let quit_state = app_state.clone();
            cx.on_app_quit(move |cx| {
                quit_state.read(cx).shutdown();
                tray::remove_tray();
                std::future::ready(())
            })
            .detach();

            // Event receiver task (drains notifications from all 5 sources)
            let ev_state = app_state.clone();
            cx.spawn(async move |cx| {
                while let Some(first) = event_rx.recv().await {
                    let mut batch = vec![first];
                    while let Ok(more) = event_rx.try_recv() {
                        batch.push(more);
                    }
                    let _ = ev_state.update(cx, |s, cx| {
                        for sig in batch {
                            s.handle_signal(sig);
                        }
                        cx.notify();
                    });
                }
            })
            .detach();

            // Tray & Global Hotkey (Alt+N) action dispatcher
            let tr_state = app_state.clone();
            cx.spawn(async move |cx| {
                while let Some(act) = tray_rx.recv().await {
                    match act {
                        TrayAction::ToggleDrawer => {
                            let _ = tr_state.update(cx, |s, cx| {
                                let next = !s.drawer_open;
                                s.set_drawer_open(next);
                                cx.notify();
                            });
                        }
                        TrayAction::ToggleCardsHidden => {
                            let _ = tr_state.update(cx, |s, cx| {
                                s.toggle_cards_hidden();
                                cx.notify();
                            });
                        }
                        TrayAction::ToggleAutoStart => {
                            let _ = tr_state.update(cx, |s, cx| {
                                s.toggle_auto_start();
                                cx.notify();
                            });
                        }
                        TrayAction::SendTestToast => {
                            let _ = tr_state.update(cx, |s, cx| {
                                s.fire_next_demo();
                                cx.notify();
                            });
                        }
                        TrayAction::PeekMedia => {
                            let _ = tr_state.update(cx, |s, cx| {
                                s.peek_media();
                                cx.notify();
                            });
                        }
                        TrayAction::ClearActive => {
                            let _ = tr_state.update(cx, |s, cx| {
                                s.clear_active();
                                cx.notify();
                            });
                        }
                        TrayAction::Exit => {
                            let _ = cx.update(|cx| {
                                tr_state.read(cx).shutdown();
                                tray::remove_tray();
                                cx.quit();
                            });
                            break;
                        }
                    }
                }
            })
            .detach();

            // Low-frequency fallback watchdog (500ms) for elapsed Agent timer, fullscreen game DND,
            // and occluded VSync fallback.
            let tick_state = app_state.clone();
            cx.spawn(async move |cx| {
                let mut tick_count: u64 = 0;
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(500))
                        .await;
                    tick_count = tick_count.wrapping_add(1);
                    let check_fs = tick_count % 2 == 0;
                    let should_refresh = tick_state.read_with(cx, |s, _| {
                        s.needs_vsync_frame()
                            || (s.has_visible_live_agent() && !s.is_agent_collapsed())
                    });
                    if should_refresh || check_fs {
                        let _ = tick_state.update(cx, |s, cx| {
                            let fs_changed = if check_fs {
                                s.poll_fullscreen_state()
                            } else {
                                false
                            };
                            if should_refresh {
                                s.tick_toasts();
                            }
                            if should_refresh || fs_changed {
                                cx.notify();
                            }
                        });
                    }
                }
            })
            .detach();

            // Subtle startup ready toast after windows are settled (skipped on silent --autostart boot)
            if !is_autostart {
                let boot_state = app_state.clone();
                cx.spawn(async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(280))
                        .await;
                    let _ = boot_state.update(cx, |s, cx| {
                        s.push_event(NotificationEvent {
                            id: format!("boot-{}", now_ms()),
                            source: ToastSource::System,
                            group_key: Some("xotify:boot".into()),
                            app_name: "Xotify".into(),
                            app_id: None,
                            badge_text: Some("已就绪".into()),
                            title: "Xotify 已在托盘运行".into(),
                            body: "按 Alt+N 或点击托盘图标打开历史与尺寸设置 · 右键卡片可直接关闭".into(),
                            urgency: ToastUrgency::Success,
                            ttl_ms: Some(4200),
                            created_at_ms: now_ms(),
                            activate_target: ActivateTarget::None,
                            media: None,
                            win_toast_id: None,
                            dismiss_only: false,
                        });
                        cx.notify();
                    });
                })
                .detach();
            }
        });
}
