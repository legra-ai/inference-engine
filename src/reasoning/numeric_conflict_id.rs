//! Selected numeric and XMLLiteral disjointness identities shared with `rdf-reasoning`.
use super::literal_selection::LiteralRuleSelection;
use datalog_structural_model::Rule;
use rdf_reasoning::{
    Rdf12Datatype, RdfNumericDatatypeConflictId, RdfNumericLiteralRuleId as N,
    RdfXmlLiteralRuleId as X,
};
use serde::{Deserialize, Serialize};

/// Exact selected disjointness pair, independent of RDF graph predicates.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum NumericDatatypeConflictId {
    /// A selected numeric datatype and a mandatory default datatype.
    Default {
        /// Explicitly selected numeric datatype.
        numeric: N,
        /// Mandatory default datatype disjoint from that numeric space.
        default: Rdf12Datatype,
    },
    /// Two selected numeric datatypes whose XSD value spaces are disjoint.
    Numeric(RdfNumericDatatypeConflictId),
    /// Selected `rdf:XMLLiteral` and a mandatory default datatype.
    XmlLiteralDefault {
        /// Explicitly selected XMLLiteral clause.
        xml_literal: X,
        /// Mandatory default datatype disjoint from the XMLLiteral space.
        default: Rdf12Datatype,
    },
    /// Selected `rdf:XMLLiteral` and a selected numeric datatype.
    XmlLiteralNumeric {
        /// Explicitly selected XMLLiteral clause.
        xml_literal: X,
        /// Explicitly selected numeric datatype disjoint from the XMLLiteral space.
        numeric: N,
    },
}
impl NumericDatatypeConflictId {
    /// Every pair whose datatypes are all selected, in canonical shared order.
    pub(super) fn selected(selection: LiteralRuleSelection) -> impl Iterator<Item = Self> {
        let defaults = selection.iter().flat_map(|numeric| {
            Rdf12Datatype::ALL.iter().map(move |default| Self::Default {
                numeric,
                default: *default,
            })
        });
        let numeric = RdfNumericDatatypeConflictId::ALL
            .into_iter()
            .filter(move |id| id.datatypes().into_iter().all(|d| selection.contains(d)))
            .map(Self::Numeric);
        let xml = selection
            .xml_literal()
            .into_iter()
            .flat_map(move |xml_literal| {
                let defaults =
                    Rdf12Datatype::ALL
                        .iter()
                        .map(move |default| Self::XmlLiteralDefault {
                            xml_literal,
                            default: *default,
                        });
                let numeric = selection
                    .iter()
                    .map(move |numeric| Self::XmlLiteralNumeric {
                        xml_literal,
                        numeric,
                    });
                defaults.chain(numeric)
            });
        defaults.chain(numeric).chain(xml)
    }
    /// Dedicated auxiliary diagnostic relation for this one shared definition.
    pub const fn witness_relation(self) -> &'static str {
        use N::{Decimal, Double, Float, Int, Integer};
        use Rdf12Datatype::{DirLangString, LangString, String};
        match self {
            Self::Numeric(id) => id.witness_relation(),
            Self::Default { numeric, default } => match (numeric, default) {
                (Integer, String) => "urn:inference-engine:conflict:integer:string",
                (Integer, LangString) => "urn:inference-engine:conflict:integer:lang-string",
                (Integer, DirLangString) => "urn:inference-engine:conflict:integer:dir-lang-string",
                (Decimal, String) => "urn:inference-engine:conflict:decimal:string",
                (Decimal, LangString) => "urn:inference-engine:conflict:decimal:lang-string",
                (Decimal, DirLangString) => "urn:inference-engine:conflict:decimal:dir-lang-string",
                (Float, String) => "urn:inference-engine:conflict:float:string",
                (Float, LangString) => "urn:inference-engine:conflict:float:lang-string",
                (Float, DirLangString) => "urn:inference-engine:conflict:float:dir-lang-string",
                (Double, String) => "urn:inference-engine:conflict:double:string",
                (Double, LangString) => "urn:inference-engine:conflict:double:lang-string",
                (Double, DirLangString) => "urn:inference-engine:conflict:double:dir-lang-string",
                (Int, String) => "urn:inference-engine:conflict:int:string",
                (Int, LangString) => "urn:inference-engine:conflict:int:lang-string",
                (Int, DirLangString) => "urn:inference-engine:conflict:int:dir-lang-string",
            },
            Self::XmlLiteralDefault { default, .. } => match default {
                String => "urn:inference-engine:conflict:xml-literal:string",
                LangString => "urn:inference-engine:conflict:xml-literal:lang-string",
                DirLangString => "urn:inference-engine:conflict:xml-literal:dir-lang-string",
            },
            Self::XmlLiteralNumeric { numeric, .. } => match numeric {
                Integer => "urn:inference-engine:conflict:xml-literal:integer",
                Decimal => "urn:inference-engine:conflict:xml-literal:decimal",
                Float => "urn:inference-engine:conflict:xml-literal:float",
                Double => "urn:inference-engine:conflict:xml-literal:double",
                Int => "urn:inference-engine:conflict:xml-literal:int",
            },
        }
    }
    /// The checked shared positive two-premise clause for this pair.
    pub(super) fn definition(self) -> Rule {
        match self {
            Self::Default { numeric, default } => {
                numeric.conflict_definition(default, self.witness_relation())
            }
            Self::Numeric(id) => id.definition(),
            Self::XmlLiteralDefault {
                xml_literal,
                default,
            } => xml_literal.conflict_definition(default, self.witness_relation()),
            Self::XmlLiteralNumeric {
                xml_literal,
                numeric,
            } => xml_literal.numeric_conflict_definition(numeric, self.witness_relation()),
        }
    }
}
