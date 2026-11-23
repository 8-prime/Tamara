//! Storage limitation policy for classrooms (Art. 5(1)(e) GDPR).
//!
//! A classroom's data is kept for a configurable number of months after the
//! end of its school year (31 July of the school year's end year) and is then
//! deleted automatically. The deletion date is the 1 August of the end year
//! plus the retention months. School years that cannot be parsed are never
//! deleted automatically; administrators see them in the retention overview.
//!
//! The policy is plain date arithmetic on UTC calendar days and needs neither
//! a database nor HTTP.

/// Days before the deletion date in which owners, editors and administrators
/// are warned. A classroom is also never deleted sooner than this many days
/// after it was created or after retention was introduced, so every deletion
/// is preceded by a visible warning.
pub(crate) const WARNING_DAYS: i64 = 60;
pub(crate) const DEFAULT_MONTHS: u32 = 12;
const MAX_MONTHS: u32 = 1200;
const SECONDS_PER_DAY: i64 = 86_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Retention {
    /// Months after the end of the school year; `0` disables automatic deletion.
    pub(crate) months: u32,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            months: DEFAULT_MONTHS,
        }
    }
}

/// A UTC calendar day, counted from 1970-01-01.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Day(i64);

impl Day {
    pub(crate) fn from_unix(seconds: i64) -> Self {
        Self(seconds.div_euclid(SECONDS_PER_DAY))
    }
    /// Converts a proleptic Gregorian date (Howard Hinnant's algorithm).
    pub(crate) fn from_civil(year: i64, month: u32, day: u32) -> Self {
        let year = if month <= 2 { year - 1 } else { year };
        let era = year.div_euclid(400);
        let year_of_era = year - era * 400;
        let month = i64::from(month);
        let day_of_year =
            (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        Self(era * 146_097 + day_of_era - 719_468)
    }
    fn civil(self) -> (i64, u32, u32) {
        let z = self.0 + 719_468;
        let era = z.div_euclid(146_097);
        let day_of_era = z - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let mp = (5 * day_of_year + 2) / 153;
        let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        (year, month, day)
    }
    pub(crate) fn add_days(self, days: i64) -> Self {
        Self(self.0 + days)
    }
}

impl std::fmt::Display for Day {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (year, month, day) = self.civil();
        write!(f, "{year:04}-{month:02}-{day:02}")
    }
}

/// Returns the calendar year in which the school year ends.
///
/// Accepted (after trimming, case-insensitive optional prefix "Schuljahr" or
/// "SJ"): `2025/26`, `2025/2026`, `2025-26`, `2025-2026` and `2025–26`, with
/// optional spaces around the separator. The end year must follow the start
/// year. Anything else, including a single year, is ambiguous and `None`.
pub(crate) fn school_year_end(value: &str) -> Option<i64> {
    let mut rest = value.trim();
    for prefix in ["schuljahr", "sj"] {
        if rest.len() >= prefix.len()
            && rest.is_char_boundary(prefix.len())
            && rest[..prefix.len()].eq_ignore_ascii_case(prefix)
        {
            rest = rest[prefix.len()..].trim_start_matches([' ', '.', ':']);
            break;
        }
    }
    let (start, end) = rest.split_once(['/', '-', '–'])?;
    let (start, end) = (start.trim(), end.trim());
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if start.len() != 4 || !digits(start) || !matches!(end.len(), 2 | 4) || !digits(end) {
        return None;
    }
    let start: i64 = start.parse().ok()?;
    if !(1900..=9998).contains(&start) {
        return None;
    }
    let following = start + 1;
    let matches = if end.len() == 2 {
        end.parse::<i64>().ok()? == following % 100
    } else {
        end.parse::<i64>().ok()? == following
    };
    matches.then_some(following)
}

/// A classroom's retention state on a given day.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Status {
    /// Automatic deletion is disabled by configuration.
    Disabled,
    /// The school year is not recognized; the class is never deleted automatically.
    Unrecognized,
    Scheduled {
        deletion_on: Day,
        /// Within [`WARNING_DAYS`] of the deletion date.
        warning: bool,
        /// The deletion date has been reached.
        due: bool,
    },
}

impl Retention {
    pub(crate) fn from_env() -> std::result::Result<Self, Box<dyn std::error::Error>> {
        match std::env::var("TAMARA_RETENTION_MONTHS") {
            Ok(value) => Self::parse(&value),
            Err(std::env::VarError::NotPresent) => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    pub(crate) fn parse(value: &str) -> std::result::Result<Self, Box<dyn std::error::Error>> {
        let months = value
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|m| *m <= MAX_MONTHS)
            .ok_or("TAMARA_RETENTION_MONTHS must be a whole number of months from 0 to 1200")?;
        Ok(Self { months })
    }

    pub(crate) fn enabled(self) -> bool {
        self.months > 0
    }

    /// `created_at` is the classroom's creation time and `since` the time
    /// retention was introduced (both Unix seconds); `today` is the UTC day.
    pub(crate) fn status(
        self,
        school_year: &str,
        created_at: i64,
        since: i64,
        today: Day,
    ) -> Status {
        if !self.enabled() {
            return Status::Disabled;
        }
        let Some(end_year) = school_year_end(school_year) else {
            return Status::Unrecognized;
        };
        // 1 August of the end year, i.e. the day after the school year ends.
        let month_index = end_year * 12 + 7 + i64::from(self.months);
        let scheduled = Day::from_civil(
            month_index.div_euclid(12),
            (month_index.rem_euclid(12) + 1) as u32,
            1,
        );
        let earliest = Day::from_unix(created_at.max(since)).add_days(WARNING_DAYS);
        let deletion_on = scheduled.max(earliest);
        Status::Scheduled {
            deletion_on,
            warning: today >= deletion_on.add_days(-WARNING_DAYS),
            due: today >= deletion_on,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(value: &str) -> Day {
        let (y, rest) = value.split_once('-').unwrap();
        let (m, d) = rest.split_once('-').unwrap();
        Day::from_civil(y.parse().unwrap(), m.parse().unwrap(), d.parse().unwrap())
    }

    #[test]
    fn days_round_trip_through_the_civil_calendar() {
        assert_eq!(Day::from_civil(1970, 1, 1), Day(0));
        assert_eq!(Day::from_unix(-1).to_string(), "1969-12-31");
        for text in ["2000-02-29", "2024-12-31", "2027-08-01", "2100-03-01"] {
            assert_eq!(day(text).to_string(), text);
        }
        assert_eq!(day("2024-02-28").add_days(1).to_string(), "2024-02-29");
        assert_eq!(Day::from_unix(1_798_761_599).to_string(), "2026-12-31");
    }

    #[test]
    fn school_years_parse_strictly() {
        for (input, end) in [
            ("2025/26", 2026),
            (" 2025 / 2026 ", 2026),
            ("2025-26", 2026),
            ("2025–26", 2026),
            ("Schuljahr 2025/26", 2026),
            ("SJ 2099/00", 2100),
            ("sj. 2025/26", 2026),
        ] {
            assert_eq!(school_year_end(input), Some(end), "{input}");
        }
        for input in [
            "",
            "2025",
            "25/26",
            "2025/27",
            "2025/2027",
            "2026/25",
            "2025/2",
            "Klasse 2025/26",
            "2025/26/27",
            "abcd/ef",
            "１２３４/35",
            "0999/00",
        ] {
            assert_eq!(school_year_end(input), None, "{input}");
        }
    }

    #[test]
    fn deletion_follows_the_end_of_the_school_year_and_warns_first() {
        let policy = Retention::default();
        let created = 1_600_000_000; // 2020-09-13
        let status = |year: &str, today: &str| policy.status(year, created, created, day(today));
        assert_eq!(
            status("2025/26", "2027-06-01"),
            Status::Scheduled {
                deletion_on: day("2027-08-01"),
                warning: false,
                due: false
            }
        );
        assert_eq!(
            status("2025/26", "2027-06-02"),
            Status::Scheduled {
                deletion_on: day("2027-08-01"),
                warning: true,
                due: false
            }
        );
        assert_eq!(
            status("2025/26", "2027-08-01"),
            Status::Scheduled {
                deletion_on: day("2027-08-01"),
                warning: true,
                due: true
            }
        );
        assert_eq!(status("2025", "2040-01-01"), Status::Unrecognized);
        assert_eq!(
            Retention { months: 0 }.status("2025/26", created, created, day("2040-01-01")),
            Status::Disabled
        );
        assert_eq!(
            Retention { months: 5 }.status("2025/26", created, created, day("2026-01-01")),
            Status::Scheduled {
                deletion_on: day("2027-01-01"),
                warning: false,
                due: false
            }
        );
    }

    #[test]
    fn recently_created_classes_and_new_deployments_get_a_warning_period() {
        let policy = Retention::default();
        let created = 1_798_761_600; // 2027-01-01, long after 2020/21 ended.
        let status = policy.status("2020/21", created, 0, day("2027-01-01"));
        assert_eq!(
            status,
            Status::Scheduled {
                deletion_on: day("2027-03-02"),
                warning: true,
                due: false
            }
        );
        // Retention introduced later than the class was created.
        let status = policy.status("2020/21", 0, created, day("2027-03-02"));
        assert_eq!(
            status,
            Status::Scheduled {
                deletion_on: day("2027-03-02"),
                warning: true,
                due: true
            }
        );
    }

    #[test]
    fn configuration_is_validated() {
        assert_eq!(Retention::parse(" 24 ").unwrap().months, 24);
        assert_eq!(Retention::parse("0").unwrap().months, 0);
        for invalid in ["", "-1", "1.5", "twelve", "1201"] {
            assert!(Retention::parse(invalid).is_err(), "{invalid}");
        }
    }
}
