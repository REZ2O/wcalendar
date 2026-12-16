use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Keeps the calendar out of the taskbar and Alt+Tab list.
pub fn hide_from_taskbar(hwnd: HWND) {
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let wanted = (style | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0;
        if wanted != style {
            SetWindowLongW(hwnd, GWL_EXSTYLE, wanted as i32);
        }
    }
}

/// Manual click-through handling. CPUI's own `set_click_through` goes through winit,
/// whose deferred flag update rewrites the extended style.
pub fn apply_click_through(hwnd: HWND, through: bool) {
    unsafe {
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let wanted = if through {
            ex_style | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0
        } else {
            (ex_style | WS_EX_LAYERED.0) & !WS_EX_TRANSPARENT.0 & !WS_EX_NOACTIVATE.0
        };
        if wanted != ex_style {
            SetWindowLongW(hwnd, GWL_EXSTYLE, wanted as i32);
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags);
        }
    }
}

/// Locked mode: stay just above the wallpaper and below every normal window.
///
/// `SetWindowPos` places the positioned window *below* the given `hWndInsertAfter`,
/// so passing `HWND_BOTTOM` (or Progman itself) puts the calendar under the wallpaper,
/// which makes it invisible. Insert after the window that currently sits directly
/// above Progman instead, so the calendar lands on top of the desktop but still
/// below all ordinary windows.
pub fn send_to_desktop(hwnd: HWND) {
    let Some(anchor) = desktop_anchor(hwnd) else {
        // Already directly above the desktop; nothing to do.
        return;
    };
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            Some(anchor),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

/// The window that `hwnd` must be inserted after to sit right above the desktop.
///
/// Returns `None` when the calendar is already the first window above Progman.
fn desktop_anchor(hwnd: HWND) -> Option<HWND> {
    unsafe {
        let progman = GetShellWindow();
        if progman.0.is_null() {
            return Some(HWND_TOP);
        }
        match GetWindow(progman, GW_HWNDPREV) {
            Ok(above) if !above.0.is_null() => {
                if above == hwnd {
                    None
                } else {
                    Some(above)
                }
            }
            // No window above the desktop (or the query failed): keep it visible.
            _ => Some(HWND_TOP),
        }
    }
}

/// Unlocked mode: make sure the calendar is visible again.
pub fn bring_to_front(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

/// Recovers the calendar when it was minimized by something else (`restore` undoes the
/// iconic state) and returns it to the layer that matches the current mode.
pub fn restore(hwnd: HWND, locked: bool) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
    }
    if locked {
        send_to_desktop(hwnd);
    } else {
        bring_to_front(hwnd);
    }
}

/// Windows itself minimizes every top-level window on "show desktop" (Win+D) by sending
/// `WM_SYSCOMMAND`/`SC_MINIMIZE`. A locked calendar lives on the desktop layer and has no
/// taskbar button, so being minimized would make it unreachable: ignore the request while
/// it is locked, and undo any minimize that still slips through.
static MINIMIZE_BLOCKED: AtomicBool = AtomicBool::new(false);
static RESIZE_EDGES: AtomicBool = AtomicBool::new(false);
static PREVIOUS_PROC: AtomicIsize = AtomicIsize::new(0);

/// Physical thickness of the strip along the edges that resizes the window.
const RESIZE_BORDER: i32 = 8;

/// Turns dragging the window edges to resize it on or off for `hwnd` and installs the
/// window-procedure hook.
pub fn block_minimize(hwnd: HWND, block: bool) {
    MINIMIZE_BLOCKED.store(block, Ordering::SeqCst);
    unsafe {
        let hook = minimize_hook as *const () as isize;
        let current = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if current == hook {
            return;
        }
        PREVIOUS_PROC.store(current, Ordering::SeqCst);
        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, hook);
    }
}

/// Whether the window edges resize it. Off while the calendar is locked, where every mouse
/// message belongs to the desktop below.
pub fn allow_resize(allow: bool) {
    RESIZE_EDGES.store(allow, Ordering::SeqCst);
}

/// The edge under the screen point of a `WM_NCHITTEST`, if any.
///
/// CPUI's undecorated window keeps its client area as large as the window, so Windows finds
/// no frame to resize by; the frame style itself is still set, which lets `DefWindowProcW`
/// start the sizing loop for the codes returned here.
fn edge_hit(hwnd: HWND, lparam: LPARAM) -> Option<isize> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect).ok()? };
    let x = i32::from((lparam.0 & 0xffff) as u16 as i16);
    let y = i32::from(((lparam.0 >> 16) & 0xffff) as u16 as i16);
    let (left, right) = (
        x < rect.left + RESIZE_BORDER,
        x >= rect.right - RESIZE_BORDER,
    );
    let (top, bottom) = (
        y < rect.top + RESIZE_BORDER,
        y >= rect.bottom - RESIZE_BORDER,
    );
    let hit = match (left, right, top, bottom) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        (_, _, _, true) => HTBOTTOM,
        _ => return None,
    };
    Some(hit as isize)
}

unsafe extern "system" fn minimize_hook(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCHITTEST && RESIZE_EDGES.load(Ordering::Relaxed) {
        if let Some(hit) = edge_hit(hwnd, lparam) {
            return LRESULT(hit);
        }
    }

    if MINIMIZE_BLOCKED.load(Ordering::Relaxed) {
        if message == WM_SYSCOMMAND && (wparam.0 & 0xfff0) == SC_MINIMIZE as usize {
            return LRESULT(0);
        }
        if message == WM_SIZE && wparam.0 == SIZE_MINIMIZED as usize {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            send_to_desktop(hwnd);
            return LRESULT(0);
        }
    }

    let previous = PREVIOUS_PROC.load(Ordering::Relaxed);
    if previous == 0 {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let previous: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
        std::mem::transmute(previous);
    CallWindowProcW(Some(previous), hwnd, message, wparam, lparam)
}

static WATCHED_HWND: AtomicIsize = AtomicIsize::new(0);
static WATCHED: AtomicBool = AtomicBool::new(false);

/// Keeps the locked calendar directly above the desktop.
///
/// "Show desktop" (Win+D, the taskbar button) raises Progman above every window instead of
/// only minimizing them, which covers the locked calendar even though it refuses to minimize.
/// A light poll puts the calendar back above the desktop as soon as that happens.
pub fn start_desktop_watchdog(hwnd: HWND) {
    WATCHED_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
    if WATCHED.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("wcalendar-desktop".into())
        .spawn(|| {
            loop {
                std::thread::sleep(std::time::Duration::from_millis(400));
                unsafe {
                    let raw = WATCHED_HWND.load(Ordering::Relaxed);
                    if raw == 0 || !MINIMIZE_BLOCKED.load(Ordering::Relaxed) {
                        continue;
                    }
                    let hwnd = HWND(raw as *mut c_void);
                    if !IsWindow(Some(hwnd)).as_bool() {
                        continue;
                    }
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                    // A no-op when the calendar already sits directly above the desktop.
                    send_to_desktop(hwnd);
                }
            }
        });
    if spawned.is_err() {
        WATCHED.store(false, Ordering::SeqCst);
    }
}

/// Paints the native title bar of a decorated window to match the warm theme.
pub fn style_native_caption(hwnd: HWND, background: u32, foreground: u32, border: u32) {
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
    };

    fn colorref(rgb: u32) -> u32 {
        ((rgb & 0xff) << 16) | (rgb & 0x00ff00) | ((rgb >> 16) & 0xff)
    }

    let dark = 0i32;
    let background = colorref(background);
    let foreground = colorref(foreground);
    let border = colorref(border);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            &background as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TEXT_COLOR,
            &foreground as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }
}
