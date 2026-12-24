use std::ffi::c_void;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use cpui::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use cpui::{
    App, AppControl, Color, Date, FontKind, FontSet, FontSpec, FontStack, FontWeight, IconName,
    Locale, Options, Style, Theme, Ui, Window,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CXSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

use crate::calendar::{self, Look, Palette};
use crate::desktop;
use crate::holiday::{self, Holidays};
use crate::settings::{self, Settings};
use crate::tray::{Command, Shared};

const TITLE_HEIGHT: f32 = 38.0;
/// Transparent room around the panel that the window edges are dragged on to resize.
const GRIP: f32 = 6.0;
const PANEL_PAD: f32 = 12.0;
const SECTION_GAP: f32 = 6.0;
/// Room the window takes above and below the calendar panel.
const CHROME_HEIGHT: f32 = 2.0 * GRIP + TITLE_HEIGHT + SECTION_GAP + 2.0 * PANEL_PAD + 2.0;

fn warm_theme() -> Theme {
    Theme {
        background: Color::hex(0xfaf6ec),
        foreground: Color::hex(0x3f3730),
        surface: Color::hex(0xffffff),
        muted: Color::hex(0xf3ecdb),
        muted_foreground: Color::hex(0x9b8f7c),
        border: Color::hex(0xe9e0cd),
        border_strong: Color::hex(0xd8cbaf),
        accent: Color::hex(0xc98a4b),
        accent_hover: Color::hex(0xb97a3c),
        accent_active: Color::hex(0xa66a30),
        accent_foreground: Color::hex(0xffffff),
        secondary: Color::hex(0xf1e8d5),
        secondary_foreground: Color::hex(0x3f3730),
        ring: Color::hex(0xc98a4b).alpha(0.28),
        radius_sm: 8.0,
        radius: 12.0,
        radius_lg: 18.0,
        ..Theme::light()
    }
}

/// The shortest window height that still holds the calendar at this font size.
fn min_height(font_size: f32) -> f32 {
    CHROME_HEIGHT + calendar::min_height(font_size)
}

/// The calendar's font set, with the kind that draws in the chosen family.
fn calendar_fonts(family: Option<&str>) -> (FontSet, FontKind) {
    match family {
        Some(family) => {
            let mut fonts = FontSet::default();
            let kind = fonts.add(FontStack::proportional(vec![FontSpec::Name(family.to_owned())]));
            (fonts, kind)
        }
        None => (FontSet::default(), FontKind::Ui),
    }
}

/// The families installed on the system, with an empty entry for the interface font.
fn font_choices() -> &'static [(String, String)] {
    static CHOICES: OnceLock<Vec<(String, String)>> = OnceLock::new();
    CHOICES.get_or_init(|| {
        let mut choices = vec![(String::new(), "系统默认".to_owned())];
        for family in cpui_render::installed_fonts() {
            choices.push((family.name.clone(), family.name.clone()));
        }
        choices
    })
}

fn weight_name(weight: u16) -> &'static str {
    match weight {
        300 => "细体",
        500 => "中等",
        600 => "半粗",
        700 => "粗体",
        _ => "常规",
    }
}

fn size_choices() -> &'static [(f32, String)] {
    static CHOICES: OnceLock<Vec<(f32, String)>> = OnceLock::new();
    CHOICES.get_or_init(|| {
        settings::FONT_SIZES
            .iter()
            .map(|size| (*size, format!("{size:.0}")))
            .collect()
    })
}

fn weight_choices() -> &'static [(u16, String)] {
    static CHOICES: OnceLock<Vec<(u16, String)>> = OnceLock::new();
    CHOICES.get_or_init(|| {
        settings::FONT_WEIGHTS
            .iter()
            .map(|weight| (*weight, weight_name(*weight).to_owned()))
            .collect()
    })
}

pub fn main_options(settings: &Settings) -> Options {
    let screen_width = unsafe { GetSystemMetrics(SM_CXSCREEN) } as f32;
    let virtual_x = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) } as f32;
    let virtual_y = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) } as f32;
    let virtual_width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) } as f32;
    let virtual_height = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) } as f32;

    let width = settings.width();
    let shortest = min_height(settings.font_size);
    let height = settings.height().max(shortest);
    let default = ((screen_width - width - 48.0).max(0.0), 64.0);
    let saved = match (settings.window_x, settings.window_y) {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Some((x, y)),
        _ => None,
    };
    let visible = saved.is_some_and(|(x, y)| {
        x + width > virtual_x + 32.0
            && x < virtual_x + virtual_width - 32.0
            && y + 80.0 > virtual_y
            && y < virtual_y + virtual_height - 32.0
    });
    let (x, y) = if visible { saved.unwrap() } else { default };
    let (fonts, _) = calendar_fonts(settings.family());

    Options::new("wcalendar")
        .size(width, height)
        .min_size(settings::MIN_WIDTH, shortest)
        .position(x, y)
        .transparent(true)
        .decorations(false)
        .skip_taskbar(true)
        .resizable(true)
        .focused(false)
        .locale(Locale::zh_cn())
        .fonts(fonts)
        .theme(warm_theme())
}

fn settings_window() -> Window {
    Window::named("settings")
}

/// Opens a URL with the default handler (browser).
fn open_url(url: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    let url: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(url.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

fn settings_options() -> Options {
    let options = Options::new("日历设置")
        .size(470, 780)
        .resizable(false)
        .centered()
        .locale(Locale::zh_cn())
        .theme(warm_theme());
    match cpui::Bitmap::from_png(include_bytes!("../assets/icon.png")) {
        Ok(icon) => options.icon(icon),
        Err(_) => options,
    }
}

pub struct WcalApp {
    settings: Settings,
    shared: Arc<Shared>,
    locked: bool,
    base_color: Color,
    saturday: Color,
    sunday: Color,
    today_color: Color,
    /// Kind of the calendar font, registered in the main window's font set.
    font_kind: FontKind,
    /// Holidays and festivals read from the cached calendar.
    holidays: Option<Holidays>,
    view_year: i32,
    view_month: u8,
    last_position: Option<(f32, f32)>,
    last_size: Option<(f32, f32)>,
    position_saved_at: Instant,
    applied_locked: bool,
    last_desktop_push: Instant,
    autostart_error: Option<String>,
    main_hwnd: isize,
    settings_caption_hwnd: isize,
}

impl WcalApp {
    pub fn new(settings: Settings, shared: Arc<Shared>) -> Self {
        let now = Date::today();
        let locked = settings.locked;
        let last_size = Some((settings.width(), settings.height()));
        let (_, font_kind) = calendar_fonts(settings.family());
        // Reading the installed fonts is slow, so it starts now and is cached for the settings.
        std::thread::spawn(font_choices);
        Self {
            base_color: settings.base(),
            saturday: settings.saturday(),
            sunday: settings.sunday(),
            today_color: settings.today(),
            font_kind,
            holidays: None,
            view_year: now.year(),
            view_month: now.month(),
            settings,
            shared,
            locked,
            last_position: None,
            last_size,
            position_saved_at: Instant::now(),
            applied_locked: false,
            last_desktop_push: Instant::now(),
            autostart_error: None,
            main_hwnd: 0,
            settings_caption_hwnd: 0,
        }
    }

    fn palette(&self) -> Palette {
        Palette {
            text: self.base_color,
            saturday: self.saturday,
            sunday: self.sunday,
            weekend_separate: self.settings.weekend_separate,
            today: self.today_color,
        }
    }

    fn ui_main(&mut self, ui: &mut Ui<'_>) {
        self.sync_window_mode(ui);
        self.track_geometry(ui);
        let palette = self.palette();
        let look = Look {
            font: self.font_kind,
            size: self.settings.font_size,
            weight: self.settings.weight(),
        };
        let week_starts_sunday = self.settings.week_starts_sunday;
        let border = self.base_color.alpha(0.85);
        // Nearly invisible, but it keeps the whole window, edges included, hit by the mouse:
        // fully transparent pixels of a layered window let it pass through, and the edges are
        // what the window is resized by. Locked, the calendar belongs to the desktop instead.
        let grip_fill = Color::hex(0x000000).alpha(if self.locked { 0.0 } else { 0.02 });

        // The same frames in both modes, so locking only hides the title bar and the border:
        // the calendar keeps its place and its size.
        ui.column()
            .w_fill()
            .h_fill()
            .p(GRIP)
            .bg(grip_fill)
            .children(|ui| {
                if self.locked {
                    // Stands in for the title bar that is not drawn while locked.
                    ui.container(Style::default().w_fill().h(TITLE_HEIGHT))
                        .children(|_| {});
                } else {
                    self.title_bar(ui);
                }
                let panel = ui.column().w_fill().h_fill().mt(SECTION_GAP);
                let panel = if self.locked {
                    panel
                } else {
                    panel.border(1.0, border).rounded(10)
                };
                panel.p(PANEL_PAD).children(|ui| {
                    calendar::draw(
                        ui,
                        &mut self.view_year,
                        &mut self.view_month,
                        week_starts_sunday,
                        &palette,
                        &look,
                        self.holidays.as_ref(),
                        CHROME_HEIGHT,
                    );
                });
            });
    }

    fn sync_window_mode(&mut self, ui: &mut Ui<'_>) {
        let hwnd = ui.window_handle().ok().and_then(|handle| match handle.as_raw() {
            RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
            _ => None,
        });
        let Some(raw) = hwnd else {
            return;
        };
        self.main_hwnd = raw;
        self.apply_window_mode();
    }

    /// Applies click-through, taskbar hiding and z-order for the current lock state.
    ///
    /// Called both from the main window frame and right after a lock toggle, so the
    /// change never depends on the calendar window being repainted.
    fn apply_window_mode(&mut self) {
        if self.main_hwnd == 0 {
            return;
        }
        let hwnd = windows::Win32::Foundation::HWND(self.main_hwnd as *mut c_void);

        desktop::apply_click_through(hwnd, self.locked);
        desktop::hide_from_taskbar(hwnd);
        desktop::block_minimize(hwnd, self.locked);
        desktop::allow_resize(!self.locked);
        desktop::start_desktop_watchdog(hwnd);

        if self.locked != self.applied_locked {
            self.applied_locked = self.locked;
            if self.locked {
                desktop::send_to_desktop(hwnd);
                self.last_desktop_push = Instant::now();
            } else {
                desktop::bring_to_front(hwnd);
            }
        } else if self.locked && self.last_desktop_push.elapsed() > Duration::from_secs(2) {
            // Keep the locked calendar on the desktop layer after other windows move around.
            desktop::send_to_desktop(hwnd);
            self.last_desktop_push = Instant::now();
        }
    }

    fn track_geometry(&mut self, ui: &mut Ui<'_>) {
        if self.locked {
            return;
        }
        let Some(position) = ui.window_position() else {
            return;
        };
        let (width, height) = ui.window_size();
        let moved = self
            .last_position
            .map(|(x, y)| (x - position.0).abs() > 0.5 || (y - position.1).abs() > 0.5)
            .unwrap_or(true);
        let resized = self
            .last_size
            .map(|(w, h)| (w - width).abs() > 0.5 || (h - height).abs() > 0.5)
            .unwrap_or(true);
        self.last_position = Some(position);
        if width >= settings::MIN_WIDTH && height >= 200.0 {
            self.last_size = Some((width, height));
        }
        if moved {
            self.settings.window_x = Some(position.0);
            self.settings.window_y = Some(position.1);
        }
        if resized {
            self.settings.window_width = Some(width);
            self.settings.window_height = Some(height);
        }
        if (moved || resized) && self.position_saved_at.elapsed() > Duration::from_secs(1) {
            self.settings.save();
            self.position_saved_at = Instant::now();
        }
    }

    fn title_bar(&mut self, ui: &mut Ui<'_>) {
        let locked = self.locked;
        let mut toggle_lock = false;
        let mut open_settings = false;

        ui.row()
            .w_fill()
            .h(TITLE_HEIGHT)
            .rounded(8)
            .bg(Color::hex(0xFAF6EC))
            .px(10)
            .gap(6)
            .items_center()
            .drag_window()
            .children(|ui| {
                ui.text("wcalendar").font_weight(FontWeight::MEDIUM);
                ui.spacer();
                toggle_lock = ui
                    .button(if locked { "解锁" } else { "锁定" })
                    .icon(if locked { IconName::Unlock } else { IconName::Lock })
                    .icon_only()
                    .ghost()
                    .tooltip(if locked { "解锁日历" } else { "锁定到桌面" })
                    .clicked();
                open_settings = ui
                    .button("设置")
                    .icon(IconName::Gear)
                    .icon_only()
                    .ghost()
                    .tooltip("打开设置")
                    .clicked();
            });

        if toggle_lock {
            self.set_locked(!self.locked);
            ui.waker().wake();
        }
        if open_settings {
            ui.open_window(settings_window(), settings_options());
        }
    }

    fn ui_settings(&mut self, ui: &mut Ui<'_>) {
        if let Ok(handle) = ui.window_handle() {
            if let RawWindowHandle::Win32(win32) = handle.as_raw() {
                let raw = win32.hwnd.get();
                if self.settings_caption_hwnd != raw {
                    self.settings_caption_hwnd = raw;
                    desktop::style_native_caption(
                        windows::Win32::Foundation::HWND(raw as *mut c_void),
                        0xFAF6EC,
                        0x3F3730,
                        0xE9E0CD,
                    );
                }
            }
        }

        let mut changed = false;
        let mut autostart_request: Option<bool> = None;

        ui.column().w_fill().p(20).gap(12).children(|ui| {
            ui.heading("日历外观");
            ui.row().gap(12).items_center().children(|ui| {
                ui.text("日期文字颜色");
                changed |= ui.color_picker(&mut self.base_color).changed();
            });
            ui.row().gap(12).items_center().children(|ui| {
                ui.text("当日日期颜色");
                changed |= ui.color_picker(&mut self.today_color).changed();
            });
            changed |= ui
                .checkbox(&mut self.settings.weekend_separate, "周末单独配色")
                .changed();
            if self.settings.weekend_separate {
                ui.row().gap(12).items_center().children(|ui| {
                    ui.text("周六");
                    changed |= ui.color_picker(&mut self.saturday).changed();
                    ui.text("周日");
                    changed |= ui.color_picker(&mut self.sunday).changed();
                });
            }

            ui.separator();
            ui.heading("日历字体");
            ui.text("字体变更在下次启动时生效").muted().text_sm();
            ui.row().gap(12).items_center().children(|ui| {
                ui.text("字体");
                let mut family = self.settings.family().unwrap_or_default().to_owned();
                if ui.select(&mut family, font_choices()).w(240).changed() {
                    self.settings.font_family = (!family.is_empty()).then_some(family);
                    changed = true;
                }
            });
            ui.row().gap(12).items_center().children(|ui| {
                ui.text("字号");
                let mut size = self.settings.font_size;
                if ui.select(&mut size, size_choices()).changed() {
                    self.settings.font_size = size;
                    changed = true;
                }
                ui.text("字重");
                let mut weight = self.settings.font_weight;
                if ui.select(&mut weight, weight_choices()).changed() {
                    self.settings.font_weight = weight;
                    changed = true;
                }
            });

            ui.separator();
            ui.heading("节假日");
            ui.text("下载地址").muted().text_sm();
            let mut refresh = false;
            ui.row().gap(8).items_center().children(|ui| {
                let mut url = self.settings.holiday_url.clone();
                if ui
                    .text_input(&mut url)
                    .placeholder(holiday::DEFAULT_URL)
                    .w(300)
                    .changed()
                {
                    self.settings.holiday_url = url;
                    changed = true;
                }
                refresh = ui.button("刷新节假日").clicked();
            });
            let status = self.shared.holiday_status().unwrap_or_else(|| {
                format!("已缓存 {}", holiday::path().display())
            });
            ui.text(status).muted().text_sm();
            if refresh {
                holiday::refresh(self.shared.clone(), self.settings.holiday_url().to_owned());
            }

            ui.separator();
            ui.heading("行为");
            ui.text("每周首列").muted().text_sm();
            ui.row().gap(18).children(|ui| {
                changed |= ui
                    .radio(&mut self.settings.week_starts_sunday, false, "周一")
                    .changed();
                changed |= ui
                    .radio(&mut self.settings.week_starts_sunday, true, "周日")
                    .changed();
            });
            changed |= ui
                .switch(&mut self.locked, "锁定到桌面（鼠标穿透）")
                .changed();

            let mut autostart = self.settings.autostart;
            if ui.switch(&mut autostart, "开机自启动").changed() {
                autostart_request = Some(autostart);
            }

            if let Some(error) = &self.autostart_error {
                let danger = ui.theme().danger;
                ui.text(error).text_color(danger).text_sm();
            }

            ui.text("锁定后日历嵌入桌面图标之下，鼠标点击会穿透到桌面；可从本窗口或托盘解锁。")
                .muted()
                .text_sm();

            ui.column().w_fill().gap(2).items_center().children(|ui| {
                ui.row().gap(4).items_center().children(|ui| {
                    ui.text("create by").muted().text_sm();
                    if ui.button("@REZ2O").link().small().clicked() {
                        open_url("https://github.com/REZ2O/wcalendar");
                    }
                });
                ui.text(format!("v{}", env!("CARGO_PKG_VERSION")))
                    .muted()
                    .text_sm();
            });
        });

        if changed {
            self.settings.base_color = settings::color_to_hex(self.base_color);
            self.settings.today_color = settings::color_to_hex(self.today_color);
            self.settings.saturday_color = settings::color_to_hex(self.saturday);
            self.settings.sunday_color = settings::color_to_hex(self.sunday);
            self.settings.locked = self.locked;
            self.shared.locked.store(self.locked, Ordering::SeqCst);
            self.settings.save();
            // Let the calendar window redraw with the new colors / mode.
            ui.waker().wake();
        }

        if let Some(enabled) = autostart_request {
            match settings::set_autostart(enabled) {
                Ok(()) => {
                    self.settings.autostart = enabled;
                    self.autostart_error = None;
                    self.settings.save();
                }
                Err(error) => {
                    self.settings.autostart = !enabled;
                    self.autostart_error = Some(format!("自启动设置失败：{error}"));
                    ui.waker().wake();
                }
            }
        }
    }

    fn set_locked(&mut self, locked: bool) {
        if self.locked == locked {
            return;
        }
        self.locked = locked;
        self.settings.locked = locked;
        self.shared.locked.store(locked, Ordering::SeqCst);
        self.settings.save();
        // Apply immediately so the change does not depend on the calendar repainting.
        self.apply_window_mode();
    }
}

impl App for WcalApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.window() == settings_window() {
            self.ui_settings(ui);
        } else {
            self.ui_main(ui);
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.shared.set_waker(app.waker());
        if let Some(holidays) = self.shared.take_holidays() {
            self.holidays = Some(holidays);
        }

        for command in self.shared.take_commands() {
            match command {
                Command::PrevMonth => {
                    let (year, month) = calendar::shift_month(self.view_year, self.view_month, -1);
                    self.view_year = year;
                    self.view_month = month;
                }
                Command::Today => {
                    let today = Date::today();
                    self.view_year = today.year();
                    self.view_month = today.month();
                }
                Command::NextMonth => {
                    let (year, month) = calendar::shift_month(self.view_year, self.view_month, 1);
                    self.view_year = year;
                    self.view_month = month;
                }
                Command::OpenSettings => {
                    app.open_window(settings_window(), settings_options());
                }
                Command::ShowCalendar => {
                    app.show_window(Window::MAIN);
                    app.focus_window(Window::MAIN);
                    if self.main_hwnd != 0 {
                        let hwnd = windows::Win32::Foundation::HWND(self.main_hwnd as *mut c_void);
                        desktop::restore(hwnd, self.locked);
                    }
                }
                Command::ToggleLock => {
                    self.set_locked(!self.locked);
                    app.show_window(Window::MAIN);
                }
                Command::Quit => app.quit(),
            }
        }
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        self.settings.save();
        true
    }
}

impl Drop for WcalApp {
    fn drop(&mut self) {
        self.settings.save();
    }
}
