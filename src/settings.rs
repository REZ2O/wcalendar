use std::fs;
use std::path::PathBuf;

use cpui::{Color, FontWeight};
use serde::{Deserialize, Serialize};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "wcalendar";

/// Width of the calendar window when the settings hold none.
pub const DEFAULT_WIDTH: f32 = 344.0;
/// Height of the calendar window when the settings hold none.
pub const DEFAULT_HEIGHT: f32 = 448.0;
/// Smallest width the calendar window may be resized to.
pub const MIN_WIDTH: f32 = 272.0;
/// Fallback smallest height; the window itself needs more, depending on the font size.
const MIN_HEIGHT: f32 = 240.0;
/// Font sizes offered by the settings.
pub const FONT_SIZES: [f32; 6] = [12.0, 14.0, 16.0, 18.0, 20.0, 24.0];
/// Font weights offered by the settings.
pub const FONT_WEIGHTS: [u16; 5] = [300, 400, 500, 600, 700];

/// Keeps a stored length that is a real number within `min..=max`.
fn sanitize(value: Option<f32>, min: f32, max: f32) -> Option<f32> {
    value
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(min, max))
}

/// The member of `values` closest to `target`.
fn nearest(values: &[f32], target: f32) -> Option<f32> {
    if !target.is_finite() {
        return None;
    }
    values.iter().copied().reduce(|best, value| {
        if (value - target).abs() < (best - target).abs() {
            value
        } else {
            best
        }
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub base_color: u32,
    pub today_color: u32,
    pub weekend_separate: bool,
    pub saturday_color: u32,
    pub sunday_color: u32,
    pub week_starts_sunday: bool,
    pub locked: bool,
    pub autostart: bool,
    pub window_x: Option<f32>,
    pub window_y: Option<f32>,
    pub window_width: Option<f32>,
    pub window_height: Option<f32>,
    /// Family name of the calendar font; `None` uses the interface font.
    pub font_family: Option<String>,
    pub font_size: f32,
    pub font_weight: u16,
    /// Where the holiday calendar is downloaded from.
    pub holiday_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base_color: 0xFAF6EC,
            today_color: 0xC98A4B,
            weekend_separate: false,
            saturday_color: 0xC98A4B,
            sunday_color: 0xC97B6B,
            week_starts_sunday: false,
            locked: false,
            autostart: false,
            window_x: None,
            window_y: None,
            window_width: None,
            window_height: None,
            font_family: None,
            font_size: 16.0,
            font_weight: 400,
            holiday_url: crate::holiday::DEFAULT_URL.to_owned(),
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("wcalendar").join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .map(|mut settings: Settings| {
                    settings.migrate_old_palette();
                    settings.normalize();
                    settings
                })
                .unwrap_or_else(|error| {
                    eprintln!("wcalendar: settings parse failed ({}), using defaults", error);
                    Self::default()
                }),
            Err(_) => Self::default(),
        }
    }

    /// Keeps the stored numbers within the ranges the window and the settings offer.
    fn normalize(&mut self) {
        self.window_width = sanitize(self.window_width, MIN_WIDTH, 4096.0);
        self.window_height = sanitize(self.window_height, MIN_HEIGHT, 4096.0);
        self.font_size = nearest(&FONT_SIZES, self.font_size).unwrap_or(16.0);
        let weights = FONT_WEIGHTS.map(|weight| weight as f32);
        self.font_weight = nearest(&weights, self.font_weight as f32).unwrap_or(400.0) as u16;
        if self.font_family.as_deref().is_some_and(|f| f.trim().is_empty()) {
            self.font_family = None;
        }
        if self.holiday_url.trim().is_empty() {
            self.holiday_url = crate::holiday::DEFAULT_URL.to_owned();
        }
    }

    /// Where the holiday calendar is downloaded from.
    pub fn holiday_url(&self) -> &str {
        let url = self.holiday_url.trim();
        if url.is_empty() {
            crate::holiday::DEFAULT_URL
        } else {
            url
        }
    }

    /// Width of the calendar window: the stored one, else the default.
    pub fn width(&self) -> f32 {
        self.window_width.unwrap_or(DEFAULT_WIDTH)
    }

    /// Height of the calendar window: the stored one, else the default.
    pub fn height(&self) -> f32 {
        self.window_height.unwrap_or(DEFAULT_HEIGHT)
    }

    /// The calendar font family, or `None` for the interface font.
    pub fn family(&self) -> Option<&str> {
        self.font_family.as_deref()
    }

    /// Weight of the calendar text.
    pub fn weight(&self) -> FontWeight {
        FontWeight(self.font_weight)
    }

    /// Moves configurations created before the warm theme to its palette.
    fn migrate_old_palette(&mut self) {
        if self.base_color == 0xF4F4F5 {
            self.base_color = 0xFAF6EC;
        }
        if self.saturday_color == 0x60A5FA {
            self.saturday_color = 0xC98A4B;
        }
        if self.sunday_color == 0xF87171 {
            self.sunday_color = 0xC97B6B;
        }
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        match serde_json::to_string_pretty(self) {
            Ok(text) => {
                if let Err(error) = fs::write(&path, text) {
                    eprintln!("wcalendar: could not save settings: {error}");
                }
            }
            Err(error) => eprintln!("wcalendar: could not serialize settings: {error}"),
        }
    }

    pub fn base(&self) -> Color {
        Color::hex(self.base_color)
    }

    pub fn saturday(&self) -> Color {
        Color::hex(self.saturday_color)
    }

    pub fn today(&self) -> Color {
        Color::hex(self.today_color)
    }

    pub fn sunday(&self) -> Color {
        Color::hex(self.sunday_color)
    }
}

pub fn color_to_hex(color: Color) -> u32 {
    fn channel(value: f32) -> u32 {
        ((value.clamp(0.0, 1.0) * 255.0).round() as u32) & 0xff
    }
    (channel(color.r) << 16) | (channel(color.g) << 8) | channel(color.b)
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey_with_flags(RUN_KEY, winreg::enums::KEY_SET_VALUE)
        .or_else(|_| hkcu.create_subkey(RUN_KEY).map(|(key, _)| key))
        .map_err(|error| error.to_string())?;

    if enabled {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let command = format!("\"{}\"", exe.display());
        key.set_value(RUN_VALUE, &command)
            .map_err(|error| error.to_string())
    } else {
        match key.delete_value(RUN_VALUE) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

pub fn autostart_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key| key.get_value::<String, _>(RUN_VALUE))
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}
