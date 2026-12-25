//! The parts of dates and times.
use super::{
    number::Number,
    term_value::{Make, TermValue},
};
use num_bigint::BigInt;
use rdf_structural_model::Term;
use xsd_datatypes::XsdCalendarDatatype;

/// A value of `xsd:dateTime`, `xsd:date` or `xsd:time`, as far as it says something.
#[derive(Default)]
pub(super) struct Moment {
    pub year: Option<Number>,
    pub month: Option<Number>,
    pub day: Option<Number>,
    pub hours: Option<Number>,
    pub minutes: Option<Number>,
    pub seconds: Option<Number>,
    /// As it is written, such as `Z` or `-05:00`. Empty if there is none.
    pub zone: String,
}
impl Moment {
    pub fn of(term: &Term) -> Option<Self> {
        let literal = term.literal_value()?;
        let iri = literal.metadata().datatype().as_str();
        let (datatype, has_date, has_time) = match iri.strip_prefix(Self::XSD)? {
            "dateTime" => (XsdCalendarDatatype::DateTime, true, true),
            "dateTimeStamp" => (XsdCalendarDatatype::DateTimeStamp, true, true),
            "date" => (XsdCalendarDatatype::Date, true, false),
            "time" => (XsdCalendarDatatype::Time, false, true),
            _ => return None,
        };
        let text = literal.lexical();
        datatype.parse_lexical(text).ok()?;
        let (rest, zone) = Self::split_zone(text);
        let (date, time) = match (has_date, has_time) {
            (true, true) => rest.split_once('T')?,
            (true, false) => (rest, ""),
            _ => ("", rest),
        };
        let mut moment = Self {
            zone: zone.to_owned(),
            ..Self::default()
        };
        let is_midnight_after = time.starts_with("24");
        if has_time {
            let mut parts = time.split(':');
            let hours = if is_midnight_after {
                "0"
            } else {
                parts.clone().next()?
            };
            parts.next();
            moment.hours = Self::integer(hours);
            moment.minutes = Self::integer(parts.next()?);
            moment.seconds = Number::of(&format!("{}decimal", Self::XSD), parts.next()?);
        }
        if has_date {
            let mut parts = date.rsplitn(3, '-');
            let (day, month, year) = (parts.next()?, parts.next()?, parts.next()?);
            let mut date = Date {
                year: year.parse().ok()?,
                month: month.parse().ok()?,
                day: day.parse().ok()?,
            };
            if is_midnight_after {
                date = date.next();
            }
            moment.year = Some(date.year.into());
            moment.month = Some(u64::from(date.month).into());
            moment.day = Some(u64::from(date.day).into());
        }
        Some(moment)
    }
    const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

    fn integer(text: &str) -> Option<Number> {
        Number::of(&format!("{}integer", Self::XSD), text)
    }
    /// The text without the time zone, and that.
    fn split_zone(text: &str) -> (&str, &str) {
        if text.ends_with('Z') {
            return text.split_at(text.len() - 1);
        }
        let zone = text.len().saturating_sub(6);
        let is_zone = text.get(zone..).is_some_and(|zone| {
            zone.starts_with(['+', '-']) && zone.as_bytes().get(3) == Some(&b':')
        });
        // The end of a date, such as `-12-24`, has no colon.
        text.split_at(if is_zone { zone } else { text.len() })
    }
    /// The time zone as an `xsd:dayTimeDuration`.
    pub fn offset(&self) -> Option<Term> {
        let duration = |text| Make::typed(text, "http://www.w3.org/2001/XMLSchema#dayTimeDuration");
        if self.zone == "Z" {
            return duration("PT0S".to_owned());
        }
        let hours: u8 = self.zone.get(1..3)?.parse().ok()?;
        let minutes: u8 = self.zone.get(4..6)?.parse().ok()?;
        let sign = if self.zone.starts_with('-') { "-" } else { "" };
        duration(match (hours, minutes) {
            (0, 0) => "PT0S".to_owned(),
            (hours, 0) => format!("{sign}PT{hours}H"),
            (0, minutes) => format!("{sign}PT{minutes}M"),
            (hours, minutes) => format!("{sign}PT{hours}H{minutes}M"),
        })
    }
}
/// A day in the Gregorian calendar.
struct Date {
    year: BigInt,
    month: u8,
    day: u8,
}
impl Date {
    /// `24:00:00` is the start of the next day.
    fn next(mut self) -> Self {
        self.day += 1;
        if self.day > self.days() {
            (self.day, self.month) = (1, self.month + 1);
        }
        if self.month > 12 {
            (self.month, self.year) = (1, self.year + 1);
        }
        self
    }
    fn days(&self) -> u8 {
        let divides = |number: u32| &self.year % number == BigInt::ZERO;
        match self.month {
            2 if divides(4) && (!divides(100) || divides(400)) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        }
    }
}
