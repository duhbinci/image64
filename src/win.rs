use std::path::Path;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreatePen, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DeleteObject, DrawTextW, GetStockObject, HBRUSH, HDC, HFONT,
    HGDIOBJ, HPEN, NULL_BRUSH, NULL_PEN, OUT_DEFAULT_PRECIS, PS_SOLID, RoundRect,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, GetSystemMetrics, HICON, IDI_APPLICATION, IMAGE_FLAGS, IMAGE_ICON,
    LR_DEFAULTCOLOR, LoadIconW, LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
};
use windows::core::PCWSTR;

const ICON_ICO: &[u8] = include_bytes!("../assets/icon.ico");

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn copy_wide(dst: &mut [u16], s: &str) {
    let src: Vec<u16> = s.encode_utf16().collect();
    let n = src.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&src[..n]);
    dst[n] = 0;
}

/// Big icon for windows, Alt+Tab and the taskbar.
pub fn app_icon() -> HICON {
    unsafe { resource_icon(GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON)) }
        .unwrap_or_else(bundled_icon)
}

/// Small icon for the notification area, picked at the size Windows asks for.
pub fn small_icon() -> HICON {
    unsafe { resource_icon(GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) }
        .unwrap_or_else(bundled_icon)
}

/// The icon build.rs embeds as resource 1, at the closest size the .ico has.
unsafe fn resource_icon(cx: i32, cy: i32) -> Option<HICON> {
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        let handle = LoadImageW(
            Some(module.into()),
            PCWSTR(std::ptr::without_provenance(1)),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        Some(HICON(handle.0))
    }
}

fn bundled_icon() -> HICON {
    unsafe {
        if ICON_ICO.len() >= 22 {
            let size = u32::from_le_bytes(ICON_ICO[14..18].try_into().unwrap()) as usize;
            let offset = u32::from_le_bytes(ICON_ICO[18..22].try_into().unwrap()) as usize;
            if offset + size <= ICON_ICO.len() {
                if let Ok(icon) = CreateIconFromResourceEx(
                    &ICON_ICO[offset..offset + size],
                    true,
                    0x0003_0000,
                    0,
                    0,
                    IMAGE_FLAGS(0),
                ) {
                    return icon;
                }
            }
        }
        LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
    }
}

pub fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | ((g as u32) << 8) | ((b as u32) << 16))
}

pub fn fill_round_rect(hdc: HDC, rect: RECT, radius: i32, color: COLORREF) {
    unsafe {
        let brush: HBRUSH = CreateSolidBrush(color);
        let old_brush = SelectObject(hdc, HGDIOBJ(brush.0));
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
        let _ = RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius * 2,
            radius * 2,
        );
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(HGDIOBJ(brush.0));
    }
}

pub fn stroke_round_rect(hdc: HDC, rect: RECT, radius: i32, color: COLORREF) {
    unsafe {
        let pen: HPEN = CreatePen(PS_SOLID, 1, color);
        let old_pen = SelectObject(hdc, HGDIOBJ(pen.0));
        let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
        let _ = RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius * 2,
            radius * 2,
        );
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(HGDIOBJ(pen.0));
    }
}

pub fn font(size_px: i32, weight: i32, face: &str) -> HFONT {
    unsafe {
        let face = wide(face);
        CreateFontW(
            -size_px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            DEFAULT_PITCH.0 as u32,
            PCWSTR(face.as_ptr()),
        )
    }
}

pub fn text(
    hdc: HDC,
    value: &str,
    mut rect: RECT,
    font: HFONT,
    color: COLORREF,
    flags: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT,
) -> i32 {
    unsafe {
        let old_font = SelectObject(hdc, HGDIOBJ(font.0));
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color);
        let mut buf = wide(value);
        let result = DrawTextW(hdc, &mut buf, &mut rect, flags);
        SelectObject(hdc, old_font);
        result
    }
}

pub fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

pub fn contains(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub fn open_folder(path: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer.exe")
        .arg(path)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn();
}

// A small modal text prompt: a label, an edit box, OK and Cancel. Windows has no
// built-in input box, so this builds one from standard controls.

thread_local! {
    static PROMPT_DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PROMPT_RESULT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

const PROMPT_EDIT_ID: i32 = 100;

/// Shows the prompt and returns the text, or `None` if the user cancels. Pumps its own
/// messages, so call it outside the app borrow.
pub fn prompt_text(title: &str, label: &str, initial: &str) -> Option<String> {
    use windows::Win32::Graphics::Gdi::{DEFAULT_GUI_FONT, GetStockObject};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{
        BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CreateWindowExW, DestroyWindow,
        DispatchMessageW, ES_AUTOHSCROLL, GetMessageW, HMENU, IDC_ARROW, IDCANCEL, IDOK,
        IsDialogMessageW, LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SM_CXSCREEN,
        SM_CYSCREEN, SendMessageW, SetForegroundWindow, TranslateMessage, WINDOW_EX_STYLE,
        WINDOW_STYLE, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_DLGMODALFRAME,
        WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
    };
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Gdi::{COLOR_BTNFACE, HBRUSH};
    const EM_SETSEL: u32 = 0x00B1;
    use windows::core::w;

    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let class = w!("Image64Prompt");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(prompt_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut _),
            lpszClassName: class,
            ..Default::default()
        };
        // Fails harmlessly when already registered.
        RegisterClassW(&wc);

        let scale = |v: i32| v * GetDpiForSystem() as i32 / 96;
        let (w, h) = (scale(460), scale(170));
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h) / 3;

        let title_w = wide(title);
        let dialog = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_TOPMOST,
            class,
            PCWSTR(title_w.as_ptr()),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinst),
            None,
        )
        .ok()?;

        let font = GetStockObject(DEFAULT_GUI_FONT);
        let child = |class: PCWSTR, text: &str, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE, x: i32, y: i32, w: i32, h: i32, id: i32| -> HWND {
            let text = wide(text);
            let hwnd = CreateWindowExW(
                ex,
                class,
                PCWSTR(text.as_ptr()),
                WS_CHILD | WS_VISIBLE | style,
                scale(x),
                scale(y),
                scale(w),
                scale(h),
                Some(dialog),
                Some(HMENU(id as isize as *mut _)),
                Some(hinst),
                None,
            )
            .unwrap_or_default();
            SendMessageW(hwnd, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            hwnd
        };
        child(w!("STATIC"), label, WINDOW_STYLE(0), WINDOW_EX_STYLE(0), 12, 10, 420, 34, -1);
        let edit = child(
            w!("EDIT"),
            initial,
            WS_BORDER | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            WINDOW_EX_STYLE(0),
            12,
            48,
            420,
            24,
            PROMPT_EDIT_ID,
        );
        child(
            w!("BUTTON"),
            "OK",
            WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            252,
            88,
            86,
            28,
            IDOK.0,
        );
        child(
            w!("BUTTON"),
            "Cancel",
            WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            346,
            88,
            86,
            28,
            IDCANCEL.0,
        );

        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        let _ = SetForegroundWindow(dialog);
        let _ = SetFocus(Some(edit));

        PROMPT_DONE.with(|d| d.set(false));
        PROMPT_RESULT.with(|r| *r.borrow_mut() = None);
        let mut msg = MSG::default();
        while !PROMPT_DONE.with(|d| d.get()) {
            let got = GetMessageW(&mut msg, None, 0, 0);
            if got.0 == 0 {
                // WM_QUIT: hand it back to the main loop.
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if got.0 == -1 {
                break;
            }
            if IsDialogMessageW(dialog, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DestroyWindow(dialog);
        PROMPT_RESULT.with(|r| r.borrow_mut().take())
    }
}

unsafe extern "system" fn prompt_wndproc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GetDlgItem, GetWindowTextLengthW, GetWindowTextW, IDCANCEL, IDOK,
        WM_CLOSE, WM_COMMAND,
    };
    unsafe {
        match msg {
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as i32;
                if id == IDOK.0 {
                    if let Ok(edit) = GetDlgItem(Some(hwnd), PROMPT_EDIT_ID) {
                        let len = GetWindowTextLengthW(edit).max(0) as usize;
                        let mut buf = vec![0u16; len + 1];
                        let n = GetWindowTextW(edit, &mut buf).max(0) as usize;
                        let text = String::from_utf16_lossy(&buf[..n]);
                        PROMPT_RESULT.with(|r| *r.borrow_mut() = Some(text));
                    }
                    PROMPT_DONE.with(|d| d.set(true));
                } else if id == IDCANCEL.0 {
                    PROMPT_DONE.with(|d| d.set(true));
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                PROMPT_DONE.with(|d| d.set(true));
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
