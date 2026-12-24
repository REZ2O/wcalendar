#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(unsafe_op_in_unsafe_fn)]

mod app;
mod calendar;
mod desktop;
mod holiday;
mod lunar;
mod settings;
mod tray;

use std::sync::Arc;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MessageBoxW};
use windows::core::w;

/// Takes the per-session mutex that marks the app as running. A second launch alerts
/// that the app is already running; `false` means this process should exit.
fn acquire_single_instance() -> bool {
    unsafe {
        match CreateMutexW(None, false, w!("Local\\wcalendar.single_instance")) {
            Ok(_handle) => {
                // The handle stays open until the process exits, which releases the mutex.
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = MessageBoxW(
                        None,
                        w!("当前程序已在运行，请勿重复打开"),
                        w!("wcalendar"),
                        MB_OK | MB_ICONWARNING,
                    );
                    false
                } else {
                    true
                }
            }
            Err(error) => {
                eprintln!("wcalendar: CreateMutexW failed: {error}");
                true
            }
        }
    }
}

fn main() -> Result<(), cpui::Error> {
    if !acquire_single_instance() {
        return Ok(());
    }

    let settings_path = settings::Settings::path();
    let existed = settings_path.exists();
    let mut settings = settings::Settings::load();
    settings.autostart = settings::autostart_enabled();
    if settings.autostart {
        // Refresh the registry command in case the executable moved.
        let _ = settings::set_autostart(true);
    }
    settings.save();
    if !existed {
        eprintln!(
            "wcalendar: created default settings at {}",
            settings_path.display()
        );
    }

    let shared = Arc::new(tray::Shared::new(settings.locked));
    tray::start(shared.clone());
    holiday::start(shared.clone(), settings.holiday_url().to_owned());

    // `wcalendar --settings` opens the settings window on launch.
    if std::env::args().any(|argument| argument == "--settings") {
        shared.push(tray::Command::OpenSettings);
    }

    cpui::run(
        app::main_options(&settings),
        app::WcalApp::new(settings, shared),
    )
}
