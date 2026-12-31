use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use tokio::sync::mpsc;

use crate::model::{ActivateTarget, CoreSignal, NotificationEvent};

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::{
        cell::RefCell,
        path::Path,
        time::{Duration, Instant},
    };
    use windows::{
        core::{w, HSTRING, PCWSTR, PWSTR},
        Win32::{
            Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM},
            System::{
                LibraryLoader::GetModuleHandleW,
                Threading::{
                    AttachThreadInput, GetCurrentThreadId, OpenProcess,
                    QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                    PROCESS_QUERY_LIMITED_INFORMATION,
                },
            },
            UI::{
                Shell::ShellExecuteW,
                WindowsAndMessaging::{
                    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW,
                    DeregisterShellHookWindow, DestroyWindow, DispatchMessageW, EnumWindows,
                    GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId,
                    IsIconic, IsWindowVisible, PeekMessageW, RegisterClassW,
                    RegisterShellHookWindow, RegisterWindowMessageW, SetForegroundWindow,
                    ShowWindow, TranslateMessage, UnregisterClassW, ASFW_ANY, GWL_EXSTYLE,
                    GWL_STYLE, GW_OWNER, MSG, PM_REMOVE, SW_RESTORE, SW_SHOW, WINDOW_EX_STYLE,
                    WINDOW_STYLE, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
                },
            },
        },
    };

    use crate::{
        config::now_ms,
        model::{ToastSource, ToastUrgency},
    };

    const HSHELL_FLASH: usize = 0x8006;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ImClient {
        WeChat,
        DingTalk,
    }

    struct HookCtx {
        shell_msg: u32,
        tx: mpsc::UnboundedSender<CoreSignal>,
        wechat_enabled: Arc<AtomicBool>,
        dingtalk_enabled: Arc<AtomicBool>,
        last_wechat: Option<Instant>,
        last_dingtalk: Option<Instant>,
    }

    thread_local! {
        static HOOK_CTX: RefCell<Option<HookCtx>> = const { RefCell::new(None) };
    }

    fn process_exe_name(hwnd: HWND) -> Option<String> {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 {
            return None;
        }
        let handle =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok()
        };
        unsafe {
            let _ = CloseHandle(handle);
        }
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full)
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
    }

    fn root_owner(mut hwnd: HWND) -> HWND {
        for _ in 0..8 {
            let owner = unsafe { GetWindow(hwnd, GW_OWNER) };
            match owner {
                Ok(parent) if !parent.0.is_null() => hwnd = parent,
                _ => break,
            }
        }
        hwnd
    }

    fn detect_im_client(hwnd: HWND) -> Option<ImClient> {
        let exe = process_exe_name(root_owner(hwnd))?;
        match exe.as_str() {
            "weixin.exe" | "wechat.exe" => Some(ImClient::WeChat),
            "dingtalk.exe" => Some(ImClient::DingTalk),
            _ => None,
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        HOOK_CTX.with(|slot| {
            let Ok(mut guard) = slot.try_borrow_mut() else {
                return;
            };
            let Some(ctx) = guard.as_mut() else {
                return;
            };
            if msg != ctx.shell_msg || wparam.0 != HSHELL_FLASH {
                return;
            }
            let target = HWND(lparam.0 as *mut _);
            let Some(client) = detect_im_client(target) else {
                return;
            };
            // Skip if user is already focused in that IM window
            let fg = unsafe { GetForegroundWindow() };
            if detect_im_client(fg) == Some(client) {
                return;
            }
            let now = Instant::now();
            match client {
                ImClient::WeChat => {
                    if !ctx.wechat_enabled.load(Ordering::Relaxed) {
                        return;
                    }
                    if ctx
                        .last_wechat
                        .is_some_and(|t| now.duration_since(t) < Duration::from_millis(650))
                    {
                        return;
                    }
                    ctx.last_wechat = Some(now);
                    let _ = ctx.tx.send(CoreSignal::Toast(NotificationEvent {
                        id: format!("wechat-{}", now_ms()),
                        source: ToastSource::WeChat,
                        group_key: Some("im:wechat".into()),
                        app_name: "微信".into(),
                        app_id: Some("weixin.exe".into()),
                        badge_text: Some("新消息".into()),
                        title: "微信有新消息".into(),
                        body: "点击卡片直接唤回微信主窗口".into(),
                        urgency: ToastUrgency::Normal,
                        ttl_ms: None,
                        created_at_ms: now_ms(),
                        activate_target: ActivateTarget::WeChat,
                        media: None,
                        win_toast_id: None,
                        dismiss_only: false,
                    }));
                }
                ImClient::DingTalk => {
                    if !ctx.dingtalk_enabled.load(Ordering::Relaxed) {
                        return;
                    }
                    if ctx
                        .last_dingtalk
                        .is_some_and(|t| now.duration_since(t) < Duration::from_millis(650))
                    {
                        return;
                    }
                    ctx.last_dingtalk = Some(now);
                    let _ = ctx.tx.send(CoreSignal::Toast(NotificationEvent {
                        id: format!("dingtalk-{}", now_ms()),
                        source: ToastSource::DingTalk,
                        group_key: Some("im:dingtalk".into()),
                        app_name: "钉钉".into(),
                        app_id: Some("dingtalk.exe".into()),
                        badge_text: Some("新消息".into()),
                        title: "钉钉有新消息".into(),
                        body: "点击卡片直接切换至钉钉主窗口".into(),
                        urgency: ToastUrgency::Normal,
                        ttl_ms: None,
                        created_at_ms: now_ms(),
                        activate_target: ActivateTarget::DingTalk,
                        media: None,
                        win_toast_id: None,
                        dismiss_only: false,
                    }));
                }
            }
        });
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    pub fn spawn_im_flash_watcher(
        tx: mpsc::UnboundedSender<CoreSignal>,
        wechat_enabled: Arc<AtomicBool>,
        dingtalk_enabled: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
    ) {
        std::thread::Builder::new()
            .name("xotify-im-flash".into())
            .spawn(move || unsafe {
                let shell_msg = RegisterWindowMessageW(w!("SHELLHOOK"));
                if shell_msg == 0 {
                    return;
                }
                let Ok(hinst) = GetModuleHandleW(None) else {
                    return;
                };
                let class_name = w!("XotifyImFlashListener");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(wnd_proc),
                    hInstance: hinst.into(),
                    lpszClassName: class_name,
                    ..Default::default()
                };
                let _ = RegisterClassW(&wc);
                let Ok(hwnd) = CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    class_name,
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(hinst.into()),
                    None,
                ) else {
                    let _ = UnregisterClassW(class_name, Some(hinst.into()));
                    return;
                };

                HOOK_CTX.with(|slot| {
                    *slot.borrow_mut() = Some(HookCtx {
                        shell_msg,
                        tx,
                        wechat_enabled,
                        dingtalk_enabled,
                        last_wechat: None,
                        last_dingtalk: None,
                    });
                });

                if RegisterShellHookWindow(hwnd).as_bool() {
                    let mut msg = MSG::default();
                    while !stop.load(Ordering::Relaxed) {
                        while PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                        std::thread::sleep(Duration::from_millis(80));
                    }
                    let _ = DeregisterShellHookWindow(hwnd);
                }

                let _ = DestroyWindow(hwnd);
                let _ = UnregisterClassW(class_name, Some(hinst.into()));
                HOOK_CTX.with(|slot| *slot.borrow_mut() = None);
            })
            .ok();
    }

    fn force_foreground(hwnd: HWND) {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let fg = GetForegroundWindow();
            let fg_tid = GetWindowThreadProcessId(fg, None);
            let my_tid = GetCurrentThreadId();
            let attached = fg_tid != 0 && fg_tid != my_tid && AttachThreadInput(my_tid, fg_tid, true).as_bool();
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(my_tid, fg_tid, false);
            }
        }
    }

    fn find_main_window_by_exes(names: &[&str]) -> Option<HWND> {
        struct Search<'a> {
            names: &'a [&'a str],
            best: Option<(bool, HWND)>,
        }
        unsafe extern "system" fn enum_cb(
            hwnd: HWND,
            lparam: LPARAM,
        ) -> windows::core::BOOL {
            let search = unsafe { &mut *(lparam.0 as *mut Search<'_>) };
            // Skip owned auxiliary windows
            if let Ok(owner) = unsafe { GetWindow(hwnd, GW_OWNER) } {
                if !owner.0.is_null() {
                    return true.into();
                }
            }
            let ex = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32);
            if (ex.0 & WS_EX_TOOLWINDOW.0) != 0 {
                return true.into();
            }
            let Some(exe) = process_exe_name(hwnd) else {
                return true.into();
            };
            if !search.names.iter().any(|n| exe.eq_ignore_ascii_case(n)) {
                return true.into();
            }
            let style = WINDOW_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32);
            let visible = unsafe { IsWindowVisible(hwnd).as_bool() } && (style.0 & WS_VISIBLE.0) != 0;
            match search.best {
                None => search.best = Some((visible, hwnd)),
                Some((false, _)) if visible => search.best = Some((true, hwnd)),
                _ => {}
            }
            true.into()
        }

        let mut search = Search { names, best: None };
        unsafe {
            let _ = EnumWindows(Some(enum_cb), LPARAM(&mut search as *mut _ as isize));
        }
        search.best.map(|(_, h)| h)
    }

    pub fn activate_target(target: &ActivateTarget) {
        match target {
            ActivateTarget::None => {}
            ActivateTarget::WeChat => {
                // Use registered weixin:// protocol to wake WeChat 4.x cleanly without white-screen
                let uri = HSTRING::from("weixin://");
                let res = unsafe {
                    ShellExecuteW(
                        None,
                        w!("open"),
                        PCWSTR(uri.as_ptr()),
                        None,
                        None,
                        SW_SHOW,
                    )
                };
                if (res.0 as isize) <= 32 {
                    if let Some(hwnd) = find_main_window_by_exes(&["weixin.exe", "wechat.exe"]) {
                        force_foreground(hwnd);
                    }
                }
            }
            ActivateTarget::DingTalk => {
                if let Some(hwnd) = find_main_window_by_exes(&["dingtalk.exe"]) {
                    force_foreground(hwnd);
                }
            }
            ActivateTarget::Antigravity => {
                if let Some(hwnd) = find_main_window_by_exes(&["antigravity.exe"]) {
                    force_foreground(hwnd);
                }
            }
            ActivateTarget::Xon => {
                if let Some(hwnd) = find_main_window_by_exes(&["xon.exe"]) {
                    force_foreground(hwnd);
                }
            }
            ActivateTarget::ProcessName(proc_name) => {
                if let Some(hwnd) = find_main_window_by_exes(&[proc_name.as_str()]) {
                    force_foreground(hwnd);
                }
            }
        }
    }
}

#[cfg(windows)]
pub use win_impl::{activate_target, spawn_im_flash_watcher};

#[cfg(not(windows))]
pub fn spawn_im_flash_watcher(
    _tx: mpsc::UnboundedSender<CoreSignal>,
    _wechat_enabled: Arc<AtomicBool>,
    _dingtalk_enabled: Arc<AtomicBool>,
    _stop: Arc<AtomicBool>,
) {
}

#[cfg(not(windows))]
pub fn activate_target(_target: &ActivateTarget) {}
