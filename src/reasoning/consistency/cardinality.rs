//! What a literal says as the maximum of a cardinality restriction.
use rdf_reasoning::{RdfSelectedDatatype, XsdDatatype};

/// The value of a literal as a maximum cardinality, as far as rules have to know it.
///
/// OWL 2 RL names the literal `"0"^^xsd:nonNegativeInteger`. A literal is what its value
/// is, so `"00"^^xsd:nonNegativeInteger` and `"0"^^xsd:integer` say the same.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cardinality {
    /// The number 0.
    Zero,
    /// The number 1.
    One,
    /// Another number, or a term that is none.
    Other,
    /// The store cannot tell.
    Unknown,
}
impl Cardinality {
    /// The value of a literal with this lexical form and datatype.
    #[must_use]
    pub fn of(lexical: &str, datatype: RdfSelectedDatatype) -> Self {
        let Ok(value) = datatype.interpret(lexical) else {
            return Self::Other;
        };
        let count = RdfSelectedDatatype::Xsd(XsdDatatype::NonNegativeInteger);
        let is = |number| count.interpret(number).is_ok_and(|number| number == value);
        if is("0") {
            Self::Zero
        } else if is("1") {
            Self::One
        } else {
            Self::Other
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Cardinality, RdfSelectedDatatype, XsdDatatype as D};

    #[test]
    fn numbers_are_values_and_not_spellings() {
        for (lexical, datatype) in [
            ("0", D::NonNegativeInteger),
            ("00", D::NonNegativeInteger),
            ("-0", D::NonNegativeInteger),
            ("0", D::Integer),
            ("+0", D::Int),
            ("0.0", D::Decimal),
        ] {
            let datatype = RdfSelectedDatatype::Xsd(datatype);
            assert_eq!(
                Cardinality::of(lexical, datatype),
                Cardinality::Zero,
                "{lexical:?}"
            );
        }
        for (lexical, datatype) in [("1", D::NonNegativeInteger), ("+01", D::Integer)] {
            let datatype = RdfSelectedDatatype::Xsd(datatype);
            assert_eq!(Cardinality::of(lexical, datatype), Cardinality::One);
        }
        for (lexical, datatype) in [
            ("2", D::NonNegativeInteger),
            ("", D::NonNegativeInteger),
            ("zero", D::Integer),
            // In RDF a lexical form with spaces is not valid.
            (" 0 ", D::Int),
            // Not in the datatype, so it has no value.
            ("0", D::PositiveInteger),
            // The numbers of xsd:float and xsd:double are values of their own.
            ("0", D::Double),
            ("0", D::Float),
        ] {
            let datatype = RdfSelectedDatatype::Xsd(datatype);
            assert_eq!(Cardinality::of(lexical, datatype), Cardinality::Other);
        }
    }
}
