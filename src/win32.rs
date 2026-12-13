use std::ffi::c_void;
use std::num::NonZeroIsize;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, Win32WindowHandle, WindowHandle, WindowsDisplayHandle,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{
    GetUserDefaultLocaleName, GetUserPreferredUILanguages, MUI_LANGUAGE_NAME,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, ICON_BIG, ICON_SMALL, IDYES, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED,
    LoadImageW, MB_ICONERROR, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_YESNO,
    MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MessageBoxW, SM_CXICON, SM_CXSMICON, SM_CYICON,
    SM_CYSMICON, SendMessageW, WM_SETICON,
};
use windows::core::{PCWSTR, PWSTR};

#[derive(Clone, Copy)]
pub struct HwndHandle(pub usize);

impl HwndHandle {
    pub fn as_hwnd(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }
}

impl HasWindowHandle for HwndHandle {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let Some(hwnd) = NonZeroIsize::new(self.0 as isize) else {
            return Err(HandleError::Unavailable);
        };
        let handle = Win32WindowHandle::new(hwnd);
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

impl HasDisplayHandle for HwndHandle {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Windows(WindowsDisplayHandle::new()))
        })
    }
}

pub fn extract_hwnd(window: &gpui::Window) -> Option<HwndHandle> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(HwndHandle(win32.hwnd.get() as usize)),
        _ => None,
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub fn apply_window_icon(hwnd: HwndHandle) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let res_id = PCWSTR(std::ptr::without_provenance(1));

        let cx_big = GetSystemMetrics(SM_CXICON);
        let cy_big = GetSystemMetrics(SM_CYICON);
        if let Ok(big) = LoadImageW(
            Some(hinst.into()),
            res_id,
            IMAGE_ICON,
            cx_big,
            cy_big,
            LR_DEFAULTCOLOR | LR_SHARED,
        ) {
            SendMessageW(
                hwnd.as_hwnd(),
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(big.0 as isize)),
            );
        }

        let cx_sm = GetSystemMetrics(SM_CXSMICON);
        let cy_sm = GetSystemMetrics(SM_CYSMICON);
        if let Ok(small) = LoadImageW(
            Some(hinst.into()),
            res_id,
            IMAGE_ICON,
            cx_sm,
            cy_sm,
            LR_DEFAULTCOLOR | LR_SHARED,
        ) {
            SendMessageW(
                hwnd.as_hwnd(),
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(small.0 as isize)),
            );
        }
    }
}

fn run_message_box(
    parent: Option<HwndHandle>,
    title: String,
    message: String,
    flags: MESSAGEBOX_STYLE,
) -> MESSAGEBOX_RESULT {
    let title_w = to_wide_null(&title);
    let body_w = to_wide_null(&message);
    unsafe {
        MessageBoxW(
            parent.map(|h| h.as_hwnd()),
            PCWSTR(body_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            flags,
        )
    }
}

pub fn show_error_dialog_async(
    parent: Option<HwndHandle>,
    title: impl Into<String>,
    message: impl Into<String>,
) -> async_channel::Receiver<()> {
    let title = title.into();
    let message = message.into();
    let (tx, rx) = async_channel::bounded(1);
    if std::thread::Builder::new()
        .name("win32-message-box".into())
        .spawn(move || {
            run_message_box(parent, title, message, MB_OK | MB_ICONERROR);
            let _ = tx.send_blocking(());
        })
        .is_err()
    {
        return rx;
    }
    rx
}

pub fn show_warning_dialog_async(
    parent: Option<HwndHandle>,
    title: impl Into<String>,
    message: impl Into<String>,
) -> async_channel::Receiver<()> {
    let title = title.into();
    let message = message.into();
    let (tx, rx) = async_channel::bounded(1);
    if std::thread::Builder::new()
        .name("win32-message-box".into())
        .spawn(move || {
            run_message_box(parent, title, message, MB_OK | MB_ICONWARNING);
            let _ = tx.send_blocking(());
        })
        .is_err()
    {
        return rx;
    }
    rx
}

pub fn detect_system_ui_languages() -> Vec<String> {
    let mut num_languages = 0u32;
    let mut buffer_len = 0u32;
    let ok = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut num_languages,
            None,
            &mut buffer_len,
        )
        .is_ok()
    };

    if ok && buffer_len > 0 {
        let mut buf = vec![0u16; buffer_len as usize];
        let filled = unsafe {
            GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut num_languages,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut buffer_len,
            )
            .is_ok()
        };
        if filled {
            let langs: Vec<String> = buf
                .split(|&ch| ch == 0)
                .filter(|slice| !slice.is_empty())
                .map(String::from_utf16_lossy)
                .collect();
            if !langs.is_empty() {
                return langs;
            }
        }
    }

    let mut locale = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(&mut locale) };
    if len > 1 {
        let end = (len as usize).saturating_sub(1).min(locale.len());
        let tag = String::from_utf16_lossy(&locale[..end]);
        if !tag.is_empty() {
            return vec![tag];
        }
    }

    Vec::new()
}

pub fn confirm_dialog_async(
    parent: Option<HwndHandle>,
    title: impl Into<String>,
    message: impl Into<String>,
) -> async_channel::Receiver<bool> {
    let title = title.into();
    let message = message.into();
    let (tx, rx) = async_channel::bounded(1);
    if std::thread::Builder::new()
        .name("win32-message-box".into())
        .spawn(move || {
            let res = run_message_box(parent, title, message, MB_YESNO | MB_ICONQUESTION);
            let _ = tx.send_blocking(res == IDYES);
        })
        .is_err()
    {
        return rx;
    }
    rx
}

/// 出力ファイルまたは出力フォルダをバックグラウンドスレッドから Windows エクスプローラーで開く。
pub fn open_in_explorer_async(path: PathBuf) {
    let _ = std::thread::Builder::new()
        .name("win32-explorer-open".into())
        .spawn(move || {
            if path.is_dir() {
                let _ = std::process::Command::new("explorer.exe").arg(&path).spawn();
            } else if path.exists() {
                let _ = std::process::Command::new("explorer.exe")
                    .raw_arg(format!("/select,\"{}\"", path.display()))
                    .spawn();
            } else if let Some(parent) = path.parent()
                && parent.is_dir()
            {
                let _ = std::process::Command::new("explorer.exe").arg(parent).spawn();
            }
        });
}
