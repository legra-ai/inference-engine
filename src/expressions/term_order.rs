//! One order for all terms.
use super::{
    number::{Decimal, Number},
    term_value::TermValue,
};
use crate::shacl::OrderedValue;
use num_bigint::{BigInt, Sign};
use rdf_structural_model::{Literal, Subject, Term};
use xsd_datatypes::XsdCalendarValue;

/// The place of a term among all terms, as bytes that are compared from the left. Different
/// terms have different ones.
///
/// SPARQL has blank nodes first, then IRIs, literals and triple terms, and compares numbers,
/// strings, booleans and times by `<` (15.1). It leaves the rest open. Here literals come in
/// this order: numbers with `NaN` as the last one, `xsd:string`, booleans, dates and times by
/// their datatype, durations, and all others by their text. A date or time without a time zone
/// counts as one in UTC, and of two durations the one with fewer months is the smaller one.
/// Terms with the same value, such as `1` and `1.0`, are in the order of their texts. Triple
/// terms are compared by subject, predicate and object, IRIs by their characters, and blank
/// nodes by the labels that the engine has for them.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct TermOrder(Vec<u8>);

impl TermOrder {
    pub fn of(term: &Term) -> Self {
        let mut order = Self(Vec::new());
        match term {
            Term::BlankNode(node) => order.kind(1).text(node.label()),
            Term::Iri(iri) => order.kind(2).text(iri.as_str()),
            Term::Literal(literal) => order.literal(literal),
            Term::Triple(triple) => {
                order.kind(10);
                order.part(&match triple.subject() {
                    Subject::Iri(iri) => Term::Iri(iri.clone()),
                    Subject::BlankNode(node) => Term::BlankNode(node.clone()),
                    Subject::Extension(never) => match *never {},
                });
                order.part(&Term::Iri(triple.predicate().clone()));
                order.part(triple.object());
            }
            Term::Extension(never) => match *never {},
        }
        order
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
    fn kind(&mut self, kind: u8) -> &mut Self {
        self.0.push(kind);
        self
    }
    fn text(&mut self, text: &str) {
        self.0.extend(text.as_bytes());
    }
    /// A term in another one. What follows it does not count before its end.
    fn part(&mut self, term: &Term) {
        for byte in Self::of(term).0 {
            self.0.push(byte);
            if byte == 0 {
                self.0.push(1);
            }
        }
        self.0.extend([0, 0]);
    }
    fn literal(&mut self, literal: &Literal) {
        match OrderedValue::of(&literal.as_ref()) {
            Some(OrderedValue::Number(_)) if let Some(number) = Self::number_of(literal) => {
                self.kind(3).number(&number);
            }
            Some(OrderedValue::Text(text)) => return self.kind(4).text(&text),
            Some(OrderedValue::Boolean(value)) => {
                self.kind(5).kind(u8::from(value));
            }
            Some(OrderedValue::Calendar(value)) => {
                self.kind(6).calendar(&value);
            }
            Some(OrderedValue::Duration(value)) => {
                self.kind(7).integer(value.months());
                match Self::seconds(value.lexical()) {
                    Some(seconds) => self.decimal(&seconds),
                    None => self.0.push(u8::MAX),
                }
            }
            _ => {
                self.kind(8);
            }
        }
        let metadata = literal.metadata();
        self.text(&format!("{} {metadata:?}", literal.lexical()));
    }
    fn number_of(literal: &Literal) -> Option<Number> {
        Term::Literal(literal.clone()).number()
    }
    fn number(&mut self, number: &Number) {
        // All values of the other types are decimals too, so that three numbers of three types
        // have one order.
        let floating = match number {
            Number::Integer(value) => return self.integer(value),
            Number::Decimal(value) => return self.decimal(value),
            Number::Float(value) => f64::from(*value),
            Number::Double(value) => *value,
        };
        match Decimal::of(floating) {
            Some(value) => self.decimal(&value),
            None if floating.is_nan() => self.0.push(u8::MAX),
            // A finite number that is too long is next to the infinite ones.
            None if floating > 0.0 => self.0.extend([4, u8::from(floating.is_infinite())]),
            None => self.0.extend([0, u8::from(floating.is_finite())]),
        }
    }
    fn integer(&mut self, value: &BigInt) {
        self.digits(value, 0);
    }
    fn decimal(&mut self, value: &Decimal) {
        let (coefficient, scale) = value.parts();
        self.digits(coefficient, scale);
    }
    /// The sign, how many digits stand before the point, and the digits without zeros at the
    /// end. For a number below 0 all this is reversed.
    fn digits(&mut self, coefficient: &BigInt, scale: u32) {
        let sign = coefficient.sign();
        let digits = coefficient.magnitude().to_string();
        let before = digits.len() as i64 - i64::from(scale);
        let mut bytes = Vec::from((before as u64 ^ 1 << 63).to_be_bytes());
        bytes.extend(digits.trim_end_matches('0').bytes());
        bytes.push(0);
        match sign {
            Sign::NoSign => self.0.push(2),
            Sign::Plus => {
                self.0.push(3);
                self.0.extend(bytes);
            }
            Sign::Minus => {
                self.0.push(1);
                self.0.extend(bytes.iter().map(|byte| !byte));
            }
        }
    }
    /// What a duration has besides its months.
    fn seconds(duration: &str) -> Option<Decimal> {
        let (sign, text) = match duration.strip_prefix('-') {
            Some(text) => ("-", text),
            None => ("", duration),
        };
        let (date, time) = text.split_once('T').unwrap_or((text, ""));
        let days = date.strip_suffix('D').map(|date| {
            let start = date.rfind(|c: char| !c.is_ascii_digit());
            (&date[start.map_or(0, |start| start + 1)..], 86_400)
        });
        let mut total = Decimal::parse("0")?;
        let mut rest = time;
        let mut parts = Vec::from_iter(days);
        for (unit, seconds) in [('H', 3600), ('M', 60), ('S', 1)] {
            if let Some((number, after)) = rest.split_once(unit) {
                parts.push((number, seconds));
                rest = after;
            }
        }
        for (number, seconds) in parts {
            let number = Decimal::parse(&format!("{sign}{number}"))?;
            total = total.plus(&number.times(&Decimal::from(BigInt::from(seconds)))?)?;
        }
        Some(total)
    }
    fn calendar(&mut self, value: &XsdCalendarValue) {
        let Some((kind, seconds)) = Instant::of(value) else {
            return self.0.push(u8::MAX);
        };
        self.kind(kind).decimal(&seconds);
    }
}

/// The time at which a date or time starts, in seconds. What it does not say is that of the
/// year 1972, as in XML Schema.
struct Instant;
impl Instant {
    /// With a number for its datatype.
    fn of(value: &XsdCalendarValue) -> Option<(u8, Decimal)> {
        use xsd_datatypes::XsdCalendarDatatype as Kind;
        let (text, zone) = Self::zone(value.lexical())?;
        let (kind, date, time) = match value.datatype() {
            Kind::DateTime | Kind::DateTimeStamp => {
                let (date, time) = text.split_once('T')?;
                (0, date.to_owned(), time)
            }
            Kind::Date => (1, text.to_owned(), ""),
            Kind::Time => (2, "1972-12-31".to_owned(), text),
            Kind::GYear => (3, format!("{text}-01-01"), ""),
            Kind::GYearMonth => (4, format!("{text}-01"), ""),
            Kind::GMonth => (5, format!("1972{}-01", text.strip_prefix('-')?), ""),
            Kind::GDay => (6, format!("1972-01{}", text.strip_prefix("--")?), ""),
            Kind::GMonthDay => (7, format!("1972{}", text.strip_prefix('-')?), ""),
        };
        let mut parts = date.rsplitn(3, '-');
        let (day, month, year) = (parts.next()?, parts.next()?, parts.next()?);
        let days = Self::days(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);
        let mut minutes: BigInt = days * 1440 - zone;
        let mut seconds = Decimal::parse("0")?;
        if !time.is_empty() {
            let mut parts = time.split(':');
            let hours = parts.next()?.parse::<i32>().ok()?;
            // 24:00:00 is the next day, but a time has no day: it is 00:00:00.
            let is_time = value.datatype() == Kind::Time;
            minutes += if is_time { hours % 24 } else { hours } * 60;
            minutes += parts.next()?.parse::<i32>().ok()?;
            seconds = Decimal::parse(parts.next()?)?;
        }
        let whole = Decimal::from(minutes * 60);
        Some((kind, whole.plus(&seconds)?))
    }
    /// The text without its time zone, and the minutes that the zone is ahead of UTC.
    fn zone(text: &str) -> Option<(&str, i32)> {
        if let Some(text) = text.strip_suffix('Z') {
            return Some((text, 0));
        }
        let place = text.len().saturating_sub(6);
        let Some((rest, zone)) = text.split_at_checked(place) else {
            return Some((text, 0));
        };
        let Some((hours, minutes)) = zone
            .split_once(':')
            .filter(|(hours, _)| hours.len() == 3 && hours.starts_with(['+', '-']))
        else {
            return Some((text, 0));
        };
        let sign = if hours.starts_with('-') { -1 } else { 1 };
        let hours: i32 = hours[1..].parse().ok()?;
        Some((rest, sign * (hours * 60 + minutes.parse::<i32>().ok()?)))
    }
    /// The days since the start of the year 0 of the Gregorian calendar.
    fn days(year: BigInt, month: u32, day: u32) -> BigInt {
        // A year that starts in March has its leap day at the end.
        let year = if month < 3 { year - 1 } else { year };
        let below = |years: u32| -> BigInt {
            let years = BigInt::from(years);
            let rest = ((&year % &years) + &years) % &years;
            (&year - rest) / years
        };
        let leaps = below(4) - below(100) + below(400);
        let months = (month + 9) % 12;
        &year * 365 + leaps + (153 * months + 2) / 5 + day
    }
}
