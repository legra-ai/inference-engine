use rdf_structural_model::Literal;
use std::cmp::Ordering;
use xsd_datatypes::{
    XsdBooleanValue, XsdCalendarDatatype, XsdCalendarValue, XsdDurationDatatype, XsdDurationValue,
    XsdNumericDatatype, XsdNumericValue,
};

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// The value of a literal that `<` of SPARQL can compare.
#[derive(Clone, Debug)]
pub(super) enum OrderedValue {
    Number(XsdNumericValue),
    Calendar(XsdCalendarValue),
    Duration(XsdDurationValue),
    Boolean(bool),
    Text(Box<str>),
}
impl OrderedValue {
    /// `None` for a literal that is not valid, or whose datatype has no order.
    pub fn of(literal: &Literal<&str>) -> Option<Self> {
        let (iri, lexical) = (literal.metadata().datatype().as_str(), literal.lexical());
        if let Ok(datatype) = XsdNumericDatatype::try_from_iri(iri) {
            let number = datatype.borrow_lexical(lexical).ok()?;
            return Some(Self::Number(number.value().clone()));
        }
        let name = iri.strip_prefix(XSD)?;
        if let Some(datatype) = Self::calendar(name) {
            return datatype.parse_lexical(lexical).ok().map(Self::Calendar);
        }
        let durations = [
            XsdDurationDatatype::Duration,
            XsdDurationDatatype::YearMonthDuration,
            XsdDurationDatatype::DayTimeDuration,
        ];
        if let Some(datatype) = durations.into_iter().find(|known| known.iri() == iri) {
            return datatype.parse_lexical(lexical).ok().map(Self::Duration);
        }
        match name {
            "string" => Some(Self::Text(lexical.into())),
            "boolean" => {
                let value = XsdBooleanValue::parse_lexical(lexical).ok()?;
                Some(Self::Boolean(value.value()))
            }
            _ => None,
        }
    }
    fn calendar(name: &str) -> Option<XsdCalendarDatatype> {
        Some(match name {
            "dateTime" => XsdCalendarDatatype::DateTime,
            "dateTimeStamp" => XsdCalendarDatatype::DateTimeStamp,
            "date" => XsdCalendarDatatype::Date,
            "time" => XsdCalendarDatatype::Time,
            "gYear" => XsdCalendarDatatype::GYear,
            "gYearMonth" => XsdCalendarDatatype::GYearMonth,
            "gMonth" => XsdCalendarDatatype::GMonth,
            "gDay" => XsdCalendarDatatype::GDay,
            "gMonthDay" => XsdCalendarDatatype::GMonthDay,
            _ => return None,
        })
    }
    /// `None` for values that have no order between them.
    pub fn compare(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.compare(b),
            (Self::Calendar(a), Self::Calendar(b)) => a.compare(b),
            (Self::Duration(a), Self::Duration(b)) => a.compare(b),
            (Self::Boolean(a), Self::Boolean(b)) => Some(a.cmp(b)),
            // The order of UTF-8 is that of the characters.
            (Self::Text(a), Self::Text(b)) => Some(a.cmp(b)),
            _ => None,
        }
    }
}
