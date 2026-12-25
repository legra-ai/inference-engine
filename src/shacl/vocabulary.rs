//! What the shapes graph can say, by what this version does with it.
use rdf_structural_model::Term;

pub(crate) const SH: &str = "http://www.w3.org/ns/shacl#";
macro_rules! rdf {
    ($name:literal) => {
        concat!("http://www.w3.org/1999/02/22-rdf-syntax-ns#", $name)
    };
}
macro_rules! rdfs {
    ($name:literal) => {
        concat!("http://www.w3.org/2000/01/rdf-schema#", $name)
    };
}
macro_rules! sh {
    ($name:literal) => {
        concat!("http://www.w3.org/ns/shacl#", $name)
    };
}
pub(crate) const TYPE: &str = rdf!("type");
pub(crate) const FIRST: &str = rdf!("first");
pub(crate) const REST: &str = rdf!("rest");
pub(super) const NIL: &str = rdf!("nil");
pub(crate) const REIFIES: &str = rdf!("reifies");
/// The datatypes that a message can have.
pub(super) const TEXTS: [&str; 4] = [
    XSD_STRING,
    rdf!("langString"),
    rdf!("dirLangString"),
    rdf!("HTML"),
];
pub(crate) const CLASS: &str = rdfs!("Class");
pub(crate) const SUBCLASS: &str = rdfs!("subClassOf");
pub(super) const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";
pub(super) const XSD_INTEGER: &str = "http://www.w3.org/2001/XMLSchema#integer";
pub(super) const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";

pub(crate) const NODE_SHAPE: &str = sh!("NodeShape");
pub(crate) const PROPERTY_SHAPE: &str = sh!("PropertyShape");
pub(crate) const SHAPE_CLASS: &str = sh!("ShapeClass");
pub(crate) const COMPONENT: &str = sh!("ConstraintComponent");
pub(super) const PATH: &str = sh!("path");
pub(crate) const SHAPES_GRAPH: &str = sh!("shapesGraph");
pub(crate) const IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";
pub(crate) const IN: &str = sh!("in");
pub(crate) const CLASSES: &str = sh!("class");
pub(crate) const DATATYPE: &str = sh!("datatype");
pub(crate) const NODE_KIND: &str = sh!("nodeKind");
pub(super) const PROPERTY: &str = sh!("property");
pub(super) const DEACTIVATED: &str = sh!("deactivated");
pub(super) const SEVERITY: &str = sh!("severity");
pub(super) const MESSAGE: &str = sh!("message");
pub(super) const FLAGS: &str = sh!("flags");
pub(super) const ENTAILMENT: &str = sh!("entailment");

/// Predicates that make their subject a shape: targets and parameters that are supported.
pub(crate) const SUPPORTED: [&str; 21] = [
    "targetClass",
    "targetNode",
    "targetObjectsOf",
    "targetSubjectsOf",
    "class",
    "datatype",
    "nodeKind",
    "minCount",
    "maxCount",
    "minExclusive",
    "minInclusive",
    "maxExclusive",
    "maxInclusive",
    "minLength",
    "maxLength",
    "pattern",
    "flags",
    "in",
    "hasValue",
    "property",
    "path",
];
/// The same, but not supported yet. A shape that has one is refused.
pub(crate) const UNSUPPORTED: [&str; 47] = [
    "targetWhere",
    "target",
    "condition",
    "values",
    "defaultValue",
    "singleLine",
    "languageIn",
    "uniqueLang",
    "memberShape",
    "minListLength",
    "maxListLength",
    "uniqueMembers",
    "equals",
    "disjoint",
    "subsetOf",
    "lessThan",
    "lessThanOrEquals",
    "not",
    "and",
    "or",
    "xone",
    "node",
    "nodeByExpression",
    "someValue",
    "qualifiedValueShape",
    "qualifiedValueShapesDisjoint",
    "qualifiedMinCount",
    "qualifiedMaxCount",
    "reifierShape",
    "reificationRequired",
    "closed",
    "ignoredProperties",
    "rootClass",
    "uniqueValuesFor",
    "sparql",
    "expression",
    "js",
    "rule",
    "parameter",
    "prefixes",
    "labelTemplate",
    "filterShape",
    "nodes",
    "select",
    "ask",
    "construct",
    "entailment",
];
/// What says something about a shape without an effect on the validation.
pub(super) const DESCRIPTIVE: [&str; 14] = [
    // A statement of the data, by which a node asks to be checked with a shape.
    "shape",
    "name",
    "description",
    "order",
    "group",
    "intent",
    "agentInstruction",
    "codeIdentifier",
    "severity",
    "message",
    "deactivated",
    "shapesGraph",
    "suggestedShapesGraph",
    "declare",
];

/// The name after the namespace of SHACL.
pub(crate) fn local(iri: &str) -> Option<&str> {
    iri.strip_prefix(SH)
}
/// Whether the term is this IRI.
pub(super) fn is(term: &Term, iri: &str) -> bool {
    matches!(term, Term::Iri(known) if known.as_str() == iri)
}
