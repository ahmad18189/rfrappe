//! Calendar arithmetic of `frappe.utils.data` (frappe:frappe/utils/data.py:438-640, 840-974) on
//! proleptic Gregorian dates, as Python's `datetime.date` counts them (year 1 to 9999).

/// A date as (year, month, day).
pub type Ymd = (i64, i64, i64);

pub const MINYEAR: i64 = 1;
pub const MAXYEAR: i64 = 9999;

pub fn is_leap(y: i64) -> bool {
    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)
}

pub fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if is_leap(y) => 29,
        _ => 28,
    }
}

/// Days since 0001-01-01 is day 1 (`date.toordinal()`).
pub fn to_ordinal((y, m, d): Ymd) -> i64 {
    let py = y - 1;
    let before_year = py * 365 + py / 4 - py / 100 + py / 400;
    let before_month: i64 = (1..m).map(|mm| days_in_month(y, mm)).sum();
    before_year + before_month + d
}

/// `date.fromordinal(n)`.
pub fn from_ordinal(n: i64) -> Ymd {
    // Walk in 400-year cycles (146097 days), then years, then months.
    let mut n = n - 1;
    let n400 = n.div_euclid(146097);
    n = n.rem_euclid(146097);
    let mut year = n400 * 400 + 1;
    loop {
        let len = if is_leap(year) { 366 } else { 365 };
        if n < len {
            break;
        }
        n -= len;
        year += 1;
    }
    let mut month = 1;
    loop {
        let len = days_in_month(year, month);
        if n < len {
            break;
        }
        n -= len;
        month += 1;
    }
    (year, month, n + 1)
}

/// `date + timedelta(days)`; `None` where Python raises `OverflowError("date value out of range")`.
pub fn add_days(d: Ymd, days: i64) -> Option<Ymd> {
    let n = to_ordinal(d).checked_add(days)?;
    let max = to_ordinal((MAXYEAR, 12, 31));
    if n < 1 || n > max {
        None
    } else {
        Some(from_ordinal(n))
    }
}

/// `date.weekday()`: Monday is 0.
pub fn weekday(d: Ymd) -> i64 {
    // 0001-01-01 was a Monday.
    (to_ordinal(d) - 1).rem_euclid(7)
}

/// `get_first_day` (frappe:frappe/utils/data.py:471-487) before the date is built: the year and
/// month of the first day, after `divmod(dt.month + d_months - 1, 12)`. `None` past 64 bits.
pub fn first_day(dt: Ymd, d_years: i64, d_months: i64) -> Option<(i64, i64)> {
    let total = (dt.1 - 1).checked_add(d_months)?;
    let overflow_years = total.div_euclid(12);
    let month = total.rem_euclid(12);
    let year = dt.0.checked_add(d_years)?.checked_add(overflow_years)?;
    Some((year, month + 1))
}

/// `get_quarter_start` (frappe:frappe/utils/data.py:499-508).
pub fn quarter_start(dt: Ymd) -> Ymd {
    let quarter = (dt.1 - 1) / 3 + 1;
    (dt.0, (quarter - 1) * 3 + 1, 1)
}

/// `Weekday` (frappe:frappe/utils/data.py:97-104): the index of a day name, Sunday 0.
pub fn weekday_index(name: &str) -> Option<i64> {
    [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ]
    .iter()
    .position(|n| *n == name)
    .map(|i| i as i64)
}

/// `get_week_start_offset_days` (frappe:frappe/utils/data.py:528-535).
pub fn week_start_offset_days(dt: Ymd, start_of_week_index: i64) -> i64 {
    let current = (weekday(dt) + 1) % 7;
    if current >= start_of_week_index {
        current - start_of_week_index
    } else {
        7 - (start_of_week_index - current)
    }
}

/// `get_weekdays` (frappe:frappe/utils/data.py:873-878).
pub const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// `get_period`'s month abbreviations (frappe:frappe/utils/dateutils.py:139-140), translated by
/// the caller.
pub const MONTH_ABBR: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// What one end of a `get_timespan_date_range` range is (frappe:frappe/utils/data.py:910-1006):
/// a shift of today by `add_to_date`, then an optional anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Day,
    WeekStart,
    WeekEnd,
    MonthStart,
    MonthEnd,
    QuarterStart,
    QuarterEnd,
    YearStart,
    YearEnd,
}

/// (years, months, days) added to today, then the anchor.
pub type End = ((i64, i64, i64), Anchor);

/// The two ends of each timespan stock knows; `None` for any other (stock returns None).
pub fn timespan(span: &str) -> Option<(End, End)> {
    use Anchor::*;
    let d = |days: i64, a| ((0, 0, days), a);
    let m = |months: i64, a| ((0, months, 0), a);
    let y = |years: i64, a| ((years, 0, 0), a);
    Some(match span {
        "last 7 days" => (d(-7, Day), d(0, Day)),
        "last 14 days" => (d(-14, Day), d(0, Day)),
        "last 30 days" => (d(-30, Day), d(0, Day)),
        "last 90 days" => (d(-90, Day), d(0, Day)),
        "last week" => (d(-7, WeekStart), d(-7, WeekEnd)),
        "last month" => (m(-1, MonthStart), m(-1, MonthEnd)),
        "last quarter" => (m(-3, QuarterStart), m(-3, QuarterEnd)),
        "last 6 months" => (m(-6, QuarterStart), m(-3, QuarterEnd)),
        "last year" => (y(-1, YearStart), y(-1, YearEnd)),
        "yesterday" => (d(-1, Day), d(-1, Day)),
        "today" => (d(0, Day), d(0, Day)),
        "tomorrow" => (d(1, Day), d(1, Day)),
        "this week" => (d(0, WeekStart), d(0, WeekEnd)),
        "this month" => (d(0, MonthStart), d(0, MonthEnd)),
        "this quarter" => (d(0, QuarterStart), d(0, QuarterEnd)),
        "this year" => (d(0, YearStart), d(0, YearEnd)),
        "next 7 days" => (d(0, Day), d(7, Day)),
        "next 14 days" => (d(0, Day), d(14, Day)),
        "next 30 days" => (d(0, Day), d(30, Day)),
        "next week" => (d(7, WeekStart), d(7, WeekEnd)),
        "next month" => (m(1, MonthStart), m(1, MonthEnd)),
        "next quarter" => (m(3, QuarterStart), m(3, QuarterEnd)),
        "next 6 months" => (m(3, QuarterStart), m(6, QuarterEnd)),
        "next year" => (y(1, YearStart), y(1, YearEnd)),
        _ => return None,
    })
}

/// `get_from_date_from_timespan`'s shift (frappe:frappe/utils/dateutils.py:122-134).
pub fn from_date_shift(timespan: &str) -> (i64, i64, i64) {
    let mut days = 0;
    let mut months = 0;
    let mut years = 0;
    if timespan == "Last Week" {
        days = -7;
    }
    match timespan {
        "Last Month" => months = -1,
        "Last Quarter" => months = -3,
        "Last Year" => years = -1,
        "All Time" => years = -50,
        _ => {}
    }
    (years, months, days)
}

/// `dateformats` of frappe:frappe/utils/dateutils.py:12-23, in stock's order.
pub const USER_DATE_FORMATS: [(&str, &str); 10] = [
    ("yyyy-mm-dd", "%Y-%m-%d"),
    ("mm/dd/yyyy", "%m/%d/%Y"),
    ("mm-dd-yyyy", "%m-%d-%Y"),
    ("mm/dd/yy", "%m/%d/%y"),
    ("dd-mmm-yyyy", "%d-%b-%Y"),
    ("dd/mm/yyyy", "%d/%m/%Y"),
    ("dd.mm.yyyy", "%d.%m.%Y"),
    ("dd.mm.yy", "%d.%m.%y"),
    ("dd-mm-yyyy", "%d-%m-%Y"),
    ("dd/mm/yy", "%d/%m/%y"),
];

/// The formats `parse_date` tries, in order (frappe:frappe/utils/dateutils.py:59): None (the
/// user's own), then the keys sorted, descending unless the user's format starts with "dd".
pub fn parse_date_order(user_format: &str) -> Vec<Option<&'static str>> {
    let mut keys: Vec<&'static str> = USER_DATE_FORMATS.iter().map(|(k, _)| *k).collect();
    keys.sort();
    if !user_format.starts_with("dd") {
        keys.reverse();
    }
    std::iter::once(None)
        .chain(keys.into_iter().map(Some))
        .collect()
}

/// `guess_date_format`'s candidates (frappe:frappe/utils/data.py:2679-2716).
pub const GUESS_DATE_FORMATS: [&str; 27] = [
    "%d/%b/%y", "%d/%b/%Y", "%d %b %Y", "%d %B %Y", "%d %b %y", "%d %B %y", "%d-%b-%Y", "%d-%b-%y",
    "%d-%m-%Y", "%m-%d-%Y", "%Y-%m-%d", "%d-%m-%y", "%m-%d-%y", "%y-%m-%d", "%y-%b-%d", "%d/%m/%Y",
    "%m/%d/%Y", "%Y/%m/%d", "%d/%m/%y", "%m/%d/%y", "%y/%m/%d", "%d.%m.%Y", "%m.%d.%Y", "%Y.%m.%d",
    "%d.%m.%y", "%m.%d.%y", "%y.%m.%d",
];

pub const GUESS_TIME_FORMATS: [&str; 6] = [
    "%H:%M:%S.%f",
    "%H:%M:%S",
    "%H:%M",
    "%I:%M:%S.%f %p",
    "%I:%M:%S %p",
    "%I:%M %p",
];

/// `date + relativedelta(years=, months=, days=)` with integer fields (dateutil's order: years
/// and months first, the day clipped to the month, then the days). `Err` carries Python's
/// exception class and message.
pub fn add_ymd(d: Ymd, years: i64, months: i64, days: i64) -> Result<Ymd, (&'static str, String)> {
    let total = i128::from(d.0 * 12 + (d.1 - 1)) + i128::from(years) * 12 + i128::from(months);
    let (y, m) = (total.div_euclid(12), total.rem_euclid(12) as i64 + 1);
    let y = match i64::try_from(y) {
        Ok(y) if (MINYEAR..=MAXYEAR).contains(&y) => y,
        _ => return Err(("ValueError", format!("year {y} is out of range"))),
    };
    let day = d.2.min(days_in_month(y, m));
    add_days((y, m, day), days).ok_or(("OverflowError", "date value out of range".to_string()))
}

/// `get_quarter_ending` (frappe:frappe/utils/data.py:600-618): the last day of the date's quarter.
pub fn quarter_end(dt: Ymd) -> Ymd {
    let m = ((dt.1 - 1) / 3 + 1) * 3;
    (dt.0, m, days_in_month(dt.0, m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bot03_ordinals_match_python_date() {
        assert_eq!(to_ordinal((1, 1, 1)), 1);
        assert_eq!(to_ordinal((2024, 3, 1)), 738946);
        assert_eq!(from_ordinal(738946), (2024, 3, 1));
        assert_eq!(from_ordinal(to_ordinal((9999, 12, 31))), (9999, 12, 31));
        assert_eq!(add_days((2024, 3, 1), -1), Some((2024, 2, 29)));
        assert_eq!(add_days((1, 1, 1), -1), None);
        assert_eq!(weekday((2024, 3, 1)), 4); // a Friday
    }

    #[test]
    fn bot03_first_day_and_quarters_as_stock() {
        assert_eq!(first_day((2024, 11, 15), 0, 1), Some((2024, 12)));
        assert_eq!(first_day((2024, 12, 15), 0, 1), Some((2025, 1)));
        assert_eq!(first_day((2024, 1, 15), 0, -1), Some((2023, 12)));
        assert_eq!(first_day((2024, 3, 1), i64::MAX, 0), None);
        assert_eq!(first_day((2024, 3, 1), 0, i64::MAX), None);
        assert_eq!(add_days((2024, 3, 1), i64::MAX), None);
        assert_eq!(add_days((2024, 3, 1), i64::MIN), None);
        for n in [i64::MIN, i64::MAX] {
            assert_eq!(add_ymd((2024, 3, 1), n, 0, 0).unwrap_err().0, "ValueError");
            assert_eq!(add_ymd((2024, 3, 1), 0, n, 0).unwrap_err().0, "ValueError");
            assert_eq!(
                add_ymd((2024, 3, 1), 0, 0, n).unwrap_err().0,
                "OverflowError"
            );
        }
        assert_eq!(quarter_start((2024, 8, 9)), (2024, 7, 1));
        assert_eq!(week_start_offset_days((2024, 3, 1), 0), 5);
        assert_eq!(week_start_offset_days((2024, 3, 1), 1), 4);
        assert!(timespan("last 3 days").is_none());
        assert_eq!(add_ymd((2024, 1, 31), 0, 1, 0), Ok((2024, 2, 29)));
        assert_eq!(add_ymd((2024, 3, 31), 0, -1, -1), Ok((2024, 2, 28)));
        assert_eq!(
            add_ymd((9999, 12, 1), 0, 1, 0),
            Err(("ValueError", "year 10000 is out of range".into()))
        );
        assert_eq!(quarter_end((2024, 8, 9)), (2024, 9, 30));
        assert_eq!(parse_date_order("dd-mm-yyyy")[1], Some("dd-mm-yyyy"));
        assert_eq!(parse_date_order("yyyy-mm-dd")[1], Some("yyyy-mm-dd"));
    }
}
