#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../wynx-ui/src/brand_logo.rs"]
mod brand_logo;

use std::cell::RefCell;
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DeleteObject,
    EndPaint, FF_SWISS, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, FillRect, GetDC, GetDeviceCaps, HBRUSH,
    HDC, HFONT, HGDIOBJ, InvalidateRect, LOGPIXELSX, OPAQUE, PAINTSTRUCT, ReleaseDC, SRCCOPY,
    SelectObject, SetBkColor, SetBkMode, SetTextColor, StretchDIBits, TRANSPARENT, TextOutW,
    UpdateWindow,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, IPersistFile,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW,
};
use windows::Win32::UI::Controls::{
    ICC_PROGRESS_CLASS, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_Programs, FOLDERID_RoamingAppData,
    FOS_FILEMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellLinkW,
    KF_FLAG_DEFAULT, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHGetKnownFolderPath,
    SIGDN_FILESYSPATH, ShellExecuteW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON,
    BS_PUSHBUTTON, CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, EN_CHANGE, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY,
    GetMessageW, GetSystemMetrics, GetWindowTextLengthW, GetWindowTextW, HMENU, IDC_ARROW,
    IsDialogMessageW, LoadCursorW, LoadIconW, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION,
    MB_OK, MB_YESNO, MSG, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW,
    SM_CXSCREEN, SM_CYSCREEN, SMTO_ABORTIFHUNG, SW_HIDE, SW_SHOW, SW_SHOWNORMAL, SendMessageTimeoutW,
    SendMessageW, SetWindowTextW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_APP, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_PAINT, WM_SETFONT, WM_SETTINGCHANGE, WNDCLASSEXW, WS_BORDER, WS_CAPTION,
    WS_CHILD, WS_CLIPCHILDREN, WS_GROUP, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VSCROLL,
};
use windows::core::{Interface, PCWSTR, PROPVARIANT, PWSTR, w};

const APP_NAME: &str = "WynxExp";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const APP_PUBLISHER: &str = "Aaryan Maurya (@aaryanmaurya10)";
const APP_REPOSITORY: &str = "https://github.com/aaryanmaurya10/WynxExp";
const UNINSTALL_REG_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\WynxExp";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const CLIENT_LOGICAL_W: i32 = 640;
const CLIENT_LOGICAL_H: i32 = 492;

const COLOR_BG: COLORREF = COLORREF(0x00F6F3F0);
const COLOR_HEADER: COLORREF = COLORREF(0x00FAF6F4);
const COLOR_EDIT_BG: COLORREF = COLORREF(0x00FFFFFF);
const COLOR_TEXT: COLORREF = COLORREF(0x001E1E24);

const PRIVACY_POLICY_TEXT: &str = include_str!("../../../docs/PRIVACY_POLICY.txt");
const TERMS_TEXT: &str = include_str!("../../../docs/TERMS_AND_CONDITIONS.txt");
const LICENSE_TEXT: &str = include_str!("../../../docs/LICENSE.txt");

#[cfg(has_embedded_payload)]
const EMBEDDED_PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.tar.zst"));
#[cfg(not(has_embedded_payload))]
const EMBEDDED_PAYLOAD: &[u8] = &[];

const PBM_SETPOS: u32 = 0x0402;
const PBM_SETRANGE32: u32 = 0x0406;
const EM_SETSEL: u32 = 0x00B1;
const EM_SCROLLCARET: u32 = 0x00B7;
const EM_LIMITTEXT: u32 = 0x00C5;
const EM_SETMARGINS: u32 = 0x00D3;
const EC_LEFT_AND_RIGHT_MARGIN: usize = 0x0003;
const BS_AUTORADIOBUTTON: u32 = 0x0000_0009;
const BS_PUSHLIKE: u32 = 0x0000_1000;
const BST_UNCHECKED: usize = 0;
const BST_CHECKED: usize = 1;
const IDYES_I32: i32 = 6;
const WM_INSTALL_PROGRESS: u32 = WM_APP + 10;
const WM_INSTALL_DONE: u32 = WM_APP + 11;

const ID_BTN_BACK: usize = 101;
const ID_BTN_NEXT: usize = 102;
const ID_BTN_CANCEL: usize = 103;
const ID_TAB_TERMS: usize = 201;
const ID_TAB_PRIVACY: usize = 202;
const ID_EDIT_LEGAL: usize = 203;
const ID_CHK_AGREE: usize = 204;
const ID_EDIT_DIR: usize = 301;
const ID_BTN_BROWSE: usize = 302;
const ID_LBL_SPACE: usize = 303;
const ID_CHK_DESKTOP: usize = 304;
const ID_CHK_STARTMENU: usize = 305;
const ID_CHK_REGISTER: usize = 306;
const ID_CHK_USER_PATH: usize = 307;
const ID_PROGRESS: usize = 401;
const ID_LBL_STATUS: usize = 402;
const ID_CHK_LAUNCH: usize = 501;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardPage {
    Welcome,
    Legal,
    Location,
    Installing,
    Complete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LegalDocTab {
    Terms,
    Privacy,
}

#[derive(Debug, Clone)]
struct InstallOptions {
    install_dir: PathBuf,
    create_desktop_shortcut: bool,
    create_start_menu_shortcut: bool,
    register_uninstall: bool,
    add_to_user_path: bool,
}

struct WizardState {
    hwnd: HWND,
    dpi_scale: f32,
    page: WizardPage,
    legal_tab: LegalDocTab,
    agreed_legal: bool,
    install_dir: PathBuf,
    create_desktop: bool,
    create_start_menu: bool,
    register_uninstall: bool,
    add_to_path: bool,
    launch_after: bool,
    install_error: Option<String>,

    logo_bgra: Vec<u8>,
    logo_w: u32,
    logo_h: u32,

    bg_brush: HBRUSH,
    header_brush: HBRUSH,
    edit_brush: HBRUSH,
    font_body: HFONT,
    font_bold: HFONT,
    font_title: HFONT,

    btn_back: HWND,
    btn_next: HWND,
    btn_cancel: HWND,
    lbl_welcome: HWND,
    tab_terms: HWND,
    tab_privacy: HWND,
    edit_legal: HWND,
    chk_agree: HWND,
    lbl_dir: HWND,
    edit_dir: HWND,
    btn_browse: HWND,
    lbl_space: HWND,
    chk_desktop: HWND,
    chk_startmenu: HWND,
    chk_register: HWND,
    chk_path: HWND,
    progress_bar: HWND,
    lbl_status: HWND,
    lbl_done: HWND,
    chk_launch: HWND,
}

impl WizardState {
    #[inline]
    fn sc(&self, logical: i32) -> i32 {
        (logical as f32 * self.dpi_scale).round() as i32
    }
}

thread_local! {
    static WIZARD_PTR: RefCell<Option<*mut WizardState>> = const { RefCell::new(None) };
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a.eq_ignore_ascii_case("--uninstall")) {
        let quiet = args.iter().any(|a| a.eq_ignore_ascii_case("--quiet"));
        return run_uninstaller(quiet);
    }

    let custom_dir = args
        .windows(2)
        .find(|w| w[0].eq_ignore_ascii_case("--dir"))
        .map(|w| PathBuf::from(&w[1]));

    if args.iter().any(|a| a.eq_ignore_ascii_case("--silent")) {
        let dir = custom_dir.unwrap_or_else(default_install_dir);
        validate_install_path(&dir)?;
        let _ = stop_running_wynxexp_if_needed(&dir, true);
        let opts = InstallOptions {
            install_dir: dir,
            create_desktop_shortcut: true,
            create_start_menu_shortcut: true,
            register_uninstall: true,
            add_to_user_path: false,
        };
        return perform_install(&opts, |_| {});
    }

    let start_at_location = custom_dir.is_some();
    run_gui_wizard(custom_dir.unwrap_or_else(default_install_dir), start_at_location)
}

fn run_gui_wizard(initial_dir: PathBuf, start_at_location: bool) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);

        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let app_icon = LoadIconW(hinst, PCWSTR(1usize as *const u16)).unwrap_or_default();

        let screen_hdc = GetDC(HWND::default());
        let dpi = if !screen_hdc.0.is_null() {
            let d = GetDeviceCaps(screen_hdc, LOGPIXELSX);
            let _ = ReleaseDC(HWND::default(), screen_hdc);
            d.max(96) as f32
        } else {
            96.0
        };
        let dpi_scale = (dpi / 96.0).clamp(1.0, 2.5);

        let class_name = w!("WynxExpSetupWindowClass");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wizard_wnd_proc),
            hInstance: hinst,
            hIcon: app_icon,
            hIconSm: app_icon,
            hCursor: LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(COLOR_BG),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let client_w = (CLIENT_LOGICAL_W as f32 * dpi_scale).round() as i32;
        let client_h = (CLIENT_LOGICAL_H as f32 * dpi_scale).round() as i32;
        let mut win_rc = RECT {
            left: 0,
            top: 0,
            right: client_w,
            bottom: client_h,
        };
        let _ = AdjustWindowRectEx(&mut win_rc, style, false, WINDOW_EX_STYLE(0));
        let win_w = win_rc.right - win_rc.left;
        let win_h = win_rc.bottom - win_rc.top;
        let sx = ((GetSystemMetrics(SM_CXSCREEN) - win_w) / 2).max(20);
        let sy = ((GetSystemMetrics(SM_CYSCREEN) - win_h) / 2).max(20);

        let (_, _, rgba) = brand_logo::build_wynx_brand_logo_rgba();
        let logo_disp = (60.0 * dpi_scale).round().max(32.0) as u32;
        let logo_bgra =
            rgba_to_header_blended_bgra(&rgba, 256, 256, logo_disp, logo_disp, [244, 246, 250]);

        let font_px = |pt: f32| -((pt * dpi_scale).round() as i32);
        let mut state = Box::new(WizardState {
            hwnd: HWND::default(),
            dpi_scale,
            page: if start_at_location {
                WizardPage::Location
            } else {
                WizardPage::Welcome
            },
            legal_tab: LegalDocTab::Terms,
            agreed_legal: start_at_location,
            install_dir: initial_dir,
            create_desktop: true,
            create_start_menu: true,
            register_uninstall: true,
            add_to_path: false,
            launch_after: true,
            install_error: None,
            logo_bgra,
            logo_w: logo_disp,
            logo_h: logo_disp,
            bg_brush: CreateSolidBrush(COLOR_BG),
            header_brush: CreateSolidBrush(COLOR_HEADER),
            edit_brush: CreateSolidBrush(COLOR_EDIT_BG),
            font_body: make_font("Segoe UI", font_px(14.0), FW_NORMAL.0 as i32),
            font_bold: make_font("Segoe UI", font_px(14.0), FW_SEMIBOLD.0 as i32),
            font_title: make_font("Segoe UI", font_px(20.0), FW_BOLD.0 as i32),
            btn_back: HWND::default(),
            btn_next: HWND::default(),
            btn_cancel: HWND::default(),
            lbl_welcome: HWND::default(),
            tab_terms: HWND::default(),
            tab_privacy: HWND::default(),
            edit_legal: HWND::default(),
            chk_agree: HWND::default(),
            lbl_dir: HWND::default(),
            edit_dir: HWND::default(),
            btn_browse: HWND::default(),
            lbl_space: HWND::default(),
            chk_desktop: HWND::default(),
            chk_startmenu: HWND::default(),
            chk_register: HWND::default(),
            chk_path: HWND::default(),
            progress_bar: HWND::default(),
            lbl_status: HWND::default(),
            lbl_done: HWND::default(),
            chk_launch: HWND::default(),
        });

        let raw_ptr = &mut *state as *mut WizardState;
        WIZARD_PTR.with(|cell| *cell.borrow_mut() = Some(raw_ptr));

        let win_title = to_wide_z(&format!("WynxExp v{APP_VERSION} Setup"));
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            PCWSTR(win_title.as_ptr()),
            style,
            sx,
            sy,
            win_w,
            win_h,
            HWND::default(),
            HMENU::default(),
            hinst,
            Some(raw_ptr.cast::<c_void>()),
        )?;

        let corner: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast::<c_void>(),
            std::mem::size_of_val(&corner) as u32,
        );

        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = UpdateWindow(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            if !IsDialogMessageW(hwnd, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let _ = DeleteObject(HGDIOBJ(state.bg_brush.0));
        let _ = DeleteObject(HGDIOBJ(state.header_brush.0));
        let _ = DeleteObject(HGDIOBJ(state.edit_brush.0));
        let _ = DeleteObject(HGDIOBJ(state.font_body.0));
        let _ = DeleteObject(HGDIOBJ(state.font_bold.0));
        let _ = DeleteObject(HGDIOBJ(state.font_title.0));
        WIZARD_PTR.with(|cell| *cell.borrow_mut() = None);
        CoUninitialize();
    }
    Ok(())
}

unsafe extern "system" fn wizard_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        unsafe {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let state = &mut *(cs.lpCreateParams as *mut WizardState);
            state.hwnd = hwnd;
            create_wizard_controls(state);
            apply_page_visibility(state);
        }
        return LRESULT(0);
    }

    let state_ptr = WIZARD_PTR.with(|cell| *cell.borrow());
    let Some(ptr) = state_ptr else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    let state = unsafe { &mut *ptr };

    match msg {
        WM_PAINT => {
            unsafe { paint_wizard_chrome(state) };
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut c_void);
            unsafe {
                SetBkMode(hdc, OPAQUE);
                SetBkColor(hdc, COLOR_EDIT_BG);
                SetTextColor(hdc, COLOR_TEXT);
            }
            LRESULT(state.edit_brush.0 as isize)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut c_void);
            let ctrl_hwnd = lparam.0 as *mut c_void;
            // Read-only EDIT controls send WM_CTLCOLORSTATIC in Win32; give them an opaque white brush
            // so scrolling never smears previous lines over transparent pixels.
            if ctrl_hwnd == state.edit_legal.0 || ctrl_hwnd == state.edit_dir.0 {
                unsafe {
                    SetBkMode(hdc, OPAQUE);
                    SetBkColor(hdc, COLOR_EDIT_BG);
                    SetTextColor(hdc, COLOR_TEXT);
                }
                return LRESULT(state.edit_brush.0 as isize);
            }
            unsafe {
                SetBkMode(hdc, OPAQUE);
                SetBkColor(hdc, COLOR_BG);
                SetTextColor(hdc, COLOR_TEXT);
            }
            LRESULT(state.bg_brush.0 as isize)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            let code = (wparam.0 >> 16) & 0xFFFF;
            unsafe { handle_command(state, id, code) };
            LRESULT(0)
        }
        WM_CLOSE => {
            if state.page == WizardPage::Installing {
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_INSTALL_PROGRESS => {
            let pct = wparam.0.min(100);
            unsafe {
                SendMessageW(state.progress_bar, PBM_SETPOS, WPARAM(pct), LPARAM(0));
                if lparam.0 != 0 {
                    let boxed = Box::from_raw(lparam.0 as *mut String);
                    set_win_text(state.lbl_status, &boxed);
                }
            }
            LRESULT(0)
        }
        WM_INSTALL_DONE => {
            unsafe {
                if lparam.0 != 0 {
                    let err_box = Box::from_raw(lparam.0 as *mut String);
                    state.install_error = Some(*err_box);
                    let msg_txt = format!(
                        "Installation failed:\r\n\r\n{}",
                        state.install_error.as_deref().unwrap_or("Unknown error")
                    );
                    let w_msg = to_wide_z(&msg_txt);
                    MessageBoxW(
                        hwnd,
                        PCWSTR(w_msg.as_ptr()),
                        w!("WynxExp Setup Error"),
                        MB_OK | MB_ICONERROR,
                    );
                    state.page = WizardPage::Location;
                } else {
                    state.page = WizardPage::Complete;
                    let done_txt = format!(
                        "WynxExp {APP_VERSION} has been successfully installed.\r\n\r\n\
                         Location:\r\n{}\r\n\r\n\
                         Created by {APP_PUBLISHER}\r\n{APP_REPOSITORY}\r\n\r\n\
                         Included documentation:\r\n\
                         • PRIVACY_POLICY.txt\r\n\
                         • TERMS_AND_CONDITIONS.txt\r\n\
                         • LICENSE.txt\r\n\r\n\
                         You can uninstall WynxExp anytime from Windows Installed Apps.",
                        state.install_dir.display()
                    );
                    set_win_text(state.lbl_done, &done_txt);
                }
                apply_page_visibility(state);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn create_wizard_controls(s: &mut WizardState) {
    let p = s.hwnd;
    let body_f = s.font_body;
    let bold_f = s.font_bold;

    let base_btn = WS_CHILD.0 | WS_TABSTOP.0;
    s.btn_back = make_ctrl(
        p, "BUTTON", "< Back", base_btn | BS_PUSHBUTTON as u32,
        s.sc(324), s.sc(446), s.sc(92), s.sc(30), ID_BTN_BACK, body_f,
    );
    s.btn_next = make_ctrl(
        p, "BUTTON", "Next >", base_btn | BS_DEFPUSHBUTTON as u32,
        s.sc(424), s.sc(446), s.sc(96), s.sc(30), ID_BTN_NEXT, bold_f,
    );
    s.btn_cancel = make_ctrl(
        p, "BUTTON", "Cancel", base_btn | BS_PUSHBUTTON as u32,
        s.sc(528), s.sc(446), s.sc(88), s.sc(30), ID_BTN_CANCEL, body_f,
    );

    let welcome_msg = format!(
        "Welcome to WynxExp {APP_VERSION}\r\n\
         Created by {APP_PUBLISHER}\r\n\r\n\
         A high-performance Windows file explorer built in Rust with GPU-accelerated \
         Liquid Glass refraction, NTFS MFT instant search, async non-blocking CRUD & Undo, \
         and native multi-format archive compression & extraction.\r\n\r\n\
         Before continuing, you will review the Terms & Conditions and Privacy Policy \
         (100% offline — zero telemetry or cloud collection), then choose your installation folder.\r\n\r\n\
         Source repository: {APP_REPOSITORY}\r\n\
         Click Next to continue."
    );
    s.lbl_welcome = make_ctrl(
        p, "STATIC", &welcome_msg, WS_CHILD.0,
        s.sc(24), s.sc(110), s.sc(592), s.sc(290), 0, body_f,
    );

    // Double '&&' escapes Win32 mnemonic underline so it displays "Terms & Conditions".
    let tab_btn_style = base_btn | BS_AUTORADIOBUTTON | BS_PUSHLIKE;
    s.tab_terms = make_ctrl(
        p, "BUTTON", "Terms && Conditions", tab_btn_style | WS_GROUP.0,
        s.sc(24), s.sc(102), s.sc(168), s.sc(28), ID_TAB_TERMS, bold_f,
    );
    s.tab_privacy = make_ctrl(
        p, "BUTTON", "Privacy Policy", tab_btn_style,
        s.sc(200), s.sc(102), s.sc(142), s.sc(28), ID_TAB_PRIVACY, bold_f,
    );
    let legal_style = WS_CHILD.0
        | WS_GROUP.0
        | WS_TABSTOP.0
        | WS_BORDER.0
        | WS_VSCROLL.0
        | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32;
    s.edit_legal = make_ctrl(
        p,
        "EDIT",
        "",
        legal_style,
        s.sc(24),
        s.sc(138),
        s.sc(592),
        s.sc(246),
        ID_EDIT_LEGAL,
        body_f,
    );
    let m_legal = s.sc(10) as usize;
    unsafe {
        SendMessageW(s.edit_legal, EM_LIMITTEXT, WPARAM(0), LPARAM(0));
        SendMessageW(
            s.edit_legal,
            EM_SETMARGINS,
            WPARAM(EC_LEFT_AND_RIGHT_MARGIN),
            LPARAM(((m_legal << 16) | m_legal) as isize),
        );
    }
    unsafe { select_legal_tab(s, LegalDocTab::Terms) };

    s.chk_agree = make_ctrl(
        p,
        "BUTTON",
        "I have read and agree to the Terms && Conditions and Privacy Policy",
        base_btn | BS_AUTOCHECKBOX as u32,
        s.sc(24),
        s.sc(394),
        s.sc(592),
        s.sc(24),
        ID_CHK_AGREE,
        bold_f,
    );

    s.lbl_dir = make_ctrl(
        p, "STATIC", "Destination Folder:", WS_CHILD.0,
        s.sc(24), s.sc(108), s.sc(592), s.sc(22), 0, bold_f,
    );
    let init_dir = s.install_dir.display().to_string();
    s.edit_dir = make_ctrl(
        p,
        "EDIT",
        &init_dir,
        WS_CHILD.0 | WS_TABSTOP.0 | WS_BORDER.0 | ES_AUTOHSCROLL as u32,
        s.sc(24),
        s.sc(136),
        s.sc(490),
        s.sc(26),
        ID_EDIT_DIR,
        body_f,
    );
    let m_dir = s.sc(6) as usize;
    unsafe {
        SendMessageW(
            s.edit_dir,
            EM_SETMARGINS,
            WPARAM(EC_LEFT_AND_RIGHT_MARGIN),
            LPARAM(((m_dir << 16) | m_dir) as isize),
        );
    }

    s.btn_browse = make_ctrl(
        p, "BUTTON", "Browse...", base_btn | BS_PUSHBUTTON as u32,
        s.sc(522), s.sc(135), s.sc(94), s.sc(28), ID_BTN_BROWSE, body_f,
    );
    s.lbl_space = make_ctrl(
        p, "STATIC", &disk_space_summary(&s.install_dir), WS_CHILD.0,
        s.sc(24), s.sc(172), s.sc(592), s.sc(22), ID_LBL_SPACE, body_f,
    );

    let chk_style = base_btn | BS_AUTOCHECKBOX as u32;
    s.chk_desktop = make_ctrl(
        p, "BUTTON", "Create Desktop shortcut (WynxExp)", chk_style,
        s.sc(24), s.sc(214), s.sc(560), s.sc(24), ID_CHK_DESKTOP, body_f,
    );
    s.chk_startmenu = make_ctrl(
        p, "BUTTON", "Create Start Menu shortcut (WynxExp)", chk_style,
        s.sc(24), s.sc(246), s.sc(560), s.sc(24), ID_CHK_STARTMENU, body_f,
    );
    s.chk_register = make_ctrl(
        p, "BUTTON", "Register in Windows Installed Apps (include Uninstaller)", chk_style,
        s.sc(24), s.sc(278), s.sc(560), s.sc(24), ID_CHK_REGISTER, body_f,
    );
    s.chk_path = make_ctrl(
        p, "BUTTON", "Add installation folder to User PATH (launch via WynxExp)", chk_style,
        s.sc(24), s.sc(310), s.sc(560), s.sc(24), ID_CHK_USER_PATH, body_f,
    );

    unsafe {
        SendMessageW(s.chk_desktop, BM_SETCHECK, WPARAM(BST_CHECKED), LPARAM(0));
        SendMessageW(s.chk_startmenu, BM_SETCHECK, WPARAM(BST_CHECKED), LPARAM(0));
        SendMessageW(s.chk_register, BM_SETCHECK, WPARAM(BST_CHECKED), LPARAM(0));
        if s.agreed_legal {
            SendMessageW(s.chk_agree, BM_SETCHECK, WPARAM(BST_CHECKED), LPARAM(0));
        }
    }

    s.lbl_status = make_ctrl(
        p, "STATIC", "Preparing installation...", WS_CHILD.0,
        s.sc(24), s.sc(168), s.sc(592), s.sc(24), ID_LBL_STATUS, body_f,
    );
    s.progress_bar = make_ctrl(
        p, "msctls_progress32", "", WS_CHILD.0,
        s.sc(24), s.sc(202), s.sc(592), s.sc(24), ID_PROGRESS, body_f,
    );
    unsafe {
        SendMessageW(s.progress_bar, PBM_SETRANGE32, WPARAM(0), LPARAM(100));
    }

    s.lbl_done = make_ctrl(
        p, "STATIC", "", WS_CHILD.0,
        s.sc(24), s.sc(110), s.sc(592), s.sc(230), 0, body_f,
    );
    s.chk_launch = make_ctrl(
        p, "BUTTON", "Launch WynxExp now", chk_style,
        s.sc(24), s.sc(360), s.sc(320), s.sc(24), ID_CHK_LAUNCH, bold_f,
    );
    unsafe {
        SendMessageW(s.chk_launch, BM_SETCHECK, WPARAM(BST_CHECKED), LPARAM(0));
    }
}

fn make_ctrl(
    parent: HWND,
    class: &str,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    font: HFONT,
) -> HWND {
    let c_w = to_wide_z(class);
    let t_w = to_wide_z(text);
    unsafe {
        let ctrl = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(c_w.as_ptr()),
            PCWSTR(t_w.as_ptr()),
            WINDOW_STYLE(style),
            x,
            y,
            w,
            h,
            parent,
            HMENU(id as *mut c_void),
            HINSTANCE::default(),
            None,
        )
        .unwrap_or_default();
        SendMessageW(ctrl, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
        ctrl
    }
}

unsafe fn apply_page_visibility(s: &WizardState) {
    let all = [
        s.lbl_welcome,
        s.tab_terms,
        s.tab_privacy,
        s.edit_legal,
        s.chk_agree,
        s.lbl_dir,
        s.edit_dir,
        s.btn_browse,
        s.lbl_space,
        s.chk_desktop,
        s.chk_startmenu,
        s.chk_register,
        s.chk_path,
        s.progress_bar,
        s.lbl_status,
        s.lbl_done,
        s.chk_launch,
    ];
    unsafe {
        for h in all {
            let _ = ShowWindow(h, SW_HIDE);
        }

        match s.page {
            WizardPage::Welcome => {
                let _ = ShowWindow(s.lbl_welcome, SW_SHOW);
                let _ = ShowWindow(s.btn_back, SW_SHOW);
                let _ = EnableWindow(s.btn_back, false);
                let _ = ShowWindow(s.btn_next, SW_SHOW);
                let _ = EnableWindow(s.btn_next, true);
                set_win_text(s.btn_next, "Next >");
                let _ = ShowWindow(s.btn_cancel, SW_SHOW);
                let _ = EnableWindow(s.btn_cancel, true);
            }
            WizardPage::Legal => {
                for h in [s.tab_terms, s.tab_privacy, s.edit_legal, s.chk_agree] {
                    let _ = ShowWindow(h, SW_SHOW);
                }
                let _ = EnableWindow(s.tab_terms, true);
                let _ = EnableWindow(s.tab_privacy, true);
                let _ = SendMessageW(
                    s.tab_terms,
                    BM_SETCHECK,
                    WPARAM(if s.legal_tab == LegalDocTab::Terms { BST_CHECKED } else { BST_UNCHECKED }),
                    LPARAM(0),
                );
                let _ = SendMessageW(
                    s.tab_privacy,
                    BM_SETCHECK,
                    WPARAM(if s.legal_tab == LegalDocTab::Privacy { BST_CHECKED } else { BST_UNCHECKED }),
                    LPARAM(0),
                );
                let _ = ShowWindow(s.btn_back, SW_SHOW);
                let _ = EnableWindow(s.btn_back, true);
                let _ = ShowWindow(s.btn_next, SW_SHOW);
                let _ = EnableWindow(s.btn_next, s.agreed_legal);
                set_win_text(s.btn_next, "Next >");
                let _ = ShowWindow(s.btn_cancel, SW_SHOW);
                let _ = EnableWindow(s.btn_cancel, true);
            }
            WizardPage::Location => {
                for h in [
                    s.lbl_dir,
                    s.edit_dir,
                    s.btn_browse,
                    s.lbl_space,
                    s.chk_desktop,
                    s.chk_startmenu,
                    s.chk_register,
                    s.chk_path,
                ] {
                    let _ = ShowWindow(h, SW_SHOW);
                }
                let _ = ShowWindow(s.btn_back, SW_SHOW);
                let _ = EnableWindow(s.btn_back, true);
                let _ = ShowWindow(s.btn_next, SW_SHOW);
                let _ = EnableWindow(s.btn_next, true);
                set_win_text(s.btn_next, "Install");
                let _ = ShowWindow(s.btn_cancel, SW_SHOW);
                let _ = EnableWindow(s.btn_cancel, true);
            }
            WizardPage::Installing => {
                let _ = ShowWindow(s.progress_bar, SW_SHOW);
                let _ = ShowWindow(s.lbl_status, SW_SHOW);
                let _ = EnableWindow(s.btn_back, false);
                let _ = EnableWindow(s.btn_next, false);
                let _ = EnableWindow(s.btn_cancel, false);
            }
            WizardPage::Complete => {
                let _ = ShowWindow(s.lbl_done, SW_SHOW);
                let _ = ShowWindow(s.chk_launch, SW_SHOW);
                let _ = ShowWindow(s.btn_back, SW_HIDE);
                let _ = ShowWindow(s.btn_cancel, SW_HIDE);
                let _ = ShowWindow(s.btn_next, SW_SHOW);
                let _ = EnableWindow(s.btn_next, true);
                set_win_text(s.btn_next, "Finish");
                let _ = SetFocus(s.btn_next);
            }
        }
        let _ = InvalidateRect(s.hwnd, None, true);
    }
}

unsafe fn handle_command(s: &mut WizardState, id: usize, code: usize) {
    unsafe {
        match id {
            ID_BTN_CANCEL => {
                if s.page != WizardPage::Installing {
                    let _ = DestroyWindow(s.hwnd);
                }
            }
            ID_BTN_BACK => {
                s.page = match s.page {
                    WizardPage::Legal => WizardPage::Welcome,
                    WizardPage::Location => WizardPage::Legal,
                    other => other,
                };
                apply_page_visibility(s);
            }
            ID_BTN_NEXT => match s.page {
                WizardPage::Welcome => {
                    s.page = WizardPage::Legal;
                    apply_page_visibility(s);
                }
                WizardPage::Legal => {
                    if s.agreed_legal {
                        s.page = WizardPage::Location;
                        apply_page_visibility(s);
                    }
                }
                WizardPage::Location => {
                    let raw = get_win_text(s.edit_dir);
                    let target_dir = PathBuf::from(raw.trim());
                    if let Err(err) = validate_install_path(&target_dir) {
                        let msg = to_wide_z(&err.to_string());
                        MessageBoxW(
                            s.hwnd,
                            PCWSTR(msg.as_ptr()),
                            w!("Invalid Destination Folder"),
                            MB_OK | MB_ICONERROR,
                        );
                        return;
                    }

                    // Pre-flight writability check (handles Program Files UAC elevation gracefully)
                    if let Err(perm_err) = probe_dir_writable(&target_dir) {
                        if perm_err.kind() == std::io::ErrorKind::PermissionDenied {
                            let ask = MessageBoxW(
                                s.hwnd,
                                w!("Administrator permission is required to install into this folder.\r\n\r\nRestart Setup as Administrator?"),
                                w!("Administrator Permission Required"),
                                MB_YESNO | MB_ICONQUESTION,
                            );
                            if ask.0 == IDYES_I32 && relaunch_elevated(&target_dir).is_ok() {
                                let _ = DestroyWindow(s.hwnd);
                            }
                            return;
                        }
                        let msg = to_wide_z(&format!(
                            "Cannot write to '{}':\r\n{}",
                            target_dir.display(),
                            perm_err
                        ));
                        MessageBoxW(
                            s.hwnd,
                            PCWSTR(msg.as_ptr()),
                            w!("WynxExp Setup Error"),
                            MB_OK | MB_ICONERROR,
                        );
                        return;
                    }

                    if !stop_running_wynxexp_if_needed(&target_dir, false) {
                        return;
                    }

                    s.install_dir = target_dir;
                    s.create_desktop = is_checked(s.chk_desktop);
                    s.create_start_menu = is_checked(s.chk_startmenu);
                    s.register_uninstall = is_checked(s.chk_register);
                    s.add_to_path = is_checked(s.chk_path);

                    let opts = InstallOptions {
                        install_dir: s.install_dir.clone(),
                        create_desktop_shortcut: s.create_desktop,
                        create_start_menu_shortcut: s.create_start_menu,
                        register_uninstall: s.register_uninstall,
                        add_to_user_path: s.add_to_path,
                    };
                    s.page = WizardPage::Installing;
                    apply_page_visibility(s);
                    let hwnd_raw = s.hwnd.0 as isize;
                    std::thread::spawn(move || {
                        let hwnd = HWND(hwnd_raw as *mut c_void);
                        let res = perform_install(&opts, |(pct, msg_txt)| {
                            let boxed = Box::into_raw(Box::new(msg_txt.to_string()));
                            let _ = PostMessageW(
                                hwnd,
                                WM_INSTALL_PROGRESS,
                                WPARAM(pct),
                                LPARAM(boxed as isize),
                            );
                        });
                        let err_ptr = match res {
                            Ok(()) => 0,
                            Err(e) => Box::into_raw(Box::new(e.to_string())) as isize,
                        };
                        let _ = PostMessageW(hwnd, WM_INSTALL_DONE, WPARAM(0), LPARAM(err_ptr));
                    });
                }
                WizardPage::Complete => {
                    s.launch_after = is_checked(s.chk_launch);
                    if s.launch_after {
                        let exe = s.install_dir.join("WynxExp.exe");
                        if exe.is_file() {
                            let exe_w = to_wide_z(&exe.display().to_string());
                            let dir_w = to_wide_z(&s.install_dir.display().to_string());
                            ShellExecuteW(
                                HWND::default(),
                                w!("open"),
                                PCWSTR(exe_w.as_ptr()),
                                PCWSTR::null(),
                                PCWSTR(dir_w.as_ptr()),
                                SW_SHOWNORMAL,
                            );
                        }
                    }
                    let _ = DestroyWindow(s.hwnd);
                }
                WizardPage::Installing => {}
            },
            ID_TAB_TERMS => select_legal_tab(s, LegalDocTab::Terms),
            ID_TAB_PRIVACY => select_legal_tab(s, LegalDocTab::Privacy),
            ID_CHK_AGREE => {
                s.agreed_legal = is_checked(s.chk_agree);
                let _ = EnableWindow(s.btn_next, s.agreed_legal);
            }
            ID_BTN_BROWSE => {
                if let Some(folder) =
                    pick_install_folder(s.hwnd, "Choose WynxExp Installation Folder")
                {
                    let target = if folder
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.eq_ignore_ascii_case(APP_NAME))
                    {
                        folder
                    } else {
                        folder.join(APP_NAME)
                    };
                    s.install_dir = target.clone();
                    set_win_text(s.edit_dir, &target.display().to_string());
                    set_win_text(s.lbl_space, &disk_space_summary(&target));
                }
            }
            ID_EDIT_DIR if code == EN_CHANGE as usize => {
                let txt = get_win_text(s.edit_dir);
                if !txt.trim().is_empty() {
                    set_win_text(s.lbl_space, &disk_space_summary(Path::new(txt.trim())));
                }
            }
            _ => {}
        }
    }
}

unsafe fn paint_wizard_chrome(s: &WizardState) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(s.hwnd, &mut ps);

        let w_px = s.sc(CLIENT_LOGICAL_W);
        let hdr_h = s.sc(88);
        let footer_y = s.sc(432);

        FillRect(
            hdc,
            &RECT {
                left: 0,
                top: 0,
                right: w_px,
                bottom: hdr_h,
            },
            s.header_brush,
        );

        let sep_brush = CreateSolidBrush(COLORREF(0x00DCD6D0));
        FillRect(
            hdc,
            &RECT {
                left: 0,
                top: hdr_h,
                right: w_px,
                bottom: hdr_h + 1,
            },
            sep_brush,
        );
        FillRect(
            hdc,
            &RECT {
                left: 0,
                top: footer_y,
                right: w_px,
                bottom: footer_y + 1,
            },
            sep_brush,
        );
        let _ = DeleteObject(HGDIOBJ(sep_brush.0));

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: s.logo_w as i32,
                biHeight: -(s.logo_h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        StretchDIBits(
            hdc,
            s.sc(24),
            s.sc(14),
            s.sc(60),
            s.sc(60),
            0,
            0,
            s.logo_w as i32,
            s.logo_h as i32,
            Some(s.logo_bgra.as_ptr().cast::<c_void>()),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );

        SetBkMode(hdc, TRANSPARENT);
        let old_font = SelectObject(hdc, HGDIOBJ(s.font_title.0));
        SetTextColor(hdc, COLORREF(0x00241D18));
        let title = to_wide_z(&format!("WynxExp v{APP_VERSION} Setup"));
        let _ = TextOutW(
            hdc,
            s.sc(98),
            s.sc(20),
            &title[..title.len() - 1],
        );

        SelectObject(hdc, HGDIOBJ(s.font_body.0));
        SetTextColor(hdc, COLORREF(0x00726860));
        let subtitle = match s.page {
            WizardPage::Welcome => "Fluent Frosted Glass File Explorer for Windows",
            WizardPage::Legal => "Please review the Terms & Conditions and Privacy Policy",
            WizardPage::Location => "Select installation destination and shortcuts",
            WizardPage::Installing => "Installing WynxExp onto your computer...",
            WizardPage::Complete => "Installation complete",
        };
        let sub_w = to_wide_z(subtitle);
        let _ = TextOutW(
            hdc,
            s.sc(98),
            s.sc(48),
            &sub_w[..sub_w.len() - 1],
        );
        SelectObject(hdc, old_font);

        let _ = EndPaint(s.hwnd, &ps);
    }
}

fn validate_install_path(dir: &Path) -> Result<()> {
    let raw = dir.as_os_str().to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("Please specify a destination folder.");
    }
    if !dir.is_absolute() {
        anyhow::bail!("Destination folder must be an absolute path (for example, C:\\Users\\...\\WynxExp).");
    }
    let bad_chars = ['<', '>', '"', '|', '?', '*'];
    if trimmed.chars().any(|c| bad_chars.contains(&c)) {
        anyhow::bail!("Destination path contains invalid characters.");
    }
    Ok(())
}

fn probe_dir_writable(dir: &Path) -> std::io::Result<()> {
    if dir.exists() {
        let probe = dir.join(format!(".wynx_probe_{}.tmp", std::process::id()));
        fs::write(&probe, b"ok")?;
        let _ = fs::remove_file(&probe);
        return Ok(());
    }
    // Walk up to existing ancestor to verify write permissions without leaving empty dirs behind
    let mut anc = dir.to_path_buf();
    while !anc.exists() {
        if !anc.pop() {
            break;
        }
    }
    let probe = anc.join(format!(".wynx_probe_{}.tmp", std::process::id()));
    fs::write(&probe, b"ok")?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

fn relaunch_elevated(dir: &Path) -> Result<()> {
    let cur = std::env::current_exe()?;
    let cur_w = to_wide_z(&cur.display().to_string());
    let params = format!("--dir \"{}\"", dir.display());
    let params_w = to_wide_z(&params);
    unsafe {
        ShellExecuteW(
            HWND::default(),
            w!("runas"),
            PCWSTR(cur_w.as_ptr()),
            PCWSTR(params_w.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
    Ok(())
}

fn stop_running_wynxexp_if_needed(install_dir: &Path, silent: bool) -> bool {
    let exe = install_dir.join("WynxExp.exe");
    if !exe.exists() {
        return true;
    }
    if OpenOptions::new().write(true).open(&exe).is_ok() {
        return true;
    }
    if !silent {
        let ans = unsafe {
            MessageBoxW(
                HWND::default(),
                w!("WynxExp is currently running in the target folder.\r\n\r\nClose WynxExp automatically and continue installation?"),
                w!("WynxExp Setup"),
                MB_YESNO | MB_ICONQUESTION,
            )
        };
        if ans.0 != IDYES_I32 {
            return false;
        }
    }
    let _ = Command::new("taskkill.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/IM", "WynxExp.exe", "/F"])
        .status();
    std::thread::sleep(std::time::Duration::from_millis(250));
    true
}

fn perform_install(opts: &InstallOptions, mut report: impl FnMut((usize, &str))) -> Result<()> {
    validate_install_path(&opts.install_dir)?;

    report((10, "Creating installation directory..."));
    fs::create_dir_all(&opts.install_dir).with_context(|| {
        format!(
            "Unable to create directory '{}'.",
            opts.install_dir.display()
        )
    })?;

    report((28, "Extracting WynxExp application & verifying integrity..."));
    extract_payload_atomic(&opts.install_dir)?;

    report((52, "Writing Privacy Policy, Terms & Conditions, and License..."));
    fs::write(opts.install_dir.join("PRIVACY_POLICY.txt"), PRIVACY_POLICY_TEXT)?;
    fs::write(
        opts.install_dir.join("TERMS_AND_CONDITIONS.txt"),
        TERMS_TEXT,
    )?;
    fs::write(opts.install_dir.join("LICENSE.txt"), LICENSE_TEXT)?;

    report((68, "Installing Uninstaller..."));
    let uninstall_exe = opts.install_dir.join("Uninstall.exe");
    if let Ok(cur_exe) = std::env::current_exe() {
        if !cur_exe
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&uninstall_exe.as_os_str().to_string_lossy())
        {
            fs::copy(&cur_exe, &uninstall_exe)
                .context("failed to copy Uninstall.exe into installation folder")?;
        }
    }

    let app_exe = opts.install_dir.join("WynxExp.exe");
    verify_installed_files(&opts.install_dir)?;

    let _co = CoInitializeSafe::new();

    if opts.create_desktop_shortcut {
        report((78, "Creating Desktop shortcut..."));
        if let Some(desktop) = known_folder(FOLDERID_Desktop) {
            let lnk = desktop.join("WynxExp.lnk");
            let _ = create_shortcut(
                &lnk,
                &app_exe,
                &opts.install_dir,
                "WynxExp - Liquid Glass File Explorer",
            );
        }
    }

    if opts.create_start_menu_shortcut {
        report((86, "Creating Start Menu shortcuts..."));
        if let Some(programs) = known_folder(FOLDERID_Programs) {
            let menu_dir = programs.join(APP_NAME);
            let _ = fs::create_dir_all(&menu_dir);
            let _ = create_shortcut(
                &menu_dir.join("WynxExp.lnk"),
                &app_exe,
                &opts.install_dir,
                "WynxExp - Liquid Glass File Explorer",
            );
            if uninstall_exe.is_file() {
                let _ = create_shortcut_with_args(
                    &menu_dir.join("Uninstall WynxExp.lnk"),
                    &uninstall_exe,
                    "--uninstall",
                    &opts.install_dir,
                    "Uninstall WynxExp",
                );
            }
        }
    }

    if opts.register_uninstall {
        report((93, "Registering WynxExp in Windows Installed Apps..."));
        register_uninstall_entry(&opts.install_dir, &app_exe, &uninstall_exe)?;
    }

    if opts.add_to_user_path {
        report((97, "Adding WynxExp to User PATH..."));
        add_dir_to_user_path(&opts.install_dir);
    }

    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }

    report((100, "Installation verified and complete!"));
    Ok(())
}

fn extract_payload_atomic(dest_dir: &Path) -> Result<()> {
    let dest_exe = dest_dir.join("WynxExp.exe");
    let stage_dir = dest_dir.join(format!("._wynx_stage_{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage_dir);
    fs::create_dir_all(&stage_dir)?;

    let res = (|| -> Result<()> {
        if !EMBEDDED_PAYLOAD.is_empty() {
            let tmp_archive = stage_dir.join("payload.tar.zst");
            fs::write(&tmp_archive, EMBEDDED_PAYLOAD)?;
            let out = Command::new("tar.exe")
                .creation_flags(CREATE_NO_WINDOW)
                .arg("-xf")
                .arg(&tmp_archive)
                .arg("-C")
                .arg(&stage_dir)
                .output()
                .context("failed to launch tar.exe to unpack WynxExp payload")?;
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr);
                anyhow::bail!("tar.exe failed ({}): {}", out.status, stderr.trim());
            }
            let staged_exe = stage_dir.join("WynxExp.exe");
            if !staged_exe.is_file() || fs::metadata(&staged_exe)?.len() < 100_000 {
                anyhow::bail!("extracted WynxExp.exe failed integrity check");
            }
            if dest_exe.exists() {
                fs::remove_file(&dest_exe).context("failed to replace existing WynxExp.exe")?;
            }
            fs::rename(&staged_exe, &dest_exe)
                .or_else(|_| fs::copy(&staged_exe, &dest_exe).map(|_| ()))?;
            return Ok(());
        }

        if let Ok(cur) = std::env::current_exe() {
            if let Some(parent) = cur.parent() {
                let sibling = parent.join("WynxExp.exe");
                if sibling.is_file() {
                    fs::copy(&sibling, &dest_exe)?;
                    return Ok(());
                }
            }
        }
        anyhow::bail!("No WynxExp.exe release payload bundled in this build.");
    })();

    let _ = fs::remove_dir_all(&stage_dir);
    res
}

fn verify_installed_files(dir: &Path) -> Result<()> {
    for req in [
        "WynxExp.exe",
        "PRIVACY_POLICY.txt",
        "TERMS_AND_CONDITIONS.txt",
        "LICENSE.txt",
    ] {
        let p = dir.join(req);
        let meta = fs::metadata(&p)
            .with_context(|| format!("verification failed: missing '{}'", p.display()))?;
        if meta.len() == 0 {
            anyhow::bail!("verification failed: '{}' is empty", p.display());
        }
    }
    Ok(())
}

fn run_uninstaller(quiet: bool) -> Result<()> {
    if !quiet {
        let ans = unsafe {
            MessageBoxW(
                HWND::default(),
                w!("Are you sure you want to uninstall WynxExp and remove its shortcuts?"),
                w!("Uninstall WynxExp"),
                MB_YESNO | MB_ICONQUESTION,
            )
        };
        if ans.0 != IDYES_I32 {
            return Ok(());
        }
    }

    let install_dir = read_uninstall_install_location().or_else(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
    });

    let _ = Command::new("taskkill.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/IM", "WynxExp.exe", "/F"])
        .status();

    if let Some(desktop) = known_folder(FOLDERID_Desktop) {
        let _ = fs::remove_file(desktop.join("WynxExp.lnk"));
    }
    if let Some(programs) = known_folder(FOLDERID_Programs) {
        let _ = fs::remove_dir_all(programs.join(APP_NAME));
    }

    unsafe {
        let sub_w = to_wide_z(UNINSTALL_REG_SUBKEY);
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()));
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }

    if let Some(dir) = &install_dir {
        remove_dir_from_user_path(dir);
        for fname in [
            "WynxExp.exe",
            "PRIVACY_POLICY.txt",
            "TERMS_AND_CONDITIONS.txt",
            "LICENSE.txt",
        ] {
            let _ = fs::remove_file(dir.join(fname));
        }

        let dir_s = dir.display().to_string();
        if !dir_s.is_empty() {
            let _ = Command::new("cmd.exe")
                .creation_flags(CREATE_NO_WINDOW)
                .args([
                    "/C",
                    &format!("ping -n 2 127.0.0.1 >nul & rmdir /S /Q \"{dir_s}\""),
                ])
                .spawn();
        }
    }

    if !quiet {
        let rm_cfg = unsafe {
            MessageBoxW(
                HWND::default(),
                w!("Do you also want to delete your saved WynxExp settings and pins (%APPDATA%\\WynxExp)?"),
                w!("WynxExp Uninstaller"),
                MB_YESNO | MB_ICONQUESTION,
            )
        };
        if rm_cfg.0 == IDYES_I32 {
            if let Some(appdata) = known_folder(FOLDERID_RoamingAppData) {
                let _ = fs::remove_dir_all(appdata.join(APP_NAME));
            }
        }
        unsafe {
            MessageBoxW(
                HWND::default(),
                w!("WynxExp has been uninstalled."),
                w!("WynxExp Uninstaller"),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    Ok(())
}

fn default_install_dir() -> PathBuf {
    known_folder(FOLDERID_LocalAppData)
        .map(|p| p.join("Programs").join(APP_NAME))
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\WynxExp"))
}

fn known_folder(id: windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let pw: PWSTR = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
        let s = pw.to_string().ok();
        CoTaskMemFree(Some(pw.0.cast()));
        s.map(PathBuf::from)
    }
}

fn disk_space_summary(path: &Path) -> String {
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        if !probe.pop() {
            break;
        }
    }
    let root = if probe.as_os_str().is_empty() {
        PathBuf::from(r"C:\")
    } else {
        probe
    };
    let w_root = to_wide_z(&root.display().to_string());
    let mut free_avail = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(PCWSTR(w_root.as_ptr()), Some(&mut free_avail), None, None) };
    if ok.is_ok() {
        let gb = free_avail as f64 / (1024.0 * 1024.0 * 1024.0);
        format!("Space required: ~9.5 MB   |   Available on drive: {gb:.1} GB")
    } else {
        "Space required: ~9.5 MB".to_string()
    }
}

fn pick_install_folder(owner: HWND, title: &str) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let title_w = to_wide_z(title);
        let opts = dialog.GetOptions().ok()? | FOS_FILEMUSTEXIST | FOS_PICKFOLDERS;
        dialog.SetOptions(opts).ok()?;
        dialog.SetTitle(PCWSTR(title_w.as_ptr())).ok()?;
        if dialog.Show(owner).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = pwstr.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(pwstr.0.cast()));
        s
    }
}

fn create_shortcut(lnk: &Path, target: &Path, work_dir: &Path, desc: &str) -> Result<()> {
    create_shortcut_with_args(lnk, target, "", work_dir, desc)
}

fn create_shortcut_with_args(
    lnk: &Path,
    target: &Path,
    args: &str,
    work_dir: &Path,
    desc: &str,
) -> Result<()> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL)?;
        let t_w = to_wide_z(&target.display().to_string());
        let d_w = to_wide_z(&work_dir.display().to_string());
        let desc_w = to_wide_z(desc);
        link.SetPath(PCWSTR(t_w.as_ptr()))?;
        link.SetWorkingDirectory(PCWSTR(d_w.as_ptr()))?;
        link.SetDescription(PCWSTR(desc_w.as_ptr()))?;
        link.SetIconLocation(PCWSTR(t_w.as_ptr()), 0)?;
        if !args.is_empty() {
            let a_w = to_wide_z(args);
            link.SetArguments(PCWSTR(a_w.as_ptr()))?;
        }
        if target
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("WynxExp.exe"))
        {
            if let Ok(store) = link.cast::<IPropertyStore>() {
                let id_prop = PROPVARIANT::from("WynxExp.FileExplorer.1");
                let _ = store.SetValue(&PKEY_AppUserModel_ID, &id_prop);
                let _ = store.Commit();
            }
        }
        let pf: IPersistFile = link.cast()?;
        let l_w = to_wide_z(&lnk.display().to_string());
        pf.Save(PCWSTR(l_w.as_ptr()), true)?;
    }
    Ok(())
}

fn register_uninstall_entry(
    install_dir: &Path,
    app_exe: &Path,
    uninstall_exe: &Path,
) -> Result<()> {
    unsafe {
        let sub_w = to_wide_z(UNINSTALL_REG_SUBKEY);
        let mut hkey = HKEY::default();
        let err = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        );
        err.ok()?;
        let res = (|| -> Result<()> {
            set_reg_sz(hkey, "DisplayName", APP_NAME)?;
            set_reg_sz(hkey, "DisplayVersion", APP_VERSION)?;
            set_reg_sz(hkey, "Publisher", APP_PUBLISHER)?;
            set_reg_sz(hkey, "URLInfoAbout", APP_REPOSITORY)?;
            set_reg_sz(hkey, "HelpLink", APP_REPOSITORY)?;
            set_reg_sz(hkey, "DisplayIcon", &format!("{},0", app_exe.display()))?;
            set_reg_sz(hkey, "InstallLocation", &install_dir.display().to_string())?;
            set_reg_sz(
                hkey,
                "UninstallString",
                &format!("\"{}\" --uninstall", uninstall_exe.display()),
            )?;
            set_reg_sz(
                hkey,
                "QuietUninstallString",
                &format!("\"{}\" --uninstall --quiet", uninstall_exe.display()),
            )?;
            set_reg_dword(hkey, "EstimatedSize", 9_800)?;
            set_reg_dword(hkey, "NoModify", 1)?;
            set_reg_dword(hkey, "NoRepair", 1)?;
            Ok(())
        })();
        let _ = RegCloseKey(hkey);
        res
    }
}

fn read_uninstall_install_location() -> Option<PathBuf> {
    unsafe {
        let sub_w = to_wide_z(UNINSTALL_REG_SUBKEY);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let val = get_reg_sz(hkey, "InstallLocation").map(PathBuf::from);
        let _ = RegCloseKey(hkey);
        val
    }
}

fn add_dir_to_user_path(dir: &Path) {
    let dir_str = dir.display().to_string();
    unsafe {
        let sub_w = to_wide_z("Environment");
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_READ | KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_err()
        {
            return;
        }
        let cur = get_reg_sz(hkey, "Path").unwrap_or_default();
        let already = cur
            .split(';')
            .any(|p| p.trim().eq_ignore_ascii_case(&dir_str));
        if !already {
            let updated = if cur.trim().is_empty() {
                dir_str
            } else {
                format!("{};{}", cur.trim_end_matches(';'), dir_str)
            };
            let _ = set_reg_sz(hkey, "Path", &updated);
            broadcast_env_change();
        }
        let _ = RegCloseKey(hkey);
    }
}

fn remove_dir_from_user_path(dir: &Path) {
    let dir_str = dir.display().to_string();
    unsafe {
        let sub_w = to_wide_z("Environment");
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_READ | KEY_WRITE,
            &mut hkey,
        )
        .is_err()
        {
            return;
        }
        if let Some(cur) = get_reg_sz(hkey, "Path") {
            let kept: Vec<&str> = cur
                .split(';')
                .filter(|p| !p.trim().is_empty() && !p.trim().eq_ignore_ascii_case(&dir_str))
                .collect();
            let _ = set_reg_sz(hkey, "Path", &kept.join(";"));
            broadcast_env_change();
        }
        let _ = RegCloseKey(hkey);
    }
}

fn broadcast_env_change() {
    let env_w = to_wide_z("Environment");
    let mut result = 0usize;
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND(0xFFFF as *mut c_void), // HWND_BROADCAST
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(env_w.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            250,
            Some(&mut result),
        );
    }
}

unsafe fn set_reg_sz(hkey: HKEY, name: &str, value: &str) -> Result<()> {
    let n_w = to_wide_z(name);
    let v_w = to_wide_z(value);
    unsafe {
        let bytes = std::slice::from_raw_parts(v_w.as_ptr().cast::<u8>(), v_w.len() * 2);
        WIN32_ERROR(
            RegSetValueExW(hkey, PCWSTR(n_w.as_ptr()), 0, REG_SZ, Some(bytes)).0,
        )
        .ok()?;
    }
    Ok(())
}

unsafe fn set_reg_dword(hkey: HKEY, name: &str, value: u32) -> Result<()> {
    let n_w = to_wide_z(name);
    let bytes = value.to_le_bytes();
    unsafe {
        WIN32_ERROR(
            RegSetValueExW(hkey, PCWSTR(n_w.as_ptr()), 0, REG_DWORD, Some(&bytes)).0,
        )
        .ok()?;
    }
    Ok(())
}

unsafe fn get_reg_sz(hkey: HKEY, name: &str) -> Option<String> {
    let n_w = to_wide_z(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    unsafe {
        if RegQueryValueExW(
            hkey,
            PCWSTR(n_w.as_ptr()),
            None,
            Some(&mut ty),
            None,
            Some(&mut len),
        )
        .is_err()
            || len < 2
        {
            return None;
        }
        let mut buf = vec![0u16; (len as usize) / 2 + 1];
        if RegQueryValueExW(
            hkey,
            PCWSTR(n_w.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut len),
        )
        .is_err()
        {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

struct CoInitializeSafe(bool);
impl CoInitializeSafe {
    fn new() -> Self {
        let ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        Self(ok)
    }
}
impl Drop for CoInitializeSafe {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn rgba_to_header_blended_bgra(
    rgba: &[u8],
    sw: u32,
    sh: u32,
    dw: u32,
    dh: u32,
    bg_rgb: [u8; 3],
) -> Vec<u8> {
    let mut out = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        let y0 = (dy * sh) / dh;
        let y1 = (((dy + 1) * sh) / dh).max(y0 + 1).min(sh);
        for dx in 0..dw {
            let x0 = (dx * sw) / dw;
            let x1 = (((dx + 1) * sw) / dw).max(x0 + 1).min(sw);
            let mut pr = 0.0_f32;
            let mut pg = 0.0_f32;
            let mut pb = 0.0_f32;
            let mut pa = 0.0_f32;
            let mut count = 0.0_f32;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * sw + sx) * 4) as usize;
                    let a = f32::from(rgba[i + 3]) / 255.0;
                    pr += f32::from(rgba[i]) * a;
                    pg += f32::from(rgba[i + 1]) * a;
                    pb += f32::from(rgba[i + 2]) * a;
                    pa += a;
                    count += 1.0;
                }
            }
            let r = ((pr + f32::from(bg_rgb[0]) * (count - pa)) / count).round().clamp(0.0, 255.0) as u8;
            let g = ((pg + f32::from(bg_rgb[1]) * (count - pa)) / count).round().clamp(0.0, 255.0) as u8;
            let b = ((pb + f32::from(bg_rgb[2]) * (count - pa)) / count).round().clamp(0.0, 255.0) as u8;
            let di = ((dy * dw + dx) * 4) as usize;
            out[di] = b;
            out[di + 1] = g;
            out[di + 2] = r;
            out[di + 3] = 255;
        }
    }
    out
}

unsafe fn make_font(face: &str, height: i32, weight: i32) -> HFONT {
    let f_w = to_wide_z(face);
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            0,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            PCWSTR(f_w.as_ptr()),
        )
    }
}

unsafe fn set_win_text(hwnd: HWND, txt: &str) {
    let w = to_wide_z(txt);
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(w.as_ptr()));
    }
}

unsafe fn get_win_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

unsafe fn is_checked(hwnd: HWND) -> bool {
    unsafe { SendMessageW(hwnd, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == BST_CHECKED as isize }
}

fn normalize_crlf(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 64);
    let mut prev_cr = false;
    for ch in s.chars() {
        if ch == '\n' && !prev_cr {
            out.push_str("\r\n");
        } else {
            out.push(ch);
        }
        prev_cr = ch == '\r';
    }
    out
}

unsafe fn select_legal_tab(s: &mut WizardState, tab: LegalDocTab) {
    s.legal_tab = tab;
    let body = match tab {
        LegalDocTab::Terms => normalize_crlf(TERMS_TEXT),
        LegalDocTab::Privacy => normalize_crlf(PRIVACY_POLICY_TEXT),
    };
    unsafe {
        set_win_text(s.edit_legal, &body);
        SendMessageW(s.edit_legal, EM_SETSEL, WPARAM(0), LPARAM(0));
        SendMessageW(s.edit_legal, EM_SCROLLCARET, WPARAM(0), LPARAM(0));
        SendMessageW(
            s.tab_terms,
            BM_SETCHECK,
            WPARAM(if tab == LegalDocTab::Terms { BST_CHECKED } else { BST_UNCHECKED }),
            LPARAM(0),
        );
        SendMessageW(
            s.tab_privacy,
            BM_SETCHECK,
            WPARAM(if tab == LegalDocTab::Privacy { BST_CHECKED } else { BST_UNCHECKED }),
            LPARAM(0),
        );
    }
}

fn to_wide_z(s: &str) -> Vec<u16> {
    let mut w: Vec<u16> = s.encode_utf16().collect();
    w.push(0);
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_crlf_converts_lf_only_once() {
        assert_eq!(normalize_crlf("a\nb\r\nc"), "a\r\nb\r\nc");
    }

    #[test]
    fn default_install_dir_ends_with_wynxexp() {
        let p = default_install_dir();
        assert_eq!(p.file_name().and_then(|n| n.to_str()), Some("WynxExp"));
    }

    #[test]
    fn validates_install_paths_strictly() {
        assert!(validate_install_path(Path::new("")).is_err());
        assert!(validate_install_path(Path::new("relative\\dir")).is_err());
        assert!(validate_install_path(Path::new("C:\\Bad|Path\\WynxExp")).is_err());
        assert!(validate_install_path(Path::new("C:\\Programs\\WynxExp")).is_ok());
    }

    #[test]
    fn to_wide_z_preserves_full_legal_documents() {
        for doc in [TERMS_TEXT, PRIVACY_POLICY_TEXT] {
            let crlf = normalize_crlf(doc);
            let wide = to_wide_z(&crlf);
            let roundtrip = String::from_utf16_lossy(&wide[..wide.len() - 1]);
            assert_eq!(roundtrip, crlf);
            assert!(roundtrip.chars().count() > 2080);
        }
    }
}
