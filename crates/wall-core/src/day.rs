//! A day, as it is in the name of a file.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Written as `2027-01-03`. An earlier one is less.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(try_from = "String", into = "String")]
pub struct Day {
    year: u16,
    month: u8,
    day: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoDay(String);

impl fmt::Display for NoDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "„{}“ nie je deň v tvare 2027-01-03", self.0)
    }
}

impl std::error::Error for NoDay {}

impl FromStr for Day {
    type Err = NoDay;

    fn from_str(text: &str) -> Result<Day, NoDay> {
        read(text).ok_or_else(|| NoDay(text.into()))
    }
}

impl Day {
    pub fn year(self) -> u16 {
        self.year
    }

    pub fn month(self) -> u8 {
        self.month
    }

    /// Of its month.
    pub fn day(self) -> u8 {
        self.day
    }

    /// 0 is Sunday.
    pub fn of_week(self) -> u8 {
        // By Sakamoto: January and February belong to the year before.
        const SHIFT: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let year = i32::from(self.year) - i32::from(self.month < 3);
        let shift = SHIFT[usize::from(self.month) - 1];
        (year + year / 4 - year / 100 + year / 400 + shift + i32::from(self.day)).rem_euclid(7)
            as u8
    }

    /// The weekly plan of the venue: Sunday and Thursday.
    pub fn has_service(self) -> bool {
        matches!(self.of_week(), 0 | 4)
    }

    /// This day when it is a Sunday, or else the next one.
    pub fn sunday(self) -> Day {
        let days = (7 - self.of_week()) % 7;
        (0..days).fold(self, |day, _| day.after())
    }

    /// The day that people most likely prepare: this one when it has a service, or else Sunday.
    pub fn to_prepare(self) -> Day {
        if self.has_service() {
            self
        } else {
            self.sunday()
        }
    }

    fn after(self) -> Day {
        let (Day { year, month, day }, last) = (self, days_of(self.year, self.month));
        let (year, month, day) = match (month, Some(day) == last) {
            (_, false) => (year, month, day + 1),
            (12, true) => (year + 1, 1, 1),
            (_, true) => (year, month + 1, 1),
        };
        Day { year, month, day }
    }
}

/// How many days a month has. None when there is no such month.
fn days_of(year: u16, month: u8) -> Option<u8> {
    let is_leap = year.is_multiple_of(if year.is_multiple_of(100) { 400 } else { 4 });
    match month {
        2 if is_leap => Some(29),
        2 => Some(28),
        4 | 6 | 9 | 11 => Some(30),
        1..=12 => Some(31),
        _ => None,
    }
}

impl TryFrom<String> for Day {
    type Error = NoDay;

    fn try_from(text: String) -> Result<Day, NoDay> {
        text.parse()
    }
}

impl From<Day> for String {
    fn from(day: Day) -> String {
        day.to_string()
    }
}

fn read(text: &str) -> Option<Day> {
    let mut parts = text.split('-');
    let mut part = |digits: usize| {
        let part = parts.next()?;
        let is_number = part.len() == digits && part.bytes().all(|b| b.is_ascii_digit());
        is_number.then(|| part.parse::<u16>().ok()).flatten()
    };
    let (year, month, day) = (part(4)?, part(2)? as u8, part(2)? as u8);
    let is_day = (1..=days_of(year, month)?).contains(&day) && parts.next().is_none();
    is_day.then_some(Day { year, month, day })
}

impl fmt::Display for Day {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}
