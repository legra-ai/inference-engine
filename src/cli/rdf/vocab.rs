//! Names that RDF and XML Schema define.
macro_rules! names {
    ($module:ident, $namespace:literal, $($name:ident = $local:literal),* $(,)?) => {
        pub(in crate::cli) mod $module {
            use crate::cli::rdf::NamedNode;
            $(pub const $name: NamedNode = NamedNode::known(concat!($namespace, $local));)*
        }
    };
}
names!(
    rdf,
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
    TYPE = "type"
);
names!(
    rdfs,
    "http://www.w3.org/2000/01/rdf-schema#",
    LABEL = "label",
    SUB_CLASS_OF = "subClassOf"
);
names!(
    xsd,
    "http://www.w3.org/2001/XMLSchema#",
    BOOLEAN = "boolean",
    DATE_TIME = "dateTime",
    HEX_BINARY = "hexBinary",
    NON_NEGATIVE_INTEGER = "nonNegativeInteger",
);
