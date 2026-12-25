//! `xsd:integer(...)` and the like.
use super::{
    function::Cast,
    number::Number,
    term_value::{Make, TermValue},
};
use rdf_structural_model::Term;

impl Cast {
    /// The datatype, without the namespace of XML Schema.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Decimal => "decimal",
            Self::Float => "float",
            Self::Double => "double",
            Self::DateTime => "dateTime",
            Self::String => "string",
        }
    }
    pub(super) fn of(self, term: &Term) -> Option<Term> {
        match self {
            Self::String => match term {
                Term::Iri(iri) => Some(Make::text(iri.as_str())),
                Term::Literal(literal) => Some(Make::text(literal.lexical())),
                _ => None,
            },
            Self::Boolean => match term.number() {
                Some(number) => Make::truth(number.is_true()),
                None => Make::truth(self.read(term)?.boolean()?),
            },
            Self::DateTime => Self::moment(term),
            Self::Integer | Self::Decimal | Self::Float | Self::Double => {
                let number = match term.boolean() {
                    Some(value) => Number::from(u64::from(value)),
                    None => match term.number() {
                        Some(number) => number,
                        None => self.read(term)?.number()?,
                    },
                };
                Make::number(&match self {
                    Self::Integer => number.as_integer()?,
                    Self::Decimal => number.as_decimal()?,
                    Self::Float => Number::Float(number.to_float()),
                    _ => Number::Double(number.to_double()),
                })
            }
        }
    }
    /// The text of a plain string as a literal of this datatype, which can be ill-typed.
    /// Other terms stay what they are.
    fn read(self, term: &Term) -> Option<Term> {
        match term.plain_text() {
            Some(text) => {
                let datatype = format!("http://www.w3.org/2001/XMLSchema#{}", self.name());
                // As XML Schema has it for every type but strings.
                let text = text.trim_matches([' ', '\t', '\n', '\r']);
                Make::typed(text.to_owned(), &datatype)
            }
            None => Some(term.clone()),
        }
    }
    fn moment(term: &Term) -> Option<Term> {
        let read = Self::DateTime.read(term)?;
        let literal = read.literal_value()?;
        let moment = super::moment::Moment::of(&read)?;
        let lexical = literal.lexical();
        let text = match (&moment.year, &moment.hours) {
            (Some(_), Some(_)) => lexical.to_owned(),
            (Some(_), None) => {
                let day = lexical.strip_suffix(moment.zone.as_str())?;
                format!("{day}T00:00:00{}", moment.zone)
            }
            _ => return None,
        };
        Make::typed(text, "http://www.w3.org/2001/XMLSchema#dateTime")
    }
}
