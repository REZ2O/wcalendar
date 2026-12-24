//! Chinese lunar date labels shown under the day numbers.

use cpui::Date;
use lunar_lite::{SolarDate, solar_to_lunar};

/// The lunar text for a day cell: the month name on the first day of a lunar month
/// (`正月`, `闰二月` …), otherwise the day name (`初二` … `三十`).
///
/// `None` when the date cannot be converted, so the cell simply shows nothing.
pub fn label(date: Date) -> Option<String> {
    let lunar = solar_to_lunar(SolarDate {
        year: date.year(),
        month: date.month(),
        day: date.day(),
    })
    .ok()?;
    if lunar.day == 1 {
        // Traditional name for the twelfth lunar month.
        let month = match lunar.chinese_month_name() {
            "十二月" => "腊月",
            "闰十二月" => "闰腊月",
            name => name,
        };
        Some(month.to_owned())
    } else {
        Some(lunar.chinese_day_name().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_lunar_days() {
        assert_eq!(
            label(Date::new(2024, 2, 10).unwrap()).as_deref(),
            Some("正月")
        );
        assert_eq!(
            label(Date::new(2024, 2, 11).unwrap()).as_deref(),
            Some("初二")
        );
        assert_eq!(
            label(Date::new(2023, 3, 22).unwrap()).as_deref(),
            Some("闰二月")
        );
        assert_eq!(
            label(Date::new(2024, 12, 31).unwrap()).as_deref(),
            Some("腊月")
        );
    }
}
