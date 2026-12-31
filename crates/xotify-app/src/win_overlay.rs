use xotify_core::model::ToastPosition;

#[cfg(windows)]
mod win_impl {
    use super::*;
    use std::{
        ffi::c_void,
        sync::{
            atomic::{AtomicIsize, Ordering},
            Mutex, OnceLock,
        },
    };
    use windows::{
        core::{w, BOOL, PCSTR},
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
            Graphics::{
                Dwm::{
                    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
                    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
                },
                Gdi::{
                    GetMonitorInfoW, MonitorFromWindow, ScreenToClient, MONITORINFO,
                    MONITOR_DEFAULTTONEAREST,
                },
            },
            System::{
                LibraryLoader::{GetModuleHandleA, GetProcAddress},
                Registry::{
                    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
                    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
                },
            },
            UI::{
                HiDpi::GetDpiForWindow,
                Shell::{
                    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE,
                    QUNS_RUNNING_D3D_FULL_SCREEN,
                },
                WindowsAndMessaging::{
                    CallWindowProcW, EnumWindows, GetClassNameW, GetForegroundWindow,
                    GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
                    IsIconic, IsWindow, IsWindowVisible, IsZoomed, PostMessageW,
                    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
                    SystemParametersInfoW, GWLP_WNDPROC, GWL_EXSTYLE, GWL_STYLE, HTTRANSPARENT,
                    HWND_TOPMOST, SPI_GETWORKAREA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
                    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW,
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_APP, WM_NCHITTEST, WNDPROC, WS_CAPTION,
                    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                    WS_EX_TOPMOST, WS_POPUP,
                },
            },
        },
    };

    const WM_XOTIFY_SYNC_STAGE: u32 = WM_APP + 42;

    #[derive(Clone, Copy)]
    struct PendingStagePos {
        pos: ToastPosition,
        width_lp: f32,
        height_lp: f32,
        margin_x_lp: i32,
        margin_y_lp: i32,
        visible: bool,
    }

    /// Logical-pixel rectangles of active cards/pills inside XotifyStage.
    /// Any point outside these rectangles returns `HTTRANSPARENT` so clicks and scroll-wheel
    /// pass straight through transparent margins and gaps to the underlying window.
    static STAGE_HIT_RECTS: OnceLock<Mutex<Vec<(f32, f32, f32, f32)>>> = OnceLock::new();
    static PENDING_STAGE_POS: OnceLock<Mutex<Option<PendingStagePos>>> = OnceLock::new();
    static ORIG_STAGE_WNDPROC: AtomicIsize = AtomicIsize::new(0);
    static HOOKED_STAGE_HWND: AtomicIsize = AtomicIsize::new(0);

    pub fn set_stage_hit_rects(rects: Vec<(f32, f32, f32, f32)>) {
        let slot = STAGE_HIT_RECTS.get_or_init(|| Mutex::new(Vec::new()));
        if let Ok(mut guard) = slot.lock() {
            *guard = rects;
        }
    }

    unsafe extern "system" fn stage_hittest_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_XOTIFY_SYNC_STAGE {
            let pending = PENDING_STAGE_POS
                .get()
                .and_then(|slot| slot.lock().ok().and_then(|mut g| g.take()));
            if let Some(p) = pending {
                apply_stage_pos_now(hwnd, p);
            }
            return LRESULT(0);
        }
        if msg == WM_NCHITTEST {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            if ScreenToClient(hwnd, &mut pt).as_bool() {
                let scale = dpi_scale(hwnd);
                let lx = pt.x as f32 / scale;
                let ly = pt.y as f32 / scale;
                if let Some(slot) = STAGE_HIT_RECTS.get() {
                    if let Ok(rects) = slot.lock() {
                        if !rects.is_empty() {
                            let hit = rects
                                .iter()
                                .any(|&(l, t, r, b)| lx >= l && lx <= r && ly >= t && ly <= b);
                            if !hit {
                                return LRESULT(HTTRANSPARENT as isize);
                            }
                        }
                    }
                }
            }
        }
        let orig = ORIG_STAGE_WNDPROC.load(Ordering::Relaxed);
        if orig != 0 {
            let proc: WNDPROC = std::mem::transmute(orig);
            CallWindowProcW(proc, hwnd, msg, wparam, lparam)
        } else {
            LRESULT(0)
        }
    }

    fn install_stage_hittest_hook(hwnd: HWND) {
        let raw = hwnd.0 as isize;
        if HOOKED_STAGE_HWND.swap(raw, Ordering::Relaxed) == raw {
            return;
        }
        unsafe {
            let prev = SetWindowLongPtrW(
                hwnd,
                GWLP_WNDPROC,
                stage_hittest_wndproc as *const () as usize as isize,
            );
            if prev != 0 {
                ORIG_STAGE_WNDPROC.store(prev, Ordering::Relaxed);
            }
        }
    }

    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }

    #[repr(C)]
    struct WindowCompositionAttribData {
        attrib: u32,
        pv_data: *mut c_void,
        cb_data: usize,
    }

    fn disable_accent_policy(hwnd: HWND) {
        type SetWcaFn =
            unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;
        unsafe {
            let Ok(user32) = GetModuleHandleA(PCSTR(c"user32.dll".as_ptr().cast())) else {
                return;
            };
            let Some(proc) = GetProcAddress(
                user32,
                PCSTR(c"SetWindowCompositionAttribute".as_ptr().cast()),
            ) else {
                return;
            };
            let set_wca: SetWcaFn = std::mem::transmute(proc);
            let mut accent = AccentPolicy {
                accent_state: 0,
                accent_flags: 0,
                gradient_color: 0,
                animation_id: 0,
            };
            let mut data = WindowCompositionAttribData {
                attrib: 0x13,
                pv_data: &mut accent as *mut _ as *mut c_void,
                cb_data: std::mem::size_of::<AccentPolicy>(),
            };
            let _ = set_wca(hwnd, &mut data);
        }
    }

    pub fn find_own_hwnd(title: &str) -> Option<isize> {
        struct Search<'a> {
            title: &'a str,
            found: isize,
        }
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let s = unsafe { &mut *(lparam.0 as *mut Search<'_>) };
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
            }
            if pid == std::process::id() {
                let mut buf = [0u16; 64];
                let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
                if len > 0 {
                    let text = String::from_utf16_lossy(&buf[..len as usize]);
                    if text == s.title {
                        s.found = hwnd.0 as isize;
                        return false.into();
                    }
                }
            }
            true.into()
        }
        let mut search = Search { title, found: 0 };
        unsafe {
            let _ = EnumWindows(Some(enum_cb), LPARAM(&mut search as *mut _ as isize));
        }
        (search.found != 0).then_some(search.found)
    }

    pub fn is_valid_hwnd(raw: isize) -> bool {
        if raw == 0 {
            return false;
        }
        unsafe { IsWindow(Some(HWND(raw as *mut c_void))).as_bool() }
    }

    fn dpi_scale(hwnd: HWND) -> f32 {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }

    fn work_area() -> RECT {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut rect as *mut _ as *mut c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
        }
        rect
    }

    /// Strips Windows 11 DWM border, shadow frame, and accent gradient rectangle.
    /// For `no_activate == true` (toast stage), also installs `WM_NCHITTEST` pass-through hook.
    pub fn apply_frameless_popup(raw_hwnd: isize, no_activate: bool) {
        if !is_valid_hwnd(raw_hwnd) {
            return;
        }
        let hwnd = HWND(raw_hwnd as *mut c_void);
        unsafe {
            let style = (WS_POPUP.0 | WS_CLIPSIBLINGS.0 | WS_CLIPCHILDREN.0) as isize;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style);

            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let mut next = ex | (WS_EX_TOOLWINDOW.0 as isize) | (WS_EX_TOPMOST.0 as isize);
            if no_activate {
                next |= WS_EX_NOACTIVATE.0 as isize;
            }
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);

            let color_none = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &color_none as *const _ as *const c_void,
                std::mem::size_of_val(&color_none) as u32,
            );
            let no_round = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &no_round as *const _ as *const c_void,
                std::mem::size_of_val(&no_round) as u32,
            );
            disable_accent_policy(hwnd);

            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if no_activate {
            install_stage_hittest_hook(hwnd);
        }
    }

    fn apply_stage_pos_now(hwnd: HWND, req: PendingStagePos) {
        if !req.visible {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            return;
        }

        let scale = dpi_scale(hwnd);
        let w = (req.width_lp * scale).round().max(64.0) as i32;
        let h = (req.height_lp * scale).round().max(48.0) as i32;
        let mx = (req.margin_x_lp as f32 * scale).round() as i32;
        let my = (req.margin_y_lp as f32 * scale).round() as i32;
        let wa = work_area();
        let max_h = (wa.bottom - wa.top - my * 2).max(160);
        let h = h.min(max_h);

        let (x, y) = match req.pos {
            ToastPosition::TopRight => (wa.right - w - mx, wa.top + my),
            ToastPosition::BottomRight => (wa.right - w - mx, wa.bottom - h - my),
            ToastPosition::TopCenter => (wa.left + (wa.right - wa.left - w) / 2, wa.top + my),
            ToastPosition::TopLeft => (wa.left + mx, wa.top + my),
        };

        let already_visible = unsafe { IsWindowVisible(hwnd).as_bool() };
        unsafe {
            if already_visible {
                let mut cur = RECT::default();
                if GetWindowRect(hwnd, &mut cur).is_ok()
                    && cur.left == x
                    && cur.top == y
                    && (cur.right - cur.left) == w
                    && (cur.bottom - cur.top) == h
                {
                    return;
                }
                // Keep current Z-order within the topmost band so live updates (lyrics,
                // progress, resizing) never jump above screenshot overlays or context menus.
                let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
            } else {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    x,
                    y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }

    pub fn position_stage(
        raw_hwnd: isize,
        pos: ToastPosition,
        width_lp: f32,
        height_lp: f32,
        margin_x_lp: i32,
        margin_y_lp: i32,
        visible: bool,
    ) {
        if !is_valid_hwnd(raw_hwnd) {
            return;
        }
        let hwnd = HWND(raw_hwnd as *mut c_void);
        let req = PendingStagePos {
            pos,
            width_lp,
            height_lp,
            margin_x_lp,
            margin_y_lp,
            visible,
        };
        // Defer SetWindowPos onto the HWND message queue so WM_SIZE runs outside any active
        // GPUI App borrow (preventing GPUI's on_resize callback from being silently dropped).
        if HOOKED_STAGE_HWND.load(Ordering::Relaxed) == raw_hwnd {
            let slot = PENDING_STAGE_POS.get_or_init(|| Mutex::new(None));
            if let Ok(mut guard) = slot.lock() {
                let already_queued = guard.is_some();
                *guard = Some(req);
                drop(guard);
                if !already_queued {
                    unsafe {
                        let _ = PostMessageW(
                            Some(hwnd),
                            WM_XOTIFY_SYNC_STAGE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                return;
            }
        }
        apply_stage_pos_now(hwnd, req);
    }

    /// Returns true when a fullscreen game, presentation, or borderless-fullscreen app
    /// (e.g. LOL borderless, fullscreen video) occupies the active monitor.
    pub fn is_fullscreen_or_game_active() -> bool {
        unsafe {
            if let Ok(state) = SHQueryUserNotificationState() {
                if state == QUNS_BUSY
                    || state == QUNS_RUNNING_D3D_FULL_SCREEN
                    || state == QUNS_PRESENTATION_MODE
                {
                    return true;
                }
            }

            let fg = GetForegroundWindow();
            if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
                return false;
            }

            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, Some(&mut pid));
            if pid == std::process::id() {
                return false;
            }

            let mut class_buf = [0u16; 64];
            let class_len = GetClassNameW(fg, &mut class_buf);
            if class_len > 0 {
                let class_name = String::from_utf16_lossy(&class_buf[..class_len as usize]);
                if matches!(
                    class_name.as_str(),
                    "Progman"
                        | "WorkerW"
                        | "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "Windows.UI.Core.CoreWindow"
                        | "MultitaskingViewFrame"
                        | "NotifyIconOverflowWindow"
                        | "TaskListThumbnailWnd"
                ) {
                    return false;
                }
            }

            let mut rect = RECT::default();
            if GetWindowRect(fg, &mut rect).is_err() {
                return false;
            }
            if rect.right <= rect.left || rect.bottom <= rect.top {
                return false;
            }

            let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
                return false;
            }

            let mon = mi.rcMonitor;
            if (mon.right - mon.left) < 640 || (mon.bottom - mon.top) < 480 {
                return false;
            }

            let covers_monitor = rect.left <= mon.left + 2
                && rect.top <= mon.top + 2
                && rect.right >= mon.right - 2
                && rect.bottom >= mon.bottom - 2;
            if !covers_monitor {
                return false;
            }

            // When taskbar is visible, rcWork is smaller than rcMonitor so normal maximized
            // apps never cover rcMonitor. If taskbar is auto-hidden (rcWork ~= rcMonitor),
            // exclude normal zoomed windows with title bars so maximized IDEs don't trigger DND.
            let work = mi.rcWork;
            let taskbar_visible = (work.left - mon.left).abs() > 8
                || (work.top - mon.top).abs() > 8
                || (mon.right - work.right).abs() > 8
                || (mon.bottom - work.bottom).abs() > 8;
            if taskbar_visible {
                return true;
            }

            let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
            let has_caption = (style & WS_CAPTION.0) == WS_CAPTION.0;
            !(IsZoomed(fg).as_bool() && has_caption)
        }
    }

    pub fn is_auto_start_enabled() -> bool {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
                None,
                KEY_QUERY_VALUE,
                &mut hkey,
            ) != ERROR_SUCCESS
            {
                return false;
            }
            let mut size = 0u32;
            let status = RegQueryValueExW(
                hkey,
                w!("Xotify"),
                None,
                None,
                None,
                Some(&mut size),
            );
            let _ = RegCloseKey(hkey);
            status == ERROR_SUCCESS && size > 2
        }
    }

    pub fn set_auto_start(enabled: bool) -> Result<(), String> {
        unsafe {
            let mut hkey = HKEY::default();
            let open_err = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"),
                None,
                KEY_SET_VALUE,
                &mut hkey,
            );
            if open_err != ERROR_SUCCESS {
                return Err(format!("RegOpenKeyExW failed: {}", open_err.0));
            }

            let res = if enabled {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let raw_path = exe.to_string_lossy();
                let clean_path = raw_path.strip_prefix(r"\\?\").unwrap_or(&raw_path);
                let cmd = format!("\"{clean_path}\" --autostart");
                let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
                let bytes = std::slice::from_raw_parts(
                    wide.as_ptr() as *const u8,
                    wide.len() * std::mem::size_of::<u16>(),
                );
                let err = RegSetValueExW(hkey, w!("Xotify"), None, REG_SZ, Some(bytes));
                if err == ERROR_SUCCESS {
                    // Also clear any Task Manager disabled flag so re-enabling always takes effect
                    let mut approved = HKEY::default();
                    if RegOpenKeyExW(
                        HKEY_CURRENT_USER,
                        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run"),
                        None,
                        KEY_SET_VALUE,
                        &mut approved,
                    ) == ERROR_SUCCESS
                    {
                        let _ = RegDeleteValueW(approved, w!("Xotify"));
                        let _ = RegCloseKey(approved);
                    }
                    Ok(())
                } else {
                    Err(format!("RegSetValueExW failed: {}", err.0))
                }
            } else {
                let err = RegDeleteValueW(hkey, w!("Xotify"));
                if err == ERROR_SUCCESS || err == ERROR_FILE_NOT_FOUND {
                    Ok(())
                } else {
                    Err(format!("RegDeleteValueW failed: {}", err.0))
                }
            };

            let _ = RegCloseKey(hkey);
            res
        }
    }

    pub fn position_drawer(raw_hwnd: isize, _width_lp: f32, visible: bool) {
        if !is_valid_hwnd(raw_hwnd) {
            return;
        }
        let hwnd = HWND(raw_hwnd as *mut c_void);
        unsafe {
            if !visible {
                let _ = ShowWindow(hwnd, SW_HIDE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}

#[cfg(windows)]
pub use win_impl::{
    apply_frameless_popup, find_own_hwnd, is_auto_start_enabled, is_fullscreen_or_game_active,
    is_valid_hwnd, position_drawer, position_stage, set_auto_start, set_stage_hit_rects,
};

#[cfg(not(windows))]
pub fn is_auto_start_enabled() -> bool {
    false
}
#[cfg(not(windows))]
pub fn set_auto_start(_enabled: bool) -> Result<(), String> {
    Ok(())
}
#[cfg(not(windows))]
pub fn is_fullscreen_or_game_active() -> bool {
    false
}

#[cfg(not(windows))]
pub fn find_own_hwnd(_title: &str) -> Option<isize> {
    None
}
#[cfg(not(windows))]
pub fn is_valid_hwnd(_raw: isize) -> bool {
    false
}
#[cfg(not(windows))]
pub fn apply_frameless_popup(_raw_hwnd: isize, _no_activate: bool) {}
#[cfg(not(windows))]
pub fn set_stage_hit_rects(_rects: Vec<(f32, f32, f32, f32)>) {}
#[cfg(not(windows))]
pub fn position_stage(
    _raw_hwnd: isize,
    _pos: ToastPosition,
    _width_lp: f32,
    _height_lp: f32,
    _margin_x_lp: i32,
    _margin_y_lp: i32,
    _visible: bool,
) {
}
#[cfg(not(windows))]
pub fn position_drawer(_raw_hwnd: isize, _width_lp: f32, _visible: bool) {}
