use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use cpui::Waker;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::holiday::Holidays;

const TRAY_ID: u32 = 1;
const WM_TRAY: u32 = WM_APP + 1;

#[derive(Debug, Clone, Copy)]
pub enum Command {
    PrevMonth,
    Today,
    NextMonth,
    OpenSettings,
    ShowCalendar,
    ToggleLock,
    Quit,
}

/// State shared between the CPUI app and the tray thread.
pub struct Shared {
    commands: Mutex<Vec<Command>>,
    pub locked: AtomicBool,
    waker: Mutex<Option<Waker>>,
    holidays: Mutex<Option<Holidays>>,
    holiday_status: Mutex<Option<String>>,
}

impl Shared {
    pub fn new(locked: bool) -> Self {
        Self {
            commands: Mutex::new(Vec::new()),
            locked: AtomicBool::new(locked),
            waker: Mutex::new(None),
            holidays: Mutex::new(None),
            holiday_status: Mutex::new(None),
        }
    }

    pub fn set_waker(&self, waker: Waker) {
        *self.waker.lock().unwrap() = Some(waker);
    }

    pub fn wake(&self) {
        let waker = self.waker.lock().unwrap().clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub fn push(&self, command: Command) {
        self.commands.lock().unwrap().push(command);
        self.wake();
    }

    pub fn take_commands(&self) -> Vec<Command> {
        std::mem::take(&mut *self.commands.lock().unwrap())
    }

    /// Hands freshly loaded holidays to the app and repaints it.
    pub fn set_holidays(&self, holidays: Holidays, status: String) {
        *self.holidays.lock().unwrap() = Some(holidays);
        *self.holiday_status.lock().unwrap() = Some(status);
        self.wake();
    }

    /// Takes the holidays the loading thread left, if any.
    pub fn take_holidays(&self) -> Option<Holidays> {
        self.holidays.lock().unwrap().take()
    }

    pub fn set_holiday_status(&self, status: String) {
        *self.holiday_status.lock().unwrap() = Some(status);
        self.wake();
    }

    pub fn holiday_status(&self) -> Option<String> {
        self.holiday_status.lock().unwrap().clone()
    }
}

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

pub fn start(shared: Arc<Shared>) {
    let _ = SHARED.set(shared.clone());
    std::thread::Builder::new()
        .name("wcalendar-tray".into())
        .spawn(move || unsafe { run(shared) })
        .expect("could not start tray thread");
}

unsafe fn run(shared: Arc<Shared>) {
    let instance = match GetModuleHandleW(None) {
        Ok(module) => HINSTANCE(module.0),
        Err(error) => {
            eprintln!("wcalendar: GetModuleHandleW failed: {error}");
            return;
        }
    };

    let class = WNDCLASSW {
        style: WNDCLASS_STYLES(0),
        lpfnWndProc: Some(wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: HICON::default(),
        hCursor: HCURSOR::default(),
        hbrBackground: Default::default(),
        lpszMenuName: PCWSTR::null(),
        lpszClassName: w!("wcalendar_tray"),
    };
    RegisterClassW(&class);

    let hwnd = match CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("wcalendar_tray"),
        w!("wcalendar"),
        WINDOW_STYLE(0),
        0,
        0,
        0,
        0,
        Some(HWND_MESSAGE),
        None,
        Some(instance),
        None,
    ) {
        Ok(hwnd) => hwnd,
        Err(error) => {
            eprintln!("wcalendar: tray window failed: {error}");
            return;
        }
    };

    let mut icon = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    icon.hIcon = LoadIconW(Some(instance), PCWSTR(1 as *const u16))
        .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        .unwrap_or_default();
    let tip: Vec<u16> = "wcalendar 桌面日历".encode_utf16().collect();
    let count = tip.len().min(icon.szTip.len() - 1);
    icon.szTip[..count].copy_from_slice(&tip[..count]);

    if !Shell_NotifyIconW(NIM_ADD, &icon).as_bool() {
        eprintln!("wcalendar: could not add tray icon");
        return;
    }

    let mut message = MSG::default();
    while GetMessageW(&mut message, None, 0, 0).0 > 0 {
        let _ = TranslateMessage(&message);
        DispatchMessageW(&message);
    }

    let _ = Shell_NotifyIconW(windows::Win32::UI::Shell::NIM_DELETE, &icon);
    let _ = shared;
}

unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_TRAY {
        let event = (lparam.0 as u32) & 0xffff;
        let shared = SHARED.get();
        match event {
            WM_LBUTTONDBLCLK => {
                if let Some(shared) = shared {
                    shared.push(Command::OpenSettings);
                }
            }
            WM_RBUTTONUP => show_menu(hwnd),
            _ => {}
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}

unsafe fn show_menu(hwnd: HWND) {
    let Some(shared) = SHARED.get() else {
        return;
    };
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };

    let _ = AppendMenuW(menu, MF_STRING, 1, w!("上个月"));
    let _ = AppendMenuW(menu, MF_STRING, 2, w!("今天"));
    let _ = AppendMenuW(menu, MF_STRING, 3, w!("下个月"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, 4, w!("打开设置"));
    let _ = AppendMenuW(menu, MF_STRING, 5, w!("显示日历"));
    let lock_label = if shared.locked.load(Ordering::SeqCst) {
        w!("解锁日历")
    } else {
        w!("锁定日历")
    };
    let _ = AppendMenuW(menu, MF_STRING, 6, lock_label);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, 7, w!("退出"));

    let mut point = POINT::default();
    let _ = GetCursorPos(&mut point);
    let _ = SetForegroundWindow(hwnd);
    let command = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        point.x,
        point.y,
        None,
        hwnd,
        None,
    );
    let _ = DestroyMenu(menu);
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));

    match command.0 as u32 {
        1 => shared.push(Command::PrevMonth),
        2 => shared.push(Command::Today),
        3 => shared.push(Command::NextMonth),
        4 => shared.push(Command::OpenSettings),
        5 => shared.push(Command::ShowCalendar),
        6 => shared.push(Command::ToggleLock),
        7 => shared.push(Command::Quit),
        _ => {}
    }
}
