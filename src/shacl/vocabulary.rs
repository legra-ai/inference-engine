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
pub(super) const EXPRESSIONS: &str = "http://www.w3.org/ns/shacl-node-expr#";
macro_rules! shnex {
    ($name:literal) => {
        concat!("http://www.w3.org/ns/shacl-node-expr#", $name)
    };
}
pub(crate) const TYPE: &str = rdf!("type");
pub(crate) const FIRST: &str = rdf!("first");
pub(crate) const REST: &str = rdf!("rest");
pub(crate) const NIL: &str = rdf!("nil");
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
pub(crate) const XSD_BOOLEAN: &str = "http://www.w3.org/2001/XMLSchema#boolean";
pub(super) const XSD_DECIMAL: &str = "http://www.w3.org/2001/XMLSchema#decimal";
pub(super) const XSD_ANY_URI: &str = "http://www.w3.org/2001/XMLSchema#anyURI";

pub(crate) const NODE_SHAPE: &str = sh!("NodeShape");
pub(crate) const PROPERTY_SHAPE: &str = sh!("PropertyShape");
pub(crate) const SHAPE_CLASS: &str = sh!("ShapeClass");
pub(crate) const COMPONENT: &str = sh!("ConstraintComponent");
pub(crate) const TARGET_CLASS: &str = sh!("targetClass");
pub(crate) const PATH: &str = sh!("path");
pub(crate) const PROPERTY: &str = sh!("property");
pub(crate) const TARGET_NODE: &str = sh!("targetNode");
pub(crate) const DEACTIVATED: &str = sh!("deactivated");
pub(super) const SEVERITY: &str = sh!("severity");
pub(super) const MESSAGE: &str = sh!("message");
pub(super) const FLAGS: &str = sh!("flags");
pub(crate) const ENTAILMENT: &str = sh!("entailment");
/// The value of `sh:entailment` for all rules of the shapes graph.
pub(super) const RULES_ENTAILMENT: &str = sh!("RulesEntailment");

pub(crate) const RULE_CLASS: &str = sh!("Rule");
pub(crate) const SPARQL_RULE: &str = sh!("SPARQLRule");
pub(crate) const TRIPLE_RULE: &str = sh!("TripleRule");
pub(crate) const TEMPLATE: &str = sh!("SPARQLRuleTemplate");
pub(crate) const RULE_SET: &str = sh!("RuleSet");
/// Prefix declarations of these are for queries that name none.
pub(crate) const DECLARING: [&str; 4] = [
    "http://www.w3.org/2002/07/owl#Ontology",
    sh!("DataGraph"),
    sh!("ShapesGraph"),
    sh!("RulesGraph"),
];
pub(crate) const RULE: &str = sh!("rule");
pub(crate) const SPARQL: &str = sh!("sparql");
pub(super) const SPARQL_COMPONENT: &str = sh!("SPARQLConstraintComponent");
#[cfg(feature = "engine")]
pub(crate) const EXPRESSION: &str = sh!("expression");
#[cfg(feature = "engine")]
pub(super) const EXPRESSION_COMPONENT: &str = sh!("ExpressionConstraintComponent");
#[cfg(feature = "engine")]
pub(crate) const NODE_BY_EXPRESSION: &str = sh!("nodeByExpression");
#[cfg(feature = "engine")]
pub(super) const NODE_BY_EXPRESSION_COMPONENT: &str = sh!("NodeByExpressionConstraintComponent");
pub(super) const SELECT: &str = sh!("select");
pub(crate) const SPARQL_EXPR: &str = sh!("sparqlExpr");
pub(super) const ASK: &str = sh!("ask");
pub(crate) const NODE_VALIDATOR: &str = sh!("nodeValidator");
pub(crate) const PROPERTY_VALIDATOR: &str = sh!("propertyValidator");
pub(crate) const VALIDATOR: &str = sh!("validator");
pub(crate) const VALIDATORS: [&str; 3] = [NODE_VALIDATOR, PROPERTY_VALIDATOR, VALIDATOR];
pub(crate) const CONSTRUCT: &str = sh!("construct");
pub(super) const PREFIXES: &str = sh!("prefixes");
pub(crate) const DECLARE: &str = sh!("declare");
pub(crate) const PREFIX: &str = sh!("prefix");
pub(crate) const NAMESPACE: &str = sh!("namespace");
pub(crate) const IMPORTS: &str = "http://www.w3.org/2002/07/owl#imports";
pub(crate) const VERSION: &str = "http://www.w3.org/2002/07/owl#versionIRI";
pub(crate) const PARAMETER: &str = sh!("parameter");
pub(crate) const OPTIONAL: &str = sh!("optional");
pub(crate) const KEY_PARAMETER: &str = sh!("keyParameter");
pub(crate) const BODY: &str = sh!("bodyExpression");
pub(crate) const LIST_FUNCTION: &str = sh!("ListParameterExpressionFunction");
pub(crate) const NAMED_FUNCTION: &str = sh!("NamedParameterExpressionFunction");
pub(super) const ARG: &str = shnex!("arg");
pub(super) const LAYER: &str = sh!("layer");
pub(super) const ORDER: &str = sh!("order");
pub(super) const RUN_ONCE: &str = sh!("runOnce");
pub(crate) const CONDITION: &str = sh!("condition");
pub(crate) const EXPECTED: &str = sh!("expectedPredicate");
pub(crate) const TEMPORARY: &str = sh!("tempTriple");
/// What a triple rule has.
pub(crate) const SUBJECT: &str = sh!("subject");
pub(crate) const PREDICATE: &str = sh!("predicate");
pub(crate) const OBJECT: &str = sh!("object");
/// What a property shape can calculate.
pub(crate) const DERIVED: [&str; 2] = [sh!("values"), sh!("defaultValue")];

pub(super) const NODE: &str = sh!("node");
pub(super) const NOT: &str = sh!("not");
pub(crate) const AND: &str = sh!("and");
pub(crate) const OR: &str = sh!("or");
pub(crate) const XONE: &str = sh!("xone");
pub(super) const QUALIFIED: &str = sh!("qualifiedValueShape");
pub(super) const QUALIFIED_DISJOINT: &str = sh!("qualifiedValueShapesDisjoint");
pub(super) const QUALIFIED_MIN: &str = sh!("qualifiedMinCount");
pub(super) const QUALIFIED_MAX: &str = sh!("qualifiedMaxCount");
pub(crate) const LANGUAGE_IN: &str = sh!("languageIn");
pub(super) const UNIQUE_LANG: &str = sh!("uniqueLang");
pub(crate) const EQUALS: &str = sh!("equals");
pub(crate) const DISJOINT: &str = sh!("disjoint");
pub(crate) const LESS_THAN: &str = sh!("lessThan");
pub(crate) const LESS_THAN_OR_EQUALS: &str = sh!("lessThanOrEquals");
pub(crate) const SUBSET_OF: &str = sh!("subsetOf");
pub(super) const SINGLE_LINE: &str = sh!("singleLine");
pub(super) const MEMBER_SHAPE: &str = sh!("memberShape");
pub(super) const UNIQUE_MEMBERS: &str = sh!("uniqueMembers");
pub(super) const SOME_VALUE: &str = sh!("someValue");
/// What has a shape as its value: constraints, and what says which nodes a shape is for.
/// [`PROPERTY`] is apart.
pub(crate) const TO_SHAPE: [&str; 8] = [
    CONDITION,
    TARGET_WHERE,
    REIFIER_SHAPE,
    NODE,
    NOT,
    QUALIFIED,
    SOME_VALUE,
    MEMBER_SHAPE,
];
/// Constraints whose value is a list of shapes.
pub(crate) const TO_SHAPES: [&str; 3] = [AND, OR, XONE];
pub(crate) const UNIQUE_VALUES: &str = sh!("uniqueValuesFor");
pub(super) const REIFIER_SHAPE: &str = sh!("reifierShape");
pub(super) const REIFICATION_REQUIRED: &str = sh!("reificationRequired");
pub(crate) const CLOSED: &str = sh!("closed");
pub(crate) const BY_TYPES: &str = sh!("ByTypes");
pub(crate) const IGNORED: &str = sh!("ignoredProperties");

pub(super) const INVERSE: &str = sh!("inversePath");
pub(super) const ALTERNATIVE: &str = sh!("alternativePath");
pub(super) const ZERO_OR_MORE: &str = sh!("zeroOrMorePath");
pub(super) const ONE_OR_MORE: &str = sh!("oneOrMorePath");
pub(super) const ZERO_OR_ONE: &str = sh!("zeroOrOnePath");

/// What a path other than a property or a sequence has.
#[cfg(any(test, feature = "engine"))]
pub(crate) const PATH_KINDS: [&str; 5] =
    [INVERSE, ALTERNATIVE, ZERO_OR_MORE, ONE_OR_MORE, ZERO_OR_ONE];

/// The focus node in SHACL 1.0. SHACL 1.2 replaced it by `shnex:var`.
pub(super) const THIS: &str = sh!("this");
pub(super) const RESULT_ANNOTATION: &str = sh!("resultAnnotation");
pub(super) const VAR: &str = shnex!("var");
/// The variable of a constraint that has the value node.
pub(crate) const VALUE_NAME: &str = "value";
pub(super) const PATH_VALUES: &str = shnex!("pathValues");
pub(super) const FOCUS_NODE: &str = shnex!("focusNode");
pub(super) const EXISTS: &str = shnex!("exists");
pub(super) const IF: &str = shnex!("if");
pub(super) const THEN: &str = shnex!("then");
pub(super) const ELSE: &str = shnex!("else");
pub(super) const DISTINCT: &str = shnex!("distinct");
pub(super) const CONCAT: &str = shnex!("concat");
pub(super) const COUNT: &str = shnex!("count");
pub(super) const SUM: &str = shnex!("sum");
pub(super) const MIN: &str = shnex!("min");
pub(super) const MAX: &str = shnex!("max");
pub(super) const INSTANCES_OF: &str = shnex!("instancesOf");
pub(super) const HAS_RULE: &str = sh!("hasRule");
pub(super) const INCLUDES: &str = sh!("includesRuleSet");
pub(super) const PROCESSOR: &str = sh!("ruleProcessor");
pub(super) const SHAPE: &str = sh!("shape");
pub(super) const TARGET: &str = sh!("target");
pub(super) const TARGET_WHERE: &str = sh!("targetWhere");
/// Targets that are not supported yet for rules.
pub(super) const OTHER_TARGETS: [&str; 2] = [TARGET_WHERE, TARGET];

/// Predicates that make their subject a shape: targets and parameters that are supported.
pub(crate) const SUPPORTED: [&str; 57] = [
    "expression",
    "nodeByExpression",
    "values",
    "defaultValue",
    "sparql",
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
    "rule",
    "languageIn",
    "uniqueLang",
    "equals",
    "disjoint",
    "lessThan",
    "lessThanOrEquals",
    "not",
    "and",
    "or",
    "xone",
    "node",
    "qualifiedValueShape",
    "qualifiedValueShapesDisjoint",
    "qualifiedMinCount",
    "qualifiedMaxCount",
    "closed",
    "ignoredProperties",
    "singleLine",
    "subsetOf",
    "someValue",
    "rootClass",
    "memberShape",
    "minListLength",
    "maxListLength",
    "uniqueMembers",
    "reifierShape",
    "reificationRequired",
    "uniqueValuesFor",
    "targetWhere",
    "condition",
];
/// The same, but not supported yet. A shape that has one cannot be used.
pub(crate) const UNSUPPORTED: [&str; 2] = ["target", "js"];
/// What other things than shapes have: functions, types of targets, constraint components, rules,
/// node expressions, paths and libraries. It means nothing for a shape.
pub(crate) const ELSEWHERE: [&str; 41] = [
    "alternativePath",
    "annotationProperty",
    "annotationValue",
    "annotationVarName",
    "bodyExpression",
    "construct",
    "describe",
    "expectedPredicate",
    "filterShape",
    "hasRule",
    "includesRuleSet",
    "intersection",
    "inversePath",
    "jsFunctionName",
    "jsLibrary",
    "jsLibraryURL",
    "keyParameter",
    "labelTemplate",
    "layer",
    "minus",
    "namespace",
    "nodes",
    "nodeValidator",
    "object",
    "oneOrMorePath",
    "optional",
    "parameter",
    "predicate",
    "prefix",
    "propertyValidator",
    "resultAnnotation",
    "returnType",
    "ruleProcessor",
    "runOnce",
    "sparqlExpr",
    "subject",
    "union",
    "update",
    "validator",
    "zeroOrMorePath",
    "zeroOrOnePath",
];
/// Those that a search for shapes and rules has to follow.
#[cfg(feature = "engine")]
pub(crate) const OF_PARTS: [&str; 5] = [
    "parameter",
    "labelTemplate",
    "filterShape",
    "nodes",
    "construct",
];
/// What a SPARQL constraint has. A shape can be its own constraint.
pub(crate) const OF_QUERIES: [&str; 3] = ["select", "ask", "prefixes"];
/// Those that say what a shape is for and what it calculates, and declare no constraint.
pub(super) const NO_CONSTRAINTS: [&str; 8] = [
    "targetWhere",
    "condition",
    "targetClass",
    "targetNode",
    "targetObjectsOf",
    "targetSubjectsOf",
    "path",
    "rule",
];
/// What says something about a shape without an effect on the validation.
pub(super) const DESCRIPTIVE: [&str; 41] = [
    // A statement of the data, by which a node asks to be checked with a shape.
    "shape",
    "name",
    "description",
    "order",
    "group",
    "intent",
    "agentInstruction",
    "codeIdentifier",
    "codeType",
    "unit",
    "severity",
    "message",
    "deactivated",
    "shapesGraph",
    "suggestedShapesGraph",
    "declare",
    "entailment",
    // About graphs, nodes of the data and validation reports.
    "assignment",
    "conformanceDisallows",
    "conforms",
    "conformsToShapesGraph",
    "dataGraph",
    "detail",
    "focusNode",
    "formalized",
    "incomplete",
    "incompleteURIStart",
    "nodeAssignmentCount",
    "result",
    "resultMessage",
    "resultPath",
    "resultSeverity",
    "shapesGraphWellFormed",
    "sourceConstraint",
    "sourceConstraintComponent",
    "sourceRule",
    "sourceShape",
    "usedDataGraph",
    "usedRulesGraph",
    "usedShapesGraph",
    "value",
];

/// The name after the namespace of SHACL.
pub(crate) fn local(iri: &str) -> Option<&str> {
    iri.strip_prefix(SH)
}
/// Whether a version of SHACL has a property with this name.
#[cfg(feature = "engine")]
pub(super) fn is_known(name: &str) -> bool {
    let known = [
        &SUPPORTED[..],
        &UNSUPPORTED,
        &ELSEWHERE,
        &OF_QUERIES,
        &DESCRIPTIVE,
    ];
    known.iter().any(|names| names.contains(&name))
}
/// Whether an expression, or a path in one, has this property.
#[cfg(any(test, feature = "engine"))]
pub(crate) fn is_of_expression(iri: &str) -> bool {
    let functions = [shnex!(""), "http://www.w3.org/ns/sparql#"];
    functions.iter().any(|space| iri.starts_with(space))
        || PATH_KINDS.contains(&iri)
        || iri == SPARQL_EXPR
}
/// Whether the term is this IRI.
pub(super) fn is(term: &Term, iri: &str) -> bool {
    matches!(term, Term::Iri(known) if known.as_str() == iri)
}
