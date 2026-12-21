//! The window thread owns the STA and posts input, including during native
//! move and resize loops. It neither calls the engine nor borrows its state.
use crate::{Animation, Display, Frame, Held, Input, Message, Program, Quad, Targets, TextLayer};
use exact_plan::Plan;
use std::{
    ptr::{null, null_mut},
    sync::mpsc::{self, RecvTimeoutError, TrySendError},
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Ole::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
};

const STOPPED: u32 = WM_APP + 1;
const INITIAL: (i32, i32) = (640, 480);

fn error(operation: &str) -> String {
    format!("{operation}: {}", std::io::Error::last_os_error())
}

#[cfg(feature = "warp")]
mod composition;
#[cfg(feature = "quads")]
mod quads;
#[cfg(feature = "warp")]
mod retained;

#[cfg(feature = "warp")]
mod alarm;
#[cfg(feature = "warp")]
use alarm::{channel, Receiver, Sender};
#[cfg(not(feature = "warp"))]
use mpsc::{sync_channel as channel, Receiver, SyncSender as Sender};

struct App {
    program: Program,
    animation: Option<Animation>,
}

pub fn run(plan: Plan) -> Result<(), String> {
    run_program(Program::admit(plan, "/")?)
}

pub fn run_program(program: Program) -> Result<(), String> {
    #[cfg(feature = "directwrite")]
    let program = program.with_directwrite();
    launch(App {
        program,
        animation: None,
    })
}

#[cfg(feature = "quads")]
pub fn run_animated(plan: Plan, animation: Animation) -> Result<(), String> {
    launch(App {
        program: Program::admit(plan, "/")?,
        animation: Some(animation),
    })
}

fn launch(app: App) -> Result<(), String> {
    let style = if cfg!(feature = "warp") {
        WS_EX_NOREDIRECTIONBITMAP
    } else {
        0
    };
    unsafe { window(Some(procedure), style, |hwnd| pump(hwnd, app)) }
}

/// Run one window on an OLE STA.
///
/// # Safety
/// Supply a window procedure that handles callbacks from creation through
/// destruction, including messages before the pump starts. It must never
/// unwind across the Win32 boundary.
pub unsafe fn with_window(
    proc: WNDPROC,
    pump: impl FnOnce(HWND) -> Result<(), String>,
) -> Result<(), String> {
    window(proc, 0, pump)
}

unsafe fn window(
    proc: WNDPROC,
    style: WINDOW_EX_STYLE,
    pump: impl FnOnce(HWND) -> Result<(), String>,
) -> Result<(), String> {
    let result = OleInitialize(null());
    if result < 0 {
        return Err(format!("OleInitialize failed ({result:#x})"));
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { OleUninitialize() }
        }
    }
    let _apartment = Apartment;
    if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null() {
        return Err(error("SetThreadDpiAwarenessContext"));
    }
    let sized = |hwnd| initial_size(hwnd).and_then(|()| pump(hwnd));
    with_window_class(proc, w!("ExactWindow"), w!("Exact"), style, INITIAL, sized)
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

struct Port {
    hwnd: HWND,
    targets: Targets,
    tx: Sender<Message>,
}

impl Drop for Port {
    fn drop(&mut self) {
        unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
    }
}

unsafe fn initial_size(hwnd: HWND) -> Result<(), String> {
    let dpi = GetDpiForWindow(hwnd);
    if dpi == 0 {
        return Err("GetDpiForWindow returned no DPI".into());
    }
    let physical = |n| (n * dpi as i32 + 48) / USER_DEFAULT_SCREEN_DPI as i32;
    let mut rect = RECT {
        right: physical(INITIAL.0),
        bottom: physical(INITIAL.1),
        ..Default::default()
    };
    if AdjustWindowRectExForDpi(&mut rect, WS_OVERLAPPEDWINDOW, 0, 0, dpi) == 0 {
        return Err(error("AdjustWindowRectExForDpi"));
    }
    position(hwnd, rect, SWP_NOMOVE)
}

unsafe fn position(hwnd: HWND, r: RECT, flags: SET_WINDOW_POS_FLAGS) -> Result<(), String> {
    let size = (r.right - r.left, r.bottom - r.top);
    let flags = flags | SWP_NOZORDER | SWP_NOACTIVATE;
    if SetWindowPos(hwnd, null_mut(), r.left, r.top, size.0, size.1, flags) == 0 {
        return Err(error("SetWindowPos"));
    }
    Ok(())
}

unsafe fn pump(hwnd: HWND, app: App) -> Result<(), String> {
    let dpi = GetDpiForWindow(hwnd);
    let size = client_size(hwnd)?;
    let handle = hwnd as usize;
    let targets = Targets::default();
    let (tx, rx) = channel(256);
    let port = Box::new(Port {
        hwnd,
        targets: targets.clone(),
        tx,
    });
    SetLastError(0);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*port as *const Port as isize);
    if GetLastError() != 0 {
        return Err(error("SetWindowLongPtrW"));
    }
    ShowWindow(hwnd, SW_SHOWNORMAL);
    let worker = thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let result =
                std::panic::catch_unwind(move || engine(handle, app, size, dpi, targets, rx));
            PostMessageW(handle as HWND, STOPPED, 0, 0);
            result.map_err(|_| "engine panicked".to_string())?
        })
        .map_err(|e| format!("engine thread: {e}"))?;
    let mut msg = MSG::default();
    let status = loop {
        match GetMessageW(&mut msg, null_mut(), 0, 0) {
            -1 => break Err(error("GetMessageW")),
            0 if msg.wParam == 0 => break Ok(()),
            0 if msg.wParam == 2 => break Err("Windows input queue exceeded 256 messages".into()),
            0 => break Err("window procedure failed".into()),
            _ => {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    };
    drop(port);
    worker.join().map_err(|_| "worker failed")??;
    status
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(|| handle(hwnd, message, wparam, lparam)).unwrap_or_else(|_| {
        PostQuitMessage(1);
        0
    })
}

unsafe fn handle(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let sender = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Port;
    if sender.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let tx = (*sender).tx.clone();
    let targets = (*sender).targets.clone();
    let post = |input| {
        // Losing an up or cancel can leave a different control armed.
        if let Err(TrySendError::Full(_)) = tx.try_send(targets.capture(input)) {
            PostQuitMessage(2);
        }
    };
    let x = lparam as i16 as i32;
    let y = (lparam >> 16) as i16 as i32;
    match message {
        WM_CLOSE => post(Input::Close),
        WM_QUERYENDSESSION => return 1,
        WM_ENDSESSION if wparam != 0 => post(Input::Close),
        STOPPED => PostQuitMessage(0),
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        WM_PAINT => {
            paint_window(hwnd, None);
            // DirectComposition retains the visual across exposure.
            #[cfg(not(feature = "warp"))]
            post(Input::Expose);
        }
        WM_SIZE if wparam == SIZE_MINIMIZED as usize => post(Input::Size(0, 0)),
        WM_SIZE | WM_DPICHANGED => {
            if message == WM_DPICHANGED && position(hwnd, *(lparam as *const RECT), 0).is_err() {
                PostQuitMessage(1);
                return 0;
            }
            // A DPI change need not resize the client. A nested WM_SIZE
            // may report the same extent and DPI, which dispatch ignores.
            match client_size(hwnd) {
                Ok(size) => post(Input::Resize(size, GetDpiForWindow(hwnd))),
                Err(_) => PostQuitMessage(1),
            }
        }
        WM_LBUTTONDOWN => {
            post(Input::Down(x, y));
            SetCapture(hwnd);
        }
        WM_LBUTTONUP => {
            post(Input::Up(x, y));
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
        }
        WM_CAPTURECHANGED | WM_KILLFOCUS | WM_CANCELMODE => {
            post(Input::Cancel);
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        WM_MOUSEWHEEL => {
            let mut point = POINT { x, y };
            if ScreenToClient(hwnd, &mut point) != 0 {
                let delta = (wparam >> 16) as i16 as f32;
                post(Input::Wheel(
                    point.x,
                    point.y,
                    -delta * 48.0 / WHEEL_DELTA as f32,
                ));
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let held = Held {
                shift: GetKeyState(VK_SHIFT as i32) < 0,
                control: GetKeyState(VK_CONTROL as i32) < 0,
                alt: GetKeyState(VK_MENU as i32) < 0,
                meta: GetKeyState(VK_LWIN as i32) < 0 || GetKeyState(VK_RWIN as i32) < 0,
            };
            let name = match wparam as u16 {
                VK_LEFT if held.alt => "BrowserBack",
                _ if message == WM_SYSKEYDOWN => {
                    return DefWindowProcW(hwnd, message, wparam, lparam)
                }
                VK_LEFT => "ArrowLeft",
                VK_RIGHT => "ArrowRight",
                VK_UP => "ArrowUp",
                VK_DOWN => "ArrowDown",
                VK_TAB => "Tab",
                VK_RETURN => "Enter",
                VK_ESCAPE => "Escape",
                VK_SPACE => " ",
                VK_HOME => "Home",
                VK_END => "End",
                VK_NEXT => "PageDown",
                VK_PRIOR => "PageUp",
                VK_BROWSER_BACK => "BrowserBack",
                _ => return DefWindowProcW(hwnd, message, wparam, lparam),
            };
            post(Input::Stroke(name, held, lparam & (1 << 30) != 0));
        }
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    0
}

fn engine(
    handle: usize,
    mut app: App,
    size: (u32, u32),
    dpi: u32,
    targets: Targets,
    rx: Receiver<Message>,
) -> Result<(), String> {
    let mut display = Display::start(&app.program, size, dpi, targets.clone(), || {})?;
    #[cfg(feature = "quads")]
    if app.animation.is_none() {
        app.animation = Animation::from_contract(&mut display.host);
    }
    let start = Instant::now();
    let now = move || start.elapsed().as_secs_f64() * 1000.0;
    display.host.lend_clock(Box::new(now))?;

    #[cfg(feature = "warp")]
    let premultiplied = cfg!(feature = "quads")
        && retained::input_driven(&mut display.host, app.animation.as_ref());

    // One frame in flight. Only the engine thread waits for the result.
    let (frames, incoming) = mpsc::sync_channel::<(Frame, Vec<Quad>, (u32, u32), TextLayer)>(0);
    let (results, done) = mpsc::sync_channel(0);
    thread::scope(|scope| {
        scope.spawn(move || {
            let aware =
                unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            if aware.is_null() {
                let failure = error("SetThreadDpiAwarenessContext");
                if incoming.recv().is_ok() {
                    let _ = results.send(Err(failure));
                }
                return;
            }
            #[cfg(feature = "warp")]
            let mut present = composition::presenter(handle, premultiplied);
            #[cfg(not(feature = "warp"))]
            let present = |frame: &Frame, _: &[Quad], pixels, _: &TextLayer| {
                blit(handle as HWND, frame, pixels)
            };
            for (frame, batch, pixels, text) in incoming {
                if results
                    .send(present(&frame, &batch, pixels, &text).map(|_| (frame, batch)))
                    .is_err()
                {
                    break;
                }
            }
        });
        let show = move |frame: Frame, batch: Vec<Quad>, pixels, text| {
            frames
                .send((frame, batch, pixels, text))
                .map_err(|_| "presenter stopped")?;
            done.recv().map_err(|_| "presenter stopped")?
        };
        let mut input = targets.capture(Input::Tick);
        let mut pending = None;
        let mut minimized = false;
        loop {
            match input.input {
                Input::Size(w, h) | Input::Resize((w, h), _) => minimized = w == 0 || h == 0,
                _ => (),
            }
            if app.animation.is_none() {
                input = display.sample(input, &mut pending, || rx.try_recv().ok())?;
            }
            let running = if cfg!(feature = "quads") {
                let animation = app.animation.as_mut().map(|a| (a, start.elapsed()));
                display.composed_text(input, animation, &show)?
            } else {
                display.deliver(input, |frame, pixels| {
                    show(frame, Vec::new(), pixels, TextLayer::default()).map(|(f, _)| f)
                })?
            };
            if !running {
                break;
            }
            let clock = start.elapsed();
            let deadline = display
                .host
                .deadline()
                .map(|at| Duration::from_secs_f64(at / 1000.0));
            let sample = app
                .animation
                .as_ref()
                .filter(|_| !minimized)
                .and_then(Animation::deadline);
            input = if let Some(event) = pending.take() {
                event
            } else {
                match deadline.into_iter().chain(sample).min() {
                    Some(at) => {
                        let wait = at.saturating_sub(clock);
                        match rx.recv_timeout(wait) {
                            Ok(event) => event,
                            Err(RecvTimeoutError::Timeout) => targets.capture(Input::Tick),
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    None => match rx.recv() {
                        Ok(event) => event,
                        Err(_) => break,
                    },
                }
            };
            // Neither a continuous input stream nor a timer faster than
            // the display should starve the other.
            display.host.wake(now())?;
        }
        Ok(())
    })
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

fn check_pixels(frame: &Frame) -> Result<(), String> {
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
unsafe fn transfer(dc: HDC, frame: &Frame, (w, h): (u32, u32)) -> i32 {
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = frame.width as i32;
    info.bmiHeader.biHeight = -(frame.height as i32);
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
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
        frame.pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    )
}

#[cfg(not(feature = "warp"))]
fn blit(hwnd: HWND, frame: &Frame, pixels: (u32, u32)) -> Result<(), String> {
    check_pixels(frame)?;
    unsafe {
        let dc = GetDC(hwnd);
        if dc.is_null() {
            return Err(error("GetDC"));
        }
        let mode = SetStretchBltMode(dc, COLORONCOLOR);
        let rows = transfer(dc, frame, pixels);
        ReleaseDC(hwnd, dc);
        if mode == 0 || (rows <= 0 && IsIconic(hwnd) == 0) {
            return Err("could not display the window frame".into());
        }
    }
    Ok(())
}
