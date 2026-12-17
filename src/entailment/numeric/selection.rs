use super::NumericConfigurationError;
use crate::reasoning::LiteralRuleSelection;
use rdf_reasoning::{RdfNumericLiteralRuleId as N, RdfXmlLiteralRuleId as X};
use xsd_datatypes::XsdNumericDatatype as D;

/// A finite set of explicitly selected native datatype value operations.
///
/// Integer, decimal, float, double and int are implemented; int values are
/// integer values, so `"3"^^xsd:int` and `"3"^^xsd:integer` are equal.
/// `rdf:XMLLiteral` can be added with [`Self::with_xml_literal`]; its values are
/// normalized DOM fragments, disjoint from every numeric value. Selecting a
/// datatype adds its prescribed lexical-to-value mapping and value space to the
/// datatype map; encountering its IRI in a graph never selects it. Duplicates
/// are idempotent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NumericDatatypeSelection {
    rules: LiteralRuleSelection,
}
impl NumericDatatypeSelection {
    /// Select implemented operations; any other numeric datatype is refused.
    ///
    /// # Errors
    /// Returns the first datatype without a native value operation.
    pub fn try_new(datatypes: &[D]) -> Result<Self, NumericConfigurationError> {
        let mut rules = LiteralRuleSelection::default();
        for datatype in datatypes {
            let id = N::from_xsd_datatype(*datatype)
                .ok_or(NumericConfigurationError::UnsupportedDatatype(*datatype))?;
            rules = rules.with_numeric(id);
        }
        Ok(Self { rules })
    }
    /// Also select the `rdf:XMLLiteral` lexical-to-value mapping.
    #[must_use]
    pub const fn with_xml_literal(self, id: X) -> Self {
        Self {
            rules: self.rules.with_xml_literal(id),
        }
    }
    /// Whether this datatype's prescribed value mapping is selected.
    pub fn contains(self, datatype: D) -> bool {
        N::from_xsd_datatype(datatype).is_some_and(|id| self.rules.contains(id))
    }
    /// Whether the `rdf:XMLLiteral` value mapping is selected.
    pub const fn contains_xml_literal(self) -> bool {
        self.rules.xml_literal().is_some()
    }
    pub(crate) const fn rules(self) -> LiteralRuleSelection {
        self.rules
    }
}
