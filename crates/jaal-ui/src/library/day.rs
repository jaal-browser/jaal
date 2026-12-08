//! A day's heading: its name, and the date beside it.

use super::{DAY, civil_from_days};

const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// "today", "yesterday", or the weekday or date, for the Journal's days.
pub fn day_label(when: i64, now: i64, offset: i64) -> String {
    let day = (when + offset).div_euclid(DAY);
    let today = (now + offset).div_euclid(DAY);
    match today - day {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => WEEKDAYS[(day + 4).rem_euclid(7) as usize].into(),
        _ => {
            let (year, month, date) = civil_from_days(day);
            let this_year = civil_from_days(today).0;
            if year == this_year {
                format!("{} {date}", &MONTHS[month as usize - 1][..3])
            } else {
                format!("{} {date}, {year}", &MONTHS[month as usize - 1][..3])
            }
        }
    }
}

/// A day to come, for when a tab in Later comes back: "Today", "Tomorrow",
/// the weekday within a week, or the date.
pub fn day_ahead(when: i64, now: i64, offset: i64) -> String {
    let day = (when + offset).div_euclid(DAY);
    let today = (now + offset).div_euclid(DAY);
    match day - today {
        1 => "Tomorrow".into(),
        2..=6 => WEEKDAYS[(day + 4).rem_euclid(7) as usize].into(),
        // Today, and dates: day_label's words for them.
        _ => day_label(when, now, offset),
    }
}

/// What goes beside [`day_label`] or [`day_ahead`], saying what the label
/// leaves out: "Tuesday, December 8" beside Today, Yesterday and Tomorrow,
/// "December 5" beside a weekday, and the weekday beside a date.
pub fn day_date(when: i64, now: i64, offset: i64) -> String {
    let day = (when + offset).div_euclid(DAY);
    let today = (now + offset).div_euclid(DAY);
    let weekday = WEEKDAYS[(day + 4).rem_euclid(7) as usize];
    let (_, month, date) = civil_from_days(day);
    let month = MONTHS[month as usize - 1];
    match (today - day).abs() {
        0 | 1 => format!("{weekday}, {month} {date}"),
        2..=6 => format!("{month} {date}"),
        _ => weekday.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wednesday 2026-12-02, 14:10 UTC.
    const WEDNESDAY: i64 = 1_796_220_600;

    #[test]
    fn a_days_date_says_what_its_label_leaves_out() {
        assert_eq!(
            day_date(WEDNESDAY, WEDNESDAY, 0),
            "Wednesday, December 2",
            "beside Today"
        );
        assert_eq!(
            day_date(WEDNESDAY - DAY, WEDNESDAY, 0),
            "Tuesday, December 1",
            "beside Yesterday"
        );
        assert_eq!(
            day_date(WEDNESDAY - 2 * DAY, WEDNESDAY, 0),
            "November 30",
            "beside Monday"
        );
        assert_eq!(
            day_date(WEDNESDAY - 20 * DAY, WEDNESDAY, 0),
            "Thursday",
            "beside Nov 12"
        );
    }

    #[test]
    fn a_day_to_come_is_named_like_a_day_gone() {
        assert_eq!(day_ahead(WEDNESDAY + 3600, WEDNESDAY, 0), "Today");
        assert_eq!(day_ahead(WEDNESDAY + DAY, WEDNESDAY, 0), "Tomorrow");
        assert_eq!(day_ahead(WEDNESDAY + 3 * DAY, WEDNESDAY, 0), "Saturday");
        assert_eq!(day_ahead(WEDNESDAY + 20 * DAY, WEDNESDAY, 0), "Dec 22");
        assert_eq!(
            day_date(WEDNESDAY + DAY, WEDNESDAY, 0),
            "Thursday, December 3",
            "beside Tomorrow"
        );
        assert_eq!(
            day_date(WEDNESDAY + 3 * DAY, WEDNESDAY, 0),
            "December 5",
            "beside Saturday"
        );
    }

    #[test]
    fn a_days_date_follows_local_time_across_midnight() {
        // 23:10 UTC on Wednesday is Thursday two hours east.
        let late = WEDNESDAY + 9 * 3600;
        assert_eq!(day_date(late, late, 2 * 3600), "Thursday, December 3");
    }
}
