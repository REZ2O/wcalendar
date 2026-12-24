use cpui::{Color, Date, FontKind, FontWeight, Style, Ui};

use crate::holiday::{Holidays, MAX_LABEL_CHARS, MAX_LABELS};
use crate::lunar;

pub struct Palette {
    pub text: Color,
    pub saturday: Color,
    pub sunday: Color,
    pub weekend_separate: bool,
    pub today: Color,
}

/// How the calendar text is drawn.
pub struct Look {
    /// Font of every text in the panel.
    pub font: FontKind,
    /// Size of the day numbers; the other rows scale with it.
    pub size: f32,
    /// Weight of the day numbers.
    pub weight: FontWeight,
}

impl Palette {
    pub fn weekend_color(&self, weekday: u8) -> Option<Color> {
        if !self.weekend_separate {
            return None;
        }
        match weekday {
            5 => Some(self.saturday),
            6 => Some(self.sunday),
            _ => None,
        }
    }
}

const ROWS: f32 = 6.0;
/// Gap between the day cells.
const CELL_GAP: f32 = 2.0;
/// Gap between the month row, the weekday row and the day grid.
const SECTION_GAP: f32 = 8.0;

fn header_height(size: f32) -> f32 {
    (size * 1.9).max(30.0)
}

fn weekday_height(size: f32) -> f32 {
    (size * 1.4).max(18.0)
}

/// Height of the strip holding the `休`/`班` badge in a day cell's top-right corner.
fn marker_height(size: f32) -> f32 {
    size * 0.62
}

/// Height of one line of festival names under the day number.
fn label_height(size: f32) -> f32 {
    size * 0.7
}

/// The shortest day cell that still holds a number of this size.
fn min_cell_height(size: f32) -> f32 {
    (size * 1.7).max(24.0)
}

/// The shortest height the calendar itself needs, without the window's own chrome.
pub fn min_height(size: f32) -> f32 {
    header_height(size)
        + weekday_height(size)
        + 2.0 * SECTION_GAP
        + ROWS * min_cell_height(size)
        + (ROWS - 1.0) * CELL_GAP
}

pub fn shift_month(year: i32, month: u8, delta: i32) -> (i32, u8) {
    let zero = year * 12 + (month as i32 - 1) + delta;
    (zero.div_euclid(12), (zero.rem_euclid(12) + 1) as u8)
}

/// Draws the calendar without any background layer: only the texts are painted.
///
/// `reserved` is the vertical room the window spends on everything outside the panel's
/// content (title bar, paddings), so the day cells can grow to fill what is left.
pub fn draw(
    ui: &mut Ui<'_>,
    view_year: &mut i32,
    view_month: &mut u8,
    week_starts_sunday: bool,
    palette: &Palette,
    look: &Look,
    holidays: Option<&Holidays>,
    reserved: f32,
) {
    let today = Date::today();
    let text = palette.text;
    let muted = text.alpha(0.42);

    let (_, height) = ui.window_size();
    let free = height - reserved - header_height(look.size) - weekday_height(look.size)
        - 2.0 * SECTION_GAP
        - (ROWS - 1.0) * CELL_GAP;
    let cell = (free / ROWS).max(min_cell_height(look.size));

    let mut previous = false;
    let mut next = false;
    let mut clicked = None;
    ui.column().w_fill().h_fill().gap(SECTION_GAP).children(|ui| {
        ui.row()
            .w_fill()
            .h(header_height(look.size))
            .items_center()
            .justify_between()
            .gap(8)
            .children(|ui| {
                previous = ui
                    .container(Style::default().w(28).h(28))
                    .items_center()
                    .justify_center()
                    .children_with_response(|ui| {
                        ui.text("‹")
                            .font(look.font)
                            .text_size(look.size)
                            .text_color(text.alpha(0.7));
                    })
                    .1
                    .clicked();
                ui.text(format_args!("{}年{}月", *view_year, *view_month))
                    .font(look.font)
                    .text_size(look.size * 1.05)
                    .text_color(text)
                    .font_weight(FontWeight::MEDIUM);
                next = ui
                    .container(Style::default().w(28).h(28))
                    .items_center()
                    .justify_center()
                    .children_with_response(|ui| {
                        ui.text("›")
                            .font(look.font)
                            .text_size(look.size)
                            .text_color(text.alpha(0.7));
                    })
                    .1
                    .clicked();
            });

        // Monday-first order of weekday numbers; 0 = Monday, 5 = Saturday, 6 = Sunday.
        let order = if week_starts_sunday {
            [6u8, 0, 1, 2, 3, 4, 5]
        } else {
            [0u8, 1, 2, 3, 4, 5, 6]
        };
        let names = ["一", "二", "三", "四", "五", "六", "日"];

        ui.grid_cols(7)
            .w_fill()
            .gap(CELL_GAP)
            .children(|ui| {
                for weekday in order {
                    let color = palette
                        .weekend_color(weekday)
                        .map(|color| color.alpha(0.95))
                        .unwrap_or(muted);
                    ui.container(Style::default().h(weekday_height(look.size)))
                        .items_center()
                        .justify_center()
                        .children(|ui| {
                            ui.text(names[weekday as usize])
                                .font(look.font)
                                .text_size(look.size * 0.8)
                                .text_color(color);
                        });
                }
            });

        let first = Date::new(*view_year, *view_month, 1).expect("view month is always valid");
        let offset = if week_starts_sunday {
            (first.weekday() + 1) % 7
        } else {
            first.weekday()
        } as i64;
        let start = first.add_days(-offset);

        let mut clicked_day = None;
        ui.grid_cols(7)
            .w_fill()
            .gap(CELL_GAP)
            .children(|ui| {
                for index in 0..42i64 {
                    let date = start.add_days(index);
                    let weekday = date.weekday();
                    let other_month = date.month() != *view_month;
                    let is_today = date == today;

                    let number_color = if is_today {
                        palette.today
                    } else if let Some(color) = palette.weekend_color(weekday) {
                        if other_month {
                            color.alpha(0.35)
                        } else {
                            color
                        }
                    } else if other_month {
                        muted
                    } else {
                        text
                    };

                    let holiday = holidays.and_then(|holidays| holidays.day(date));
                    let (badge, badge_rest) = holiday
                        .and_then(|day| day.badge())
                        .map(|(badge, rest)| (Some(badge), rest))
                        .unwrap_or((None, false));
                    // Festival names win; the lunar date only fills the name area on days
                    // the holiday calendar has nothing to show.
                    let holiday_labels = holiday.map(|day| day.labels()).unwrap_or_default();
                    let lunar_label = if holiday_labels.is_empty() {
                        lunar::label(date)
                    } else {
                        None
                    };
                    let labels = match &lunar_label {
                        Some(label) => std::slice::from_ref(label),
                        None => holiday_labels,
                    };
                    let labels = &labels[..labels.len().min(MAX_LABELS)];

                    // The badge strip, the number row and the name area keep the same heights in
                    // every cell: the area always reserves the room for two names, so the numbers
                    // of a week stay on one line however many names a day shows.
                    let marker = marker_height(look.size);
                    let names = (MAX_LABELS as f32 * label_height(look.size))
                        .min((cell - marker - look.size * 1.3).max(0.0));
                    let number = (cell - marker - names).max(0.0);

                    let response = ui
                        .container(Style::default().h(cell))
                        .children_with_response(|ui| {
                            ui.row()
                                .w_fill()
                                .h(marker)
                                .justify_end()
                                .children(|ui| {
                                    if let Some(badge) = badge {
                                        let color = if badge_rest { palette.today } else { text };
                                        ui.text(badge)
                                            .font(look.font)
                                            .text_size(look.size * 0.55)
                                            .text_color(if other_month {
                                                color.alpha(0.4)
                                            } else {
                                                color.alpha(0.9)
                                            });
                                    }
                                });
                            ui.row()
                                .w_fill()
                                .h(number)
                                .items_center()
                                .justify_center()
                                .children(|ui| {
                                    ui.text(date.day().to_string())
                                        .font(look.font)
                                        .text_size(look.size)
                                        .text_color(number_color)
                                        .font_weight(if is_today {
                                            look.weight.max(FontWeight::BOLD)
                                        } else {
                                            look.weight
                                        });
                                });
                            if !labels.is_empty() && names > 0.0 {
                                // One line per name, always starting at the top of the reserved
                                // area, so a single name does not move the number either.
                                let row = label_height(look.size).min(names);
                                let size = (look.size * 0.55).min(row);
                                let color = if other_month { muted } else { text.alpha(0.7) };
                                ui.column().w_fill().h(names).children(|ui| {
                                    for label in labels {
                                        let label: String =
                                            label.chars().take(MAX_LABEL_CHARS).collect();
                                        ui.row()
                                            .w_fill()
                                            .h(row)
                                            .items_center()
                                            .justify_center()
                                            .children(|ui| {
                                                ui.text(label)
                                                    .font(look.font)
                                                    .text_size(size)
                                                    .text_color(color);
                                            });
                                    }
                                });
                            }
                        })
                        .1;
                    if response.clicked() {
                        clicked_day = Some(date);
                    }
                }
            });
        clicked = clicked_day;
    });

    if previous {
        let (year, month) = shift_month(*view_year, *view_month, -1);
        *view_year = year;
        *view_month = month;
    }
    if next {
        let (year, month) = shift_month(*view_year, *view_month, 1);
        *view_year = year;
        *view_month = month;
    }
    if previous || next {
        ui.waker().wake();
    }

    // Clicking a day of a neighbouring month jumps to that month.
    if let Some(date) = clicked {
        if date.month() != *view_month {
            *view_year = date.year();
            *view_month = date.month();
            ui.waker().wake();
        }
    }
}
