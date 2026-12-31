use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use tokio::sync::mpsc;

use crate::model::{CoreSignal, NotificationEvent, WinToastAccessState};

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::{
        collections::{HashMap, HashSet},
        ffi::c_void,
        ptr,
        sync::OnceLock,
        time::{Duration, Instant},
    };
    use windows::{
        core::{w, PCSTR},
        UI::Notifications::{
            KnownNotificationBindings,
            Management::{UserNotificationListener, UserNotificationListenerAccessStatus},
            NotificationKinds, UserNotification,
        },
        Win32::System::{
            Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
        },
    };

    use crate::{
        config::now_ms,
        model::{ActivateTarget, ToastSource, ToastUrgency},
    };

    type NtQueryWnfStateDataFn = unsafe extern "system" fn(
        *const u64,
        *const c_void,
        *const c_void,
        *mut u32,
        *mut c_void,
        *mut u32,
    ) -> i32;

    // WNF state names for toast publication, Action Center history, and badge changes
    const WNF_STATES: [u64; 3] = [
        0x0D83_063E_A3BD_0035,
        0x0D83_063E_A3B8_D035,
        0x0D83_063E_A3BC_1035,
    ];

    fn query_wnf_stamps() -> [Option<u32>; 3] {
        static FN: OnceLock<Option<NtQueryWnfStateDataFn>> = OnceLock::new();
        let Some(query) = *FN.get_or_init(|| unsafe {
            let hmod = GetModuleHandleW(w!("ntdll.dll")).ok()?;
            let proc = GetProcAddress(hmod, PCSTR(c"NtQueryWnfStateData".as_ptr().cast()))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                NtQueryWnfStateDataFn,
            >(proc))
        }) else {
            return [None; 3];
        };

        WNF_STATES.map(|name| {
            let mut stamp = 0u32;
            let mut buf = [0u8; 256];
            let mut size = buf.len() as u32;
            let status = unsafe {
                query(
                    &name,
                    ptr::null(),
                    ptr::null(),
                    &mut stamp,
                    buf.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            (status >= 0).then_some(stamp)
        })
    }

    fn friendly_app_name(app_id: &str) -> String {
        let low = app_id.to_ascii_lowercase();
        if low.contains("antigravity") {
            return "Antigravity".into();
        }
        if low.contains("chrome") {
            return "Chrome".into();
        }
        if low.contains("msedge") || low.contains("edge") {
            return "Edge".into();
        }
        if low.contains("vscode") || low.contains("visual studio code") {
            return "VS Code".into();
        }
        if low.contains("qq") {
            return "QQ".into();
        }
        if low.contains("wechat") || low.contains("weixin") {
            return "微信".into();
        }
        if low.contains("dingtalk") {
            return "钉钉".into();
        }
        if low.contains("shellfeedsui") || low.contains("systemtoast") {
            return "Windows 系统".into();
        }
        if app_id.contains('\\') || app_id.contains('/') {
            let base = app_id.rsplit(['\\', '/']).next().unwrap_or(app_id);
            return base
                .strip_suffix(".exe")
                .or_else(|| base.strip_suffix(".EXE"))
                .unwrap_or(base)
                .to_string();
        }
        if let Some((prefix, _)) = app_id.split_once('_') {
            if let Some(last) = prefix.rsplit('.').next() {
                if !last.is_empty() {
                    return last.to_string();
                }
            }
        }
        app_id.chars().take(28).collect()
    }

    fn infer_target(app_id: &str) -> ActivateTarget {
        let low = app_id.to_ascii_lowercase();
        if low.contains("antigravity") {
            ActivateTarget::Antigravity
        } else if low.contains("weixin") || low.contains("wechat") {
            ActivateTarget::WeChat
        } else if low.contains("dingtalk") {
            ActivateTarget::DingTalk
        } else if low.contains("chrome") {
            ActivateTarget::ProcessName("chrome.exe".into())
        } else if low.contains("msedge") {
            ActivateTarget::ProcessName("msedge.exe".into())
        } else if low.contains("code") {
            ActivateTarget::ProcessName("Code.exe".into())
        } else {
            ActivateTarget::None
        }
    }

    fn extract_texts(notif: &UserNotification) -> (String, String) {
        let Ok(binding_name) = KnownNotificationBindings::ToastGeneric() else {
            return (String::new(), String::new());
        };
        let Ok(visual) = notif.Notification().and_then(|n| n.Visual()) else {
            return (String::new(), String::new());
        };
        let Ok(binding) = visual.GetBinding(&binding_name) else {
            return (String::new(), String::new());
        };
        let Ok(texts) = binding.GetTextElements() else {
            return (String::new(), String::new());
        };
        let mut lines = Vec::new();
        for elem in texts {
            if let Ok(t) = elem.Text() {
                let s = t.to_string_lossy().trim().to_string();
                if !s.is_empty() {
                    lines.push(s);
                }
            }
        }
        let title = lines.first().cloned().unwrap_or_default();
        let body = if lines.len() > 1 {
            lines[1..].join(" · ")
        } else {
            String::new()
        };
        (title, body)
    }

    pub fn request_access_now(status_slot: Arc<Mutex<WinToastAccessState>>) {
        std::thread::Builder::new()
            .name("xotify-win-toast-auth".into())
            .spawn(move || {
                let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let state = match UserNotificationListener::Current() {
                    Ok(listener) => match listener.RequestAccessAsync() {
                        Ok(op) => match pollster::block_on(op) {
                            Ok(UserNotificationListenerAccessStatus::Allowed) => {
                                WinToastAccessState::Allowed
                            }
                            Ok(UserNotificationListenerAccessStatus::Denied) => {
                                WinToastAccessState::Denied
                            }
                            Ok(_) => WinToastAccessState::Unspecified,
                            Err(e) => WinToastAccessState::Unavailable(e.message()),
                        },
                        Err(e) => WinToastAccessState::Unavailable(e.message()),
                    },
                    Err(e) => WinToastAccessState::Unavailable(e.message()),
                };
                if let Ok(mut g) = status_slot.lock() {
                    *g = state;
                }
                if hr.is_ok() {
                    unsafe { CoUninitialize() };
                }
            })
            .ok();
    }

    pub fn remove_toast(notif_id: u32) {
        std::thread::spawn(move || {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if let Ok(listener) = UserNotificationListener::Current() {
                let _ = listener.RemoveNotification(notif_id);
            }
            if hr.is_ok() {
                unsafe { CoUninitialize() };
            }
        });
    }

    pub fn spawn_win_toast_watcher(
        tx: mpsc::UnboundedSender<CoreSignal>,
        enabled: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        status_slot: Arc<Mutex<WinToastAccessState>>,
    ) {
        std::thread::Builder::new()
            .name("xotify-win-toast".into())
            .spawn(move || {
                let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                let listener = match UserNotificationListener::Current() {
                    Ok(l) => l,
                    Err(e) => {
                        if let Ok(mut g) = status_slot.lock() {
                            *g = WinToastAccessState::Unavailable(e.message());
                        }
                        if hr.is_ok() {
                            unsafe { CoUninitialize() };
                        }
                        return;
                    }
                };

                let mut seen: HashSet<(u32, i64)> = HashSet::new();
                let mut app_cache: HashMap<(u32, i64), String> = HashMap::new();
                let mut initialized = false;
                let mut last_stamps = query_wnf_stamps();
                let mut last_poll = Instant::now() - Duration::from_secs(60);

                while !stop.load(Ordering::Relaxed) {
                    let access = listener.GetAccessStatus();
                    let cur_state = match access {
                        Ok(UserNotificationListenerAccessStatus::Allowed) => {
                            WinToastAccessState::Allowed
                        }
                        Ok(UserNotificationListenerAccessStatus::Denied) => {
                            WinToastAccessState::Denied
                        }
                        Ok(_) => WinToastAccessState::Unspecified,
                        Err(e) => WinToastAccessState::Unavailable(e.message()),
                    };
                    if let Ok(mut g) = status_slot.lock() {
                        *g = cur_state.clone();
                    }

                    if cur_state == WinToastAccessState::Allowed && enabled.load(Ordering::Relaxed)
                    {
                        let next_stamps = query_wnf_stamps();
                        let stamp_changed = next_stamps != last_stamps;
                        let has_wnf = next_stamps.iter().any(Option::is_some);
                        let periodic = last_poll.elapsed()
                            >= Duration::from_secs(if has_wnf { 20 } else { 3 });

                        if !initialized || stamp_changed || periodic {
                            last_stamps = next_stamps;
                            last_poll = Instant::now();
                            if let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast)
                            {
                                if let Ok(list) = pollster::block_on(op) {
                                    let mut next_cache = HashMap::with_capacity(app_cache.len());
                                    for notif in list {
                                        let Ok(id) = notif.Id() else { continue };
                                        let Ok(ct) = notif.CreationTime() else { continue };
                                        let key = (id, ct.UniversalTime);
                                        let app_id = match app_cache.remove(&key) {
                                            Some(cached) => cached,
                                            None => notif
                                                .AppInfo()
                                                .and_then(|info| info.AppUserModelId())
                                                .map(|s| s.to_string_lossy())
                                                .unwrap_or_default(),
                                        };
                                        next_cache.insert(key, app_id.clone());

                                        if seen.insert(key) && initialized {
                                            // Avoid echoing self
                                            if app_id.to_ascii_lowercase().contains("xotify") {
                                                continue;
                                            }
                                            let (title, body) = extract_texts(&notif);
                                            if title.is_empty() && body.is_empty() {
                                                continue;
                                            }
                                            let app_name = friendly_app_name(&app_id);
                                            let source = if app_id
                                                .to_ascii_lowercase()
                                                .contains("antigravity")
                                            {
                                                ToastSource::Antigravity
                                            } else {
                                                ToastSource::WinToast
                                            };
                                            let (final_title, final_body) =
                                                if title.eq_ignore_ascii_case(&app_name)
                                                    && !body.is_empty()
                                                {
                                                    (body, String::new())
                                                } else if title.is_empty() {
                                                    (body, String::new())
                                                } else {
                                                    (title, body)
                                                };
                                            let ev = NotificationEvent {
                                                id: format!("win-{id}-{}", now_ms()),
                                                source,
                                                group_key: None,
                                                app_name,
                                                app_id: Some(app_id.clone()),
                                                badge_text: None,
                                                title: final_title,
                                                body: final_body,
                                                urgency: ToastUrgency::Normal,
                                                ttl_ms: None,
                                                created_at_ms: now_ms(),
                                                activate_target: infer_target(&app_id),
                                                media: None,
                                                win_toast_id: Some(id),
                                                dismiss_only: false,
                                            };
                                            let _ = tx.send(CoreSignal::Toast(ev));
                                        }
                                    }
                                    app_cache = next_cache;
                                    initialized = true;
                                }
                            }
                        }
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
pub use win_impl::{remove_toast, request_access_now, spawn_win_toast_watcher};

#[cfg(not(windows))]
pub fn request_access_now(_status_slot: Arc<Mutex<WinToastAccessState>>) {}

#[cfg(not(windows))]
pub fn remove_toast(_notif_id: u32) {}

#[cfg(not(windows))]
pub fn spawn_win_toast_watcher(
    _tx: mpsc::UnboundedSender<CoreSignal>,
    _enabled: Arc<AtomicBool>,
    _stop: Arc<AtomicBool>,
    _status_slot: Arc<Mutex<WinToastAccessState>>,
) {
}
