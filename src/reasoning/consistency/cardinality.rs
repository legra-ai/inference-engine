//! What a literal says as the maximum of a cardinality restriction.
use rdf_reasoning::{NumericIdentityPolicy, RdfSelectedDatatype, XsdDatatype};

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
    /// The value of a literal with this lexical form and datatype, as OWL 2 RL has it: a
    /// number of `xsd:float` or `xsd:double` is none of `xsd:integer`.
    #[must_use]
    pub fn of(lexical: &str, datatype: RdfSelectedDatatype) -> Self {
        Self::by_policy(lexical, datatype, NumericIdentityPolicy::XsdValueSpaces)
    }
    /// The same for a run in which `policy` says which numbers are equal. Only
    /// [`NumericIdentityPolicy::ExactNumber`] makes a difference: 1 is then 1 in every
    /// datatype.
    #[must_use]
    pub fn by_policy(
        lexical: &str,
        datatype: RdfSelectedDatatype,
        policy: NumericIdentityPolicy,
    ) -> Self {
        // `XsdStrict` compares the datatypes too, but a maximum can have any type of integer.
        let policy = match policy {
            NumericIdentityPolicy::ExactNumber => policy,
            _ => NumericIdentityPolicy::XsdValueSpaces,
        };
        let identity = |lexical, datatype: RdfSelectedDatatype| {
            let value = datatype.interpret(lexical).ok()?;
            Some(value.into_identity(datatype, policy))
        };
        let Some(value) = identity(lexical, datatype) else {
            return Self::Other;
        };
        let count = RdfSelectedDatatype::Xsd(XsdDatatype::NonNegativeInteger);
        let is = |number| identity(number, count).is_some_and(|number| number == value);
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
    use super::{
        Cardinality, NumericIdentityPolicy as Policy, RdfSelectedDatatype, XsdDatatype as D,
    };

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
    #[test]
    fn by_the_exact_number_the_datatype_makes_no_difference() {
        use Cardinality::{One, Other, Zero};
        for (lexical, datatype, exact, others) in [
            ("1", D::Integer, One, One),
            ("-0", D::Integer, Zero, Zero),
            ("1", D::Double, One, Other),
            ("10E-1", D::Float, One, Other),
            ("-0", D::Double, Zero, Other),
            ("1.5", D::Double, Other, Other),
            ("INF", D::Double, Other, Other),
            ("NaN", D::Float, Other, Other),
            ("1", D::Boolean, Other, Other),
            ("0", D::PositiveInteger, Other, Other),
        ] {
            let datatype = RdfSelectedDatatype::Xsd(datatype);
            for policy in Policy::ALL {
                let expected = if policy == Policy::ExactNumber {
                    exact
                } else {
                    others
                };
                let found = Cardinality::by_policy(lexical, datatype, policy);
                assert_eq!(found, expected, "{lexical} {datatype:?} {policy}");
            }
        }
    }
}
