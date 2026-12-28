use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

pub const DAY: i64 = 24 * 60 * 60;

/// Seconds since 1970, written as `2026-12-26T11:46:48Z`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Time(pub i64);

impl Time {
    pub fn now() -> Self {
        Self(Timestamp::now().as_second())
    }

    /// Midnight UTC at the start of the same day.
    pub fn day(&self) -> Self {
        Self(self.0 - self.0.rem_euclid(DAY))
    }

    /// For file names, where Windows does not allow colons.
    pub fn compact(&self) -> String {
        self.to_string().replace(['-', ':'], "")
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let t = Timestamp::from_second(self.0).map_err(|_| fmt::Error)?;
        write!(f, "{}", t.strftime("%Y-%m-%dT%H:%M:%SZ"))
    }
}

impl FromStr for Time {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        const WANT: &str = "expected a time such as 2026-12-26T11:46:48Z";
        let t = Self(s.parse::<Timestamp>().map_err(|_| WANT)?.as_second());
        if t.0 < 0 || t.to_string() != s {
            return Err(WANT);
        }
        Ok(t)
    }
}

impl TryFrom<String> for Time {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<Time> for String {
    fn from(t: Time) -> String {
        t.to_string()
    }
}
