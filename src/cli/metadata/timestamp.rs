use chrono::{DateTime, SecondsFormat, Utc};
use oxrdf::{Literal, vocab::xsd};
use std::time::SystemTime;

/// A point in time, written as an `xsd:dateTime` in UTC.
#[derive(Clone, Copy, Debug)]
pub(in crate::cli) struct Timestamp(SystemTime);
impl Timestamp {
    pub fn now() -> Self {
        Self(SystemTime::now())
    }
    pub fn literal(self) -> Literal {
        let time = DateTime::<Utc>::from(self.0);
        let text = time.to_rfc3339_opts(SecondsFormat::AutoSi, true);
        Literal::new_typed_literal(text, xsd::DATE_TIME)
    }
}
impl From<SystemTime> for Timestamp {
    fn from(time: SystemTime) -> Self {
        Self(time)
    }
}
