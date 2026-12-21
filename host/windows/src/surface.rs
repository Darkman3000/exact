//! Native window ownership and retained frames for a custom message loop.
use display::Frame;
use std::ptr::{null, null_mut};
use windows_sys::{
    core::PCWSTR,
    Win32::{
        Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};

pub(crate) fn error(operation: &str) -> String {
    format!("{operation}: {}", std::io::Error::last_os_error())
}

/// Own a window for a custom pump. The caller sets its DPI and apartment policy.
///
/// # Safety
/// Keep the class and caption strings valid through destruction. The procedure
/// must handle creation through destruction without unwinding. Return from
/// the pump on the same thread with no outstanding borrows from callbacks.
pub unsafe fn with_window_class(
    proc: WNDPROC,
    name: PCWSTR,
    caption: PCWSTR,
    style: WINDOW_EX_STYLE,
    size: (i32, i32),
    pump: impl FnOnce(HWND) -> Result<(), String>,
) -> Result<(), String> {
    let class = WNDCLASSW {
        hInstance: GetModuleHandleW(null()),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: name,
        lpfnWndProc: proc,
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return Err(error("RegisterClassW"));
    }
    let hwnd = CreateWindowExW(
        style,
        class.lpszClassName,
        caption,
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        size.0,
        size.1,
        null_mut(),
        null_mut(),
        class.hInstance,
        null(),
    );
    struct Window(HWND, WNDCLASSW);
    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                if IsWindow(self.0) != 0 {
                    DestroyWindow(self.0);
                }
                UnregisterClassW(self.1.lpszClassName, self.1.hInstance);
            }
        }
    }
    let _window = Window(hwnd, class);
    if hwnd.is_null() {
        return Err(error("CreateWindowExW"));
    }
    pump(hwnd)
}

/// Read the client extent in the calling thread's coordinate system.
///
/// # Safety
/// Pass the live window on its owning thread.
pub unsafe fn client_size(hwnd: HWND) -> Result<(u32, u32), String> {
    let mut rect = RECT::default();
    if GetClientRect(hwnd, &mut rect) == 0 {
        return Err(error("GetClientRect"));
    }
    Ok((rect.right as u32, rect.bottom as u32))
}

/// A complete CPU frame with the top scanline first.
pub struct Bitmap(Frame);

impl TryFrom<Frame> for Bitmap {
    type Error = String;

    fn try_from(frame: Frame) -> Result<Self, String> {
        check_pixels(&frame)?;
        Ok(Self(frame))
    }
}

pub(crate) fn check_pixels(frame: &Frame) -> Result<(), String> {
    let count = (frame.width as usize).checked_mul(frame.height as usize);
    if frame.width > i32::MAX as u32
        || frame.height > i32::MAX as u32
        || frame.pixels.is_empty()
        || count != Some(frame.pixels.len())
    {
        return Err("expected a full CPU frame".into());
    }
    Ok(())
}

/// Repaint the update region from a retained frame, if present.
///
/// # Safety
/// Call only while handling WM_PAINT on this window's owning thread.
pub unsafe fn paint_window(hwnd: HWND, bitmap: Option<&Bitmap>) {
    let mut paint = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut paint);
    if let Some(Bitmap(frame)) = bitmap {
        transfer(dc, frame, (frame.width, frame.height));
    }
    EndPaint(hwnd, &paint);
}

// The negative height selects top-down rows. Call only with a checked buffer.
pub(crate) unsafe fn transfer(dc: HDC, frame: &Frame, (w, h): (u32, u32)) -> i32 {
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = frame.width as i32;
    info.bmiHeader.biHeight = -(frame.height as i32);
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let pixels = frame.pixels.as_ptr().cast();
    if (w, h) == (frame.width, frame.height) {
        return SetDIBitsToDevice(dc, 0, 0, w, h, 0, 0, 0, h, pixels, &info, DIB_RGB_COLORS);
    }
    StretchDIBits(
        dc,
        0,
        0,
        w as i32,
        h as i32,
        0,
        0,
        frame.width as i32,
        frame.height as i32,
        pixels,
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    )
}
