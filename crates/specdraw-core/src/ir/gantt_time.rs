//! Zero-dependency Gregorian civil calendar & Gantt duration utilities.
//!
//! Uses Howard Hinnant's exact civil-from-days / days-from-civil algorithms so
//! date parsing, arithmetic, tick generation, and ISO formatting remain
//! deterministic, panic-free, and `wasm32-unknown-unknown` compatible with
//! zero external date/time crates.

/// Maximum allowed single task duration in days (~10 years).
pub const MAX_GANTT_DURATION_DAYS: f64 = 3_650.0;
/// Supported Gregorian year lower bound.
pub const MIN_GANTT_YEAR: i32 = 1900;
/// Supported Gregorian year upper bound.
pub const MAX_GANTT_YEAR: i32 = 2200;
/// Fallback epoch start date when a Gantt document specifies no explicit dates.
pub const DEFAULT_GANTT_START_DATE: CivilDate = CivilDate {
  year: 2026,
  month: 1,
  day: 1,
};

/// Proleptic Gregorian calendar date (`YYYY-MM-DD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CivilDate {
  pub year: i32,
  pub month: u8,
  pub day: u8,
}

impl CivilDate {
  /// Constructs a validated Gregorian calendar date.
  #[must_use]
  pub const fn new(year: i32, month: u8, day: u8) -> Option<Self> {
    if year < MIN_GANTT_YEAR || year > MAX_GANTT_YEAR || month < 1 || month > 12 || day < 1 {
      return None;
    }
    if day > days_in_month(year, month) {
      return None;
    }
    Some(Self { year, month, day })
  }

  /// Parses an ISO 8601 civil date (`YYYY-MM-DD`).
  #[must_use]
  pub fn parse_iso(raw: &str) -> Option<Self> {
    let trimmed = raw.trim();
    let mut parts = trimmed.split('-');
    let y_str = parts.next()?;
    let m_str = parts.next()?;
    let d_str = parts.next()?;
    if parts.next().is_some() || y_str.len() != 4 || m_str.len() != 2 || d_str.len() != 2 {
      return None;
    }
    if !y_str.bytes().all(|b| b.is_ascii_digit())
      || !m_str.bytes().all(|b| b.is_ascii_digit())
      || !d_str.bytes().all(|b| b.is_ascii_digit())
    {
      return None;
    }
    let year = y_str.parse::<i32>().ok()?;
    let month = m_str.parse::<u8>().ok()?;
    let day = d_str.parse::<u8>().ok()?;
    Self::new(year, month, day)
  }

  /// Converts this civil date to days since Unix epoch (`1970-01-01 = 0`).
  #[must_use]
  pub const fn to_epoch_days(self) -> i64 {
    let y = self.year as i64 - if self.month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = self.month as u64;
    let d = self.day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
  }

  /// Converts days since Unix epoch (`1970-01-01 = 0`) back to a Gregorian civil date.
  #[must_use]
  pub const fn from_epoch_days(z: i64) -> Self {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    Self {
      year,
      month: m as u8,
      day: d as u8,
    }
  }

  /// Returns day of week where `0 = Monday .. 6 = Sunday`.
  #[must_use]
  pub const fn weekday_mon0(self) -> u8 {
    // 1970-01-01 was a Thursday (index 3 in Mon=0..Sun=6).
    (self.to_epoch_days() + 3).rem_euclid(7) as u8
  }

  /// Returns `true` for Saturday or Sunday.
  #[must_use]
  pub const fn is_weekend(self) -> bool {
    self.weekday_mon0() >= 5
  }

  /// Formats as canonical ISO date `YYYY-MM-DD`.
  #[must_use]
  pub fn format_iso(self) -> String {
    format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
  }

  /// Short English month name (`Jan`..`Dec`).
  #[must_use]
  pub const fn month_short(self) -> &'static str {
    match self.month {
      1 => "Jan",
      2 => "Feb",
      3 => "Mar",
      4 => "Apr",
      5 => "May",
      6 => "Jun",
      7 => "Jul",
      8 => "Aug",
      9 => "Sep",
      10 => "Oct",
      11 => "Nov",
      12 => "Dec",
      _ => "Jan",
    }
  }

  /// Returns the 1-indexed calendar quarter (`1..=4`).
  #[must_use]
  pub const fn quarter(self) -> u8 {
    (self.month.saturating_sub(1) / 3) + 1
  }

  /// Returns the first day of the next calendar month.
  #[must_use]
  pub const fn next_month_start(self) -> Self {
    if self.month >= 12 {
      Self {
        year: self.year + 1,
        month: 1,
        day: 1,
      }
    } else {
      Self {
        year: self.year,
        month: self.month + 1,
        day: 1,
      }
    }
  }

  /// Returns the first day of the next calendar quarter (`Jan 1`, `Apr 1`, `Jul 1`, `Oct 1`).
  #[must_use]
  pub const fn next_quarter_start(self) -> Self {
    let q_start = ((self.month.saturating_sub(1) / 3) * 3) + 1;
    if q_start >= 10 {
      Self {
        year: self.year + 1,
        month: 1,
        day: 1,
      }
    } else {
      Self {
        year: self.year,
        month: q_start + 3,
        day: 1,
      }
    }
  }
}

/// Returns `true` if `year` is a Gregorian leap year.
#[must_use]
pub const fn is_leap_year(year: i32) -> bool {
  (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Returns the number of days in `(year, month)`.
#[must_use]
pub const fn days_in_month(year: i32, month: u8) -> u8 {
  match month {
    1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
    4 | 6 | 9 | 11 => 30,
    2 => {
      if is_leap_year(year) {
        29
      } else {
        28
      }
    }
    _ => 30,
  }
}

/// Parses a Gantt duration literal such as `"5d"`, `"2w"`, `"1m"`, `"12h"`, or `"0d"`
/// into a non-negative number of days (`<= MAX_GANTT_DURATION_DAYS`).
#[must_use]
pub fn parse_duration_days(raw: &str) -> Option<f64> {
  let trimmed = raw.trim();
  if trimmed.len() < 2 {
    return None;
  }
  let unit = trimmed.as_bytes().last().copied()?;
  let num_str = trimmed[..trimmed.len() - 1].trim();
  if num_str.is_empty() || num_str.starts_with('-') || num_str.starts_with('+') {
    return None;
  }
  let val = num_str.parse::<f64>().ok()?;
  if !val.is_finite() || val < 0.0 {
    return None;
  }
  let days = match unit {
    b'd' | b'D' => val,
    b'w' | b'W' => val * 7.0,
    b'm' | b'M' => val * 30.0,
    b'h' | b'H' => val / 24.0,
    _ => return None,
  };
  if !days.is_finite() || days > MAX_GANTT_DURATION_DAYS {
    return None;
  }
  Some(days)
}

/// Formats a day span nicely for compact bar captions (e.g. `14d`, `2w`, `0.5d`).
#[must_use]
pub fn format_duration_compact(days: f64) -> String {
  let rounded = (days * 10.0).round() / 10.0;
  if rounded <= 0.0 {
    "0d".to_owned()
  } else if (rounded - rounded.round()).abs() < 0.05 {
    let whole = rounded.round() as i64;
    if whole >= 14 && whole % 7 == 0 {
      format!("{}w", whole / 7)
    } else {
      format!("{whole}d")
    }
  } else {
    format!("{rounded:.1}d")
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn civil_date_parse_round_trip_and_leap_years() {
    assert!(CivilDate::parse_iso("2024-02-29").is_some());
    assert!(CivilDate::parse_iso("2026-02-29").is_none());
    assert!(CivilDate::parse_iso("2026-13-01").is_none());
    assert!(CivilDate::parse_iso("2026-1-5").is_none());
    assert!(CivilDate::parse_iso("not-a-date").is_none());

    for iso in [
      "1970-01-01",
      "2000-02-29",
      "2024-02-29",
      "2026-01-01",
      "2026-12-31",
      "2030-07-15",
    ] {
      let d = CivilDate::parse_iso(iso).expect("valid date");
      let days = d.to_epoch_days();
      assert_eq!(CivilDate::from_epoch_days(days), d);
      assert_eq!(d.format_iso(), iso);
    }

    // 1970-01-01 was Thursday (Mon=0 -> 3), 2026-01-05 is Monday (0), 2026-01-10 is Saturday (5).
    assert_eq!(CivilDate::new(1970, 1, 1).expect("d").weekday_mon0(), 3);
    assert_eq!(CivilDate::new(2026, 1, 5).expect("d").weekday_mon0(), 0);
    assert!(CivilDate::new(2026, 1, 10).expect("d").is_weekend());
    assert!(!CivilDate::new(2026, 1, 5).expect("d").is_weekend());
  }

  #[test]
  fn duration_parser_handles_units_and_rejects_invalid_bounds() {
    assert_eq!(parse_duration_days("0d"), Some(0.0));
    assert_eq!(parse_duration_days("14d"), Some(14.0));
    assert_eq!(parse_duration_days("2w"), Some(14.0));
    assert_eq!(parse_duration_days("1m"), Some(30.0));
    assert_eq!(parse_duration_days("12h"), Some(0.5));
    assert!(parse_duration_days("-3d").is_none());
    assert!(parse_duration_days("10y").is_none());
    assert!(parse_duration_days("9999d").is_none());
    assert!(parse_duration_days("abc").is_none());
    assert_eq!(format_duration_compact(14.0), "2w");
    assert_eq!(format_duration_compact(10.0), "10d");
  }
}
