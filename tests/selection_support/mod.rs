//! Explicit datatype selections built from shared XSD selectors.
use inference_engine::reasoning::LiteralRuleSelection;
use rdf_reasoning::{RdfSelectedDatatype, XsdDatatype};

/// Select every listed XSD datatype; `xsd:string` is mandatory and never listed.
pub fn selection(datatypes: &[XsdDatatype]) -> LiteralRuleSelection {
    datatypes
        .iter()
        .fold(LiteralRuleSelection::default(), |selection, datatype| {
            selection.with(RdfSelectedDatatype::from_xsd(*datatype).expect("selectable datatype"))
        })
}
