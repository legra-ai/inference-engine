use datalog_structural_model::BindExpr;
use iri_rfc3987::Iri;

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// The functions of SPARQL that have the IRI of a datatype as their name.
#[derive(Clone, Copy, Debug)]
pub(super) enum Cast {
    Boolean,
    Double,
    Float,
    Decimal,
    Integer,
    DateTime,
    String,
}
impl Cast {
    pub fn named(name: &Iri<String>) -> Option<Self> {
        Some(match name.as_str().strip_prefix(XSD)? {
            "boolean" => Self::Boolean,
            "double" => Self::Double,
            "float" => Self::Float,
            "decimal" => Self::Decimal,
            "integer" => Self::Integer,
            "dateTime" => Self::DateTime,
            "string" => Self::String,
            _ => return None,
        })
    }
    pub fn of(self, value: BindExpr) -> BindExpr {
        let value = Box::new(value);
        match self {
            Self::Boolean => BindExpr::CastBoolean(value),
            Self::Double => BindExpr::CastDouble(value),
            Self::Float => BindExpr::CastFloat(value),
            Self::Decimal => BindExpr::CastDecimal(value),
            Self::Integer => BindExpr::CastInteger(value),
            Self::DateTime => BindExpr::CastDateTime(value),
            Self::String => BindExpr::CastString(value),
        }
    }
}
