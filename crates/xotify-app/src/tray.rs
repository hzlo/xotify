#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleDrawer,
    ToggleCardsHidden,
    ToggleAutoStart,
    SendTestToast,
    PeekMedia,
    ClearActive,
    Exit,
}

#[cfg(windows)]
mod win_impl {
    use super::TrayAction;
    use std::{
        ffi::c_void,
        sync::{
            atomic::{AtomicIsize, Ordering},
            OnceLock,
        },
    };
    use tokio::sync::mpsc;
    use windows::{
        core::{w, PCWSTR},
        Win32::{
            Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM},
            System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
            UI::{
                Input::KeyboardAndMouse::{
                    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_NOREPEAT,
                },
                Shell::{
                    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
                    Shell_NotifyIconW,
                },
                WindowsAndMessaging::{
                    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW,
                    DefWindowProcW, DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW,
                    LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
                    TrackPopupMenu, CS_HREDRAW, CS_VREDRAW, IDI_APPLICATION, LR_DEFAULTCOLOR,
                    MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, TPM_BOTTOMALIGN,
                    TPM_LEFTALIGN, WM_APP,
                    WM_COMMAND, WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL,
                    WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED,
                },
            },
        },
    };

    const TRAY_PNG: &[u8] = include_bytes!("../assets/32x32.png");
    const WM_TRAY_ICON: u32 = WM_APP + 1;
    const HOTKEY_TOGGLE_DRAWER: i32 = 1;
    const HOTKEY_TOGGLE_HIDE: i32 = 2;
    const VK_N: u32 = 0x4E;
    const VK_H: u32 = 0x48;

    const CMD_TOGGLE_DRAWER: usize = 1001;
    const CMD_TOGGLE_HIDE: usize = 1006;
    const CMD_TOGGLE_AUTO_START: usize = 1007;
    const CMD_TEST_TOAST: usize = 1002;
    const CMD_PEEK_MEDIA: usize = 1003;
    const CMD_CLEAR_ACTIVE: usize = 1004;
    const CMD_EXIT: usize = 1005;

    static TRAY_TX: OnceLock<mpsc::UnboundedSender<TrayAction>> = OnceLock::new();
    static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);

    pub fn acquire_single_instance() -> bool {
        unsafe {
            let Ok(mutex) = CreateMutexW(None, false, w!("Local\\xotify_single_instance")) else {
                return true;
            };
            let _ = Box::leak(Box::new(mutex));
            GetLastError() != ERROR_ALREADY_EXISTS
        }
    }

    pub fn start_tray(tx: mpsc::UnboundedSender<TrayAction>) {
        let _ = TRAY_TX.set(tx);
        std::thread::Builder::new()
            .name("xotify-tray".into())
            .spawn(|| unsafe {
                let Ok(hinstance) = GetModuleHandleW(None) else {
                    return;
                };
                let class_name = w!("XotifyTrayWindowClass");
                let wc = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(tray_wnd_proc),
                    hInstance: hinstance.into(),
                    lpszClassName: class_name,
                    ..Default::default()
                };
                RegisterClassW(&wc);

                let Ok(hwnd) = CreateWindowExW(
                    Default::default(),
                    class_name,
                    w!("XotifyTray"),
                    WS_OVERLAPPED,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(hinstance.into()),
                    None,
                ) else {
                    return;
                };
                TRAY_HWND.store(hwnd.0 as isize, Ordering::Relaxed);

                // Register global hotkeys Alt+N (drawer) and Alt+H (hide/show cards)
                let _ = RegisterHotKey(
                    Some(hwnd),
                    HOTKEY_TOGGLE_DRAWER,
                    HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_NOREPEAT.0),
                    VK_N,
                );
                let _ = RegisterHotKey(
                    Some(hwnd),
                    HOTKEY_TOGGLE_HIDE,
                    HOT_KEY_MODIFIERS(MOD_ALT.0 | MOD_NOREPEAT.0),
                    VK_H,
                );

                let hicon = CreateIconFromResourceEx(
                    TRAY_PNG,
                    true,
                    0x00030000,
                    32,
                    32,
                    LR_DEFAULTCOLOR,
                )
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or_default();

                let mut tip = [0u16; 128];
                let label: Vec<u16> = "Xotify - 桌面通知 (Alt+N)".encode_utf16().collect();
                let n = label.len().min(tip.len() - 1);
                tip[..n].copy_from_slice(&label[..n]);

                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                    uCallbackMessage: WM_TRAY_ICON,
                    hIcon: hicon,
                    szTip: tip,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_ADD, &nid);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    DispatchMessageW(&msg);
                }

                let _ = UnregisterHotKey(Some(hwnd), HOTKEY_TOGGLE_DRAWER);
                let _ = UnregisterHotKey(Some(hwnd), HOTKEY_TOGGLE_HIDE);
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            })
            .ok();
    }

    pub fn remove_tray() {
        let raw = TRAY_HWND.swap(0, Ordering::Relaxed);
        if raw != 0 {
            let hwnd = HWND(raw as *mut c_void);
            unsafe {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                let _ = PostMessageW(Some(hwnd), WM_DESTROY, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn emit(action: TrayAction) {
        if let Some(tx) = TRAY_TX.get() {
            let _ = tx.send(action);
        }
    }

    unsafe fn show_context_menu(hwnd: HWND) {
        let Ok(menu) = CreatePopupMenu() else { return };
        let add = |id: usize, text: &str| {
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(wide.as_ptr()));
        };
        add(CMD_TOGGLE_DRAWER, "打开历史与设置 (Alt+N)");
        add(CMD_TOGGLE_HIDE, "隐藏 / 显示桌面卡片 (Alt+H)");
        let auto_flags = if crate::win_overlay::is_auto_start_enabled() {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let auto_wide: Vec<u16> = "开机自启".encode_utf16().chain(std::iter::once(0)).collect();
        let _ = AppendMenuW(menu, auto_flags, CMD_TOGGLE_AUTO_START, PCWSTR(auto_wide.as_ptr()));
        add(CMD_TEST_TOAST, "发送测试通知");
        add(CMD_PEEK_MEDIA, "显示当前媒体卡片");
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(CMD_CLEAR_ACTIVE, "清空屏幕卡片");
        add(CMD_EXIT, "退出 Xotify");

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_TRAY_ICON => match lparam.0 as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    emit(TrayAction::ToggleDrawer);
                    return LRESULT(0);
                }
                WM_RBUTTONUP => {
                    show_context_menu(hwnd);
                    return LRESULT(0);
                }
                _ => {}
            },
            WM_HOTKEY => match wparam.0 as i32 {
                HOTKEY_TOGGLE_DRAWER => {
                    emit(TrayAction::ToggleDrawer);
                    return LRESULT(0);
                }
                HOTKEY_TOGGLE_HIDE => {
                    emit(TrayAction::ToggleCardsHidden);
                    return LRESULT(0);
                }
                _ => {}
            },
            WM_COMMAND => match wparam.0 & 0xFFFF {
                CMD_TOGGLE_DRAWER => {
                    emit(TrayAction::ToggleDrawer);
                    return LRESULT(0);
                }
                CMD_TOGGLE_HIDE => {
                    emit(TrayAction::ToggleCardsHidden);
                    return LRESULT(0);
                }
                CMD_TOGGLE_AUTO_START => {
                    emit(TrayAction::ToggleAutoStart);
                    return LRESULT(0);
                }
                CMD_TEST_TOAST => {
                    emit(TrayAction::SendTestToast);
                    return LRESULT(0);
                }
                CMD_PEEK_MEDIA => {
                    emit(TrayAction::PeekMedia);
                    return LRESULT(0);
                }
                CMD_CLEAR_ACTIVE => {
                    emit(TrayAction::ClearActive);
                    return LRESULT(0);
                }
                CMD_EXIT => {
                    emit(TrayAction::Exit);
                    return LRESULT(0);
                }
                _ => {}
            },
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

#[cfg(windows)]
pub use win_impl::{acquire_single_instance, remove_tray, start_tray};

#[cfg(not(windows))]
pub fn acquire_single_instance() -> bool {
    true
}
#[cfg(not(windows))]
pub fn start_tray(_tx: tokio::sync::mpsc::UnboundedSender<TrayAction>) {}
#[cfg(not(windows))]
pub fn remove_tray() {}
