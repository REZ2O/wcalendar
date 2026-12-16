#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(unsafe_op_in_unsafe_fn)]

mod app;
mod calendar;
mod desktop;
mod holiday;
mod settings;
mod tray;

use std::sync::Arc;

fn main() -> Result<(), cpui::Error> {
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
