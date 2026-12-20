use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::{Arc, OnceLock};

use parking_lot::RwLock;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tracing::warn;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, GWLP_WNDPROC, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT,
    HTCAPTION, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed, SetWindowLongPtrW,
    WM_NCHITTEST, WNDPROC,
};
use winit::window::Window;

/// Windows 11 DWM backdrop material applied behind the swapchain frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DwmBackdrop {
    #[default]
    Mica,
    Acrylic,
    MicaAlt,
    None,
}

/// Interactive exclusion zones inside the top caption strip that must remain clickable (`HTCLIENT`)
/// instead of acting as window drag (`HTCAPTION`).
#[derive(Debug, Clone, Default)]
pub struct CaptionHitState {
    pub titlebar_height: f32,
    pub interactive_rects: Vec<[f32; 4]>, // [x, y, w, h] in physical client pixels
}

struct SubclassEntry {
    orig_proc: WNDPROC,
    hit_state: Arc<RwLock<CaptionHitState>>,
    device_change_cb: Option<Arc<dyn Fn() + Send + Sync>>,
}

static SUBCLASS_MAP: OnceLock<RwLock<HashMap<isize, SubclassEntry>>> = OnceLock::new();

fn subclass_map() -> &'static RwLock<HashMap<isize, SubclassEntry>> {
    SUBCLASS_MAP.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Queries Windows Personalize settings (`AppsUseLightTheme`) to determine if dark mode is active.
#[must_use]
pub fn is_windows_dark_mode() -> bool {
    let subkey: Vec<u16> = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let value: Vec<u16> = "AppsUseLightTheme"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut data: u32 = 0;
    let mut size: u32 = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::PCWSTR(subkey.as_ptr()),
            windows::core::PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast::<c_void>()),
            Some(&mut size),
        )
    };
    if status.is_ok() {
        data == 0
    } else {
        true
    }
}

/// Extracts the Win32 `HWND` from a `winit` window.
pub fn extract_hwnd(window: &Window) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(HWND(win32.hwnd.get() as *mut c_void)),
        _ => None,
    }
}

/// Applies Windows 11 dark immersive chrome, rounded window corners, extended glass margins,
/// and DWM Mica/Acrylic system backdrop.
pub fn configure_dwm_backdrop(window: &Window, backdrop: DwmBackdrop, dark_mode: bool) {
    let Some(hwnd) = extract_hwnd(window) else {
        return;
    };

    unsafe {
        let dark_val: i32 = if dark_mode { 1 } else { 0 };
        if let Err(err) = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_val as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        ) {
            warn!(error = %err, "DWMWA_USE_IMMERSIVE_DARK_MODE failed");
        }

        let corner_pref = DWMWCP_ROUND.0;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner_pref as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        );

        // 1px top margin preserves Windows 11 native borderless drop shadow and rounded corners
        // without triggering DWM desktop bleed-through behind an opaque GPU swapchain.
        let margins = MARGINS {
            cxLeftWidth: 0,
            cxRightWidth: 0,
            cyTopHeight: if backdrop == DwmBackdrop::None { 0 } else { 1 },
            cyBottomHeight: 0,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        let sbt: DWM_SYSTEMBACKDROP_TYPE = match backdrop {
            DwmBackdrop::Mica => DWMSBT_MAINWINDOW,
            DwmBackdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
            DwmBackdrop::MicaAlt => DWMSBT_TABBEDWINDOW,
            DwmBackdrop::None => DWMSBT_NONE,
        };
        let sbt_val = sbt.0;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&sbt_val as *const i32).cast::<c_void>(),
            size_of::<i32>() as u32,
        );
    }
}

/// Installs a `WM_NCHITTEST` subclass on the borderless Win32 window so native Aero Snap,
/// edge resizing, and titlebar dragging continue working seamlessly.
pub fn install_borderless_hittest(window: &Window) -> Arc<RwLock<CaptionHitState>> {
    let state = Arc::new(RwLock::new(CaptionHitState {
        titlebar_height: 60.0,
        interactive_rects: Vec::new(),
    }));
    let Some(hwnd) = extract_hwnd(window) else {
        return state;
    };

    let key = hwnd.0 as isize;
    if subclass_map().read().contains_key(&key) {
        return state;
    }

    unsafe {
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, borderless_wndproc as *const () as isize);
        let orig_proc: WNDPROC = if prev == 0 {
            None
        } else {
            Some(std::mem::transmute::<isize, unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>(prev))
        };
        subclass_map().write().insert(
            key,
            SubclassEntry {
                orig_proc,
                hit_state: Arc::clone(&state),
                device_change_cb: None,
            },
        );
    }

    state
}

/// Registers a callback invoked immediately on Win32 `WM_DEVICECHANGE` volume/device events.
pub fn set_device_change_callback(window: &Window, cb: Arc<dyn Fn() + Send + Sync>) {
    let Some(hwnd) = extract_hwnd(window) else {
        return;
    };
    let key = hwnd.0 as isize;
    if let Some(entry) = subclass_map().write().get_mut(&key) {
        entry.device_change_cb = Some(cb);
    }
}

unsafe extern "system" fn borderless_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_DEVICECHANGE: u32 = 0x0219;
    const DBT_DEVNODES_CHANGED: usize = 0x0007;
    const DBT_DEVICEARRIVAL: usize = 0x8000;
    const DBT_DEVICEQUERYREMOVE: usize = 0x8001;
    const DBT_DEVICEREMOVECOMPLETE: usize = 0x8004;

    if msg == WM_DEVICECHANGE
        && matches!(
            wparam.0,
            DBT_DEVICEARRIVAL
                | DBT_DEVICEQUERYREMOVE
                | DBT_DEVICEREMOVECOMPLETE
                | DBT_DEVNODES_CHANGED
        )
    {
        let cb = subclass_map()
            .read()
            .get(&(hwnd.0 as isize))
            .and_then(|e| e.device_change_cb.clone());
        if let Some(cb) = cb {
            cb();
        }
    }

    if msg == WM_NCHITTEST {
        let screen_x = (lparam.0 & 0xFFFF) as i16 as i32;
        let screen_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;

        let mut win_rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut win_rect) }.is_ok() {
            let zoomed = unsafe { IsZoomed(hwnd) }.as_bool();
            if !zoomed {
                const BORDER: i32 = 6;
                let left = screen_x < win_rect.left + BORDER;
                let right = screen_x >= win_rect.right - BORDER;
                let top = screen_y < win_rect.top + BORDER;
                let bottom = screen_y >= win_rect.bottom - BORDER;

                let edge = match (left, top, right, bottom) {
                    (true, true, _, _) => Some(HTTOPLEFT),
                    (_, true, true, _) => Some(HTTOPRIGHT),
                    (true, _, _, true) => Some(HTBOTTOMLEFT),
                    (_, _, true, true) => Some(HTBOTTOMRIGHT),
                    (true, _, _, _) => Some(HTLEFT),
                    (_, _, true, _) => Some(HTRIGHT),
                    (_, true, _, _) => Some(HTTOP),
                    (_, _, _, true) => Some(HTBOTTOM),
                    _ => None,
                };
                if let Some(hit) = edge {
                    return LRESULT(hit as isize);
                }
            }

            let mut pt = POINT {
                x: screen_x,
                y: screen_y,
            };
            if unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool() {
                let key = hwnd.0 as isize;
                if let Some(entry) = subclass_map().read().get(&key) {
                    let st = entry.hit_state.read();
                    let px = pt.x as f32;
                    let py = pt.y as f32;
                    if py >= 0.0 && py <= st.titlebar_height {
                        let on_control = st.interactive_rects.iter().any(|r| {
                            px >= r[0] && px <= r[0] + r[2] && py >= r[1] && py <= r[1] + r[3]
                        });
                        if !on_control {
                            return LRESULT(HTCAPTION as isize);
                        }
                    }
                }
            }
        }
    }

    let orig = subclass_map()
        .read()
        .get(&(hwnd.0 as isize))
        .and_then(|e| e.orig_proc);

    if let Some(proc_fn) = orig {
        unsafe { CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam) }
    } else {
        unsafe { windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}
