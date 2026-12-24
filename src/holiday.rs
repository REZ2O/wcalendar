use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cpui::Date;

use crate::tray::Shared;

/// The endpoint the Chinese holiday calendar is fetched from by default.
pub const DEFAULT_URL: &str = "https://holiday.ailcc.com/api/holiday/ics";
/// Name of the cached calendar, stored next to the settings.
const FILE_NAME: &str = "holiday.ics";
/// Longest holiday one event may mark, so broken data cannot fill the calendar.
const MAX_SPAN_DAYS: i64 = 60;
/// Festival names a day cell may show.
pub const MAX_LABELS: usize = 2;
/// Longest festival name a day cell may show; the cells are narrow.
pub const MAX_LABEL_CHARS: usize = 4;

/// What the calendar knows about one day.
#[derive(Debug, Default, Clone)]
pub struct Day {
    rest: bool,
    work: bool,
    labels: Vec<String>,
}

impl Day {
    /// The corner badge of the day: `休` or `班`, with whether it is a rest day.
    pub fn badge(&self) -> Option<(&'static str, bool)> {
        if self.rest {
            Some(("休", true))
        } else if self.work {
            Some(("班", false))
        } else {
            None
        }
    }

    /// The festival names written under the day number.
    pub fn labels(&self) -> &[String] {
        &self.labels
    }
}

/// The days read from the holiday calendar.
#[derive(Debug, Default)]
pub struct Holidays {
    days: HashMap<(i32, u8, u8), Day>,
}

impl Holidays {
    pub fn day(&self, date: Date) -> Option<&Day> {
        self.days.get(&(date.year(), date.month(), date.day()))
    }

    pub fn len(&self) -> usize {
        self.days.len()
    }

    fn is_empty(&self) -> bool {
        self.days.is_empty()
    }
}

/// Path of the cached calendar.
pub fn path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("wcalendar").join(FILE_NAME)
}

/// Reads the cached calendar, if there is a readable one.
pub fn load() -> Option<Holidays> {
    let text = fs::read_to_string(path()).ok()?;
    let holidays = parse(&text);
    (!holidays.is_empty()).then_some(holidays)
}

/// Loads the holidays for the running app: from the cache when it exists, otherwise by
/// downloading them, so the window never waits for the network or a bad file.
pub fn start(shared: Arc<Shared>, url: String) {
    std::thread::spawn(move || match load() {
        Some(holidays) => {
            let days = holidays.len();
            shared.set_holidays(holidays, format!("已加载 {days} 天"));
        }
        None => fetch(&shared, &url, true),
    });
}

/// Downloads the calendar again, replacing the cached one.
pub fn refresh(shared: Arc<Shared>, url: String) {
    std::thread::spawn(move || fetch(&shared, &url, false));
}

fn fetch(shared: &Shared, url: &str, quiet: bool) {
    if !quiet {
        shared.set_holiday_status("正在下载…".to_owned());
    }
    match download(url) {
        Ok(holidays) => {
            let days = holidays.len();
            shared.set_holidays(holidays, format!("已更新 {days} 天"));
        }
        Err(error) => {
            eprintln!("wcalendar: {error}");
            shared.set_holiday_status(error);
        }
    }
}

/// Downloads `url` into the cache and parses it. The cache is only replaced by a calendar
/// that was read successfully, so a broken download cannot destroy a working one.
pub fn download(url: &str) -> Result<Holidays, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("下载地址为空".to_owned());
    }
    let response = ureq::get(url)
        .set("User-Agent", "wcalendar/0.1")
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|error| format!("下载失败：{error}"))?;
    let text = response
        .into_string()
        .map_err(|error| format!("读取下载内容失败：{error}"))?;
    let holidays = parse(&text);
    if holidays.is_empty() {
        return Err("下载的日历里没有可用的节假日".to_owned());
    }
    write_cache(&text)?;
    Ok(holidays)
}

fn write_cache(text: &str) -> Result<(), String> {
    let path = path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let temporary = path.with_extension("ics.tmp");
    fs::write(&temporary, text).map_err(|error| format!("保存失败：{error}"))?;
    fs::rename(&temporary, &path).map_err(|error| format!("保存失败：{error}"))
}

/// Reads the holiday events of an iCalendar text.
///
/// Everything is best effort: a line that cannot be understood is skipped, a broken event is
/// dropped, and the rest still counts, so one bad entry cannot empty the calendar.
pub fn parse(text: &str) -> Holidays {
    let mut days: HashMap<(i32, u8, u8), Day> = HashMap::new();
    let mut event: Option<Event> = None;

    for line in unfold(text) {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("BEGIN:VEVENT") {
            if let Some(event) = event.take() {
                event.apply(&mut days);
            }
            event = Some(Event::default());
            continue;
        }
        if trimmed.eq_ignore_ascii_case("END:VEVENT") {
            if let Some(event) = event.take() {
                event.apply(&mut days);
            }
            continue;
        }
        let Some(event) = event.as_mut() else {
            continue;
        };
        let Some((name, value)) = property(trimmed) else {
            continue;
        };
        match name.as_str() {
            "DTSTART" => event.start = parse_date(value),
            "DTEND" => event.end = parse_date(value),
            "SUMMARY" => event.summary = Some(value.to_owned()),
            _ => {}
        }
    }
    if let Some(event) = event.take() {
        event.apply(&mut days);
    }

    Holidays { days }
}

/// Joins the continued lines of an iCalendar text.
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        if raw.starts_with(' ') || raw.starts_with('\t') {
            if let Some(last) = lines.last_mut() {
                last.push_str(&raw[1..]);
            }
            continue;
        }
        lines.push(raw.to_owned());
    }
    lines
}

/// Splits `NAME;PARAMS:value` into the upper-cased name and the value.
fn property(line: &str) -> Option<(String, &str)> {
    let (head, value) = line.split_once(':')?;
    let name = head.split(';').next()?.trim().to_ascii_uppercase();
    (!name.is_empty()).then_some((name, value.trim()))
}

/// Reads `20260101` out of `20260101` or `20260101T000000`.
fn parse_date(value: &str) -> Option<Date> {
    let digits: String = value
        .chars()
        .take_while(|character| character.is_ascii_digit())
        .take(8)
        .collect();
    if digits.len() < 8 {
        return None;
    }
    let year = digits[0..4].parse().ok()?;
    let month: u8 = digits[4..6].parse().ok()?;
    let day: u8 = digits[6..8].parse().ok()?;
    Date::new(year, month, day)
}

/// One `VEVENT` block, which may fail to make sense in any of its parts.
#[derive(Default)]
struct Event {
    start: Option<Date>,
    end: Option<Date>,
    summary: Option<String>,
}

impl Event {
    /// Marks every day the event covers. A day without a summary, start or markers is dropped.
    fn apply(self, days: &mut HashMap<(i32, u8, u8), Day>) {
        let (Some(start), Some(summary)) = (self.start, self.summary) else {
            return;
        };
        let (rest, work, labels) = split_summary(&summary);
        if !rest && !work && labels.is_empty() {
            return;
        }

        let end = self.end.filter(|end| *end > start).unwrap_or(start);
        let mut dates = Vec::new();
        if end > start {
            let mut date = start;
            while date < end && dates.len() < MAX_SPAN_DAYS as usize {
                dates.push(date);
                date = date.add_days(1);
            }
        } else {
            dates.push(start);
        }

        for (index, date) in dates.into_iter().enumerate() {
            let day = days
                .entry((date.year(), date.month(), date.day()))
                .or_default();
            day.rest |= rest;
            day.work |= work;
            // A multi-day holiday names only its first day; the remaining days keep
            // their badge and fall back to the lunar date.
            if index == 0 {
                for label in &labels {
                    if !day.labels.contains(label) {
                        day.labels.push(label.clone());
                    }
                }
            }
        }
    }
}

/// Splits a summary into the rest/work markers and the festival names.
fn split_summary(summary: &str) -> (bool, bool, Vec<String>) {
    // Escaped commas separate nothing, so they are parked before the split.
    let summary = summary.replace("\\,", "\u{1}");
    let mut rest = false;
    let mut work = false;
    let mut labels = Vec::new();
    for part in summary.split(['，', ',']) {
        let mut text = part.trim().to_owned();
        for marker in ["（休）", "(休)", "【休】", "[休]"] {
            if text.contains(marker) {
                rest = true;
                text = text.replace(marker, "");
            }
        }
        for marker in ["（班）", "(班)", "【班】", "[班]"] {
            if text.contains(marker) {
                work = true;
                text = text.replace(marker, "");
            }
        }
        let text = text.trim().replace('\u{1}', "，");
        let text = text.trim();
        if !text.is_empty() {
            labels.push(text.to_owned());
        }
    }
    (rest, work, labels)
}
