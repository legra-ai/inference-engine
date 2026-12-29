//! What the terms of the input mean for shapes.
use crate::{
    engine::{
        id::{Id, TermClass},
        store::{EncodedTerm, Handle, texts::TextReader},
    },
    shacl::vocabulary as v,
};
use std::{collections::HashMap, io};

/// What a predicate means for shapes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Meaning {
    /// Its subject is a shape.
    MakesShape,
    /// It says something about a shape, or about one constraint.
    Describes,
    /// Another term of SHACL.
    Other,
    /// Its subject is a node expression or a path.
    Expresses,
    /// A term of RDF, RDFS or OWL that shapes are written with, or the body of a function.
    Structure,
    Nothing,
}
impl Meaning {
    const STRUCTURE: [&'static str; 8] = [
        v::TYPE,
        v::SUBCLASS,
        v::FIRST,
        v::REST,
        v::REIFIES,
        v::IMPORTS,
        v::VERSION,
        v::BODY,
    ];

    /// Of a term in N-Triples syntax.
    pub(super) fn of(text: &str) -> Self {
        let iri = text.trim_start_matches('<').trim_end_matches('>');
        if Self::STRUCTURE.contains(&iri) {
            return Self::Structure;
        }
        if v::is_of_expression(iri) {
            return Self::Expresses;
        }
        match v::local(iri) {
            None => Self::Nothing,
            // A node with a query is taken as a shape is, with all that it has.
            Some(name)
                if v::SUPPORTED.contains(&name)
                    || v::UNSUPPORTED.contains(&name)
                    || v::OF_PARTS.contains(&name)
                    || v::OF_QUERIES.contains(&name) =>
            {
                Self::MakesShape
            }
            Some("severity" | "message" | "deactivated") => Self::Describes,
            Some(_) => Self::Other,
        }
    }
}
/// Remembers what the predicates mean.
pub(super) struct Meanings {
    // bounded: `Meanings::MOST`.
    pub(super) known: HashMap<u64, Meaning>,
    pub(super) texts: TextReader,
}
impl Meanings {
    const MOST: usize = 64 * 1024;

    pub(super) async fn get(&mut self, predicate: u64) -> io::Result<Meaning> {
        if let Some(meaning) = self.known.get(&predicate) {
            return Ok(*meaning);
        }
        let meaning = Meaning::of(self.texts.get(Id::from_number(predicate)).await?);
        if self.known.len() < Self::MOST {
            self.known.insert(predicate, meaning);
        }
        Ok(meaning)
    }
}

/// The identifiers of the names that a search needs, as far as the input has them.
pub(super) struct Names {
    pub(super) known: HashMap<&'static str, u64>,
}
impl Names {
    const STRUCTURE: [&'static str; 9] = [
        v::CLOSED,
        v::BY_TYPES,
        v::TARGET_CLASS,
        v::TYPE,
        v::SUBCLASS,
        v::FIRST,
        v::REST,
        v::REIFIES,
        v::CLASS,
    ];
    /// The classes of what a shapes graph has, rules included.
    pub(super) const KINDS: [&'static str; 9] = [
        v::NODE_SHAPE,
        v::PROPERTY_SHAPE,
        v::SHAPE_CLASS,
        v::COMPONENT,
        v::RULE_CLASS,
        v::SPARQL_RULE,
        v::TRIPLE_RULE,
        v::TEMPLATE,
        v::RULE_SET,
    ];
    /// The kinds of them that are about rules.
    pub(super) const RULE_KINDS: [&'static str; 5] = [
        v::RULE_CLASS,
        v::SPARQL_RULE,
        v::TRIPLE_RULE,
        v::TEMPLATE,
        v::RULE_SET,
    ];
    /// What rules and queries need besides, wherever it is stated.
    pub(super) const DECLARATIONS: [&'static str; 6] = [
        v::ENTAILMENT,
        v::DECLARE,
        v::PREFIX,
        v::NAMESPACE,
        v::IMPORTS,
        v::VERSION,
    ];
    pub(super) const ABOUT_RULES: [&'static str; 5] =
        [v::RULE, v::PARAMETER, v::PATH, v::CONDITION, v::SPARQL];
    /// What functions have.
    const OF_FUNCTIONS: [&'static str; 5] = [
        v::BODY,
        v::LIST_FUNCTION,
        v::NAMED_FUNCTION,
        v::OPTIONAL,
        v::KEY_PARAMETER,
    ];
    /// The parts of a triple rule, each an expression.
    const OF_TRIPLES: [&'static str; 3] = [v::SUBJECT, v::PREDICATE, v::OBJECT];
    /// The parameters of shapes that can have a list, apart from those that are not supported.
    const LISTS: [&'static str; 11] = [
        v::UNIQUE_VALUES,
        "http://www.w3.org/ns/shacl#rootClass",
        "http://www.w3.org/ns/shacl#in",
        "http://www.w3.org/ns/shacl#class",
        "http://www.w3.org/ns/shacl#datatype",
        "http://www.w3.org/ns/shacl#nodeKind",
        v::AND,
        v::OR,
        v::XONE,
        v::LANGUAGE_IN,
        v::IGNORED,
    ];
    /// The properties of shapes that can have an expression in place of a term.
    pub(super) const CAN_CALCULATE: [&'static str; 4] = [
        v::TARGET_NODE,
        v::DEACTIVATED,
        v::EXPRESSION,
        v::NODE_BY_EXPRESSION,
    ];
    /// The parameters whose value is a path, and so can be a list.
    const PATHS: [&'static str; 6] = [
        v::PATH,
        v::SUBSET_OF,
        v::EQUALS,
        v::DISJOINT,
        v::LESS_THAN,
        v::LESS_THAN_OR_EQUALS,
    ];

    pub(super) async fn look_up(handle: &Handle) -> io::Result<Self> {
        let names = [
            &Self::STRUCTURE[..],
            &Self::KINDS,
            &Self::LISTS,
            &Self::DECLARATIONS,
            &Self::ABOUT_RULES,
            &Self::OF_TRIPLES,
            &Self::OF_FUNCTIONS,
            &Self::PATHS,
            &v::PATH_KINDS,
            &v::DERIVED,
            &Self::CAN_CALCULATE,
            &v::DECLARING,
            &v::TO_SHAPE,
            &v::TO_SHAPES,
            &[v::PROPERTY],
        ]
        .concat();
        let ids = Self::ids(handle, names.iter().map(|name| (*name).to_owned())).await?;
        let known = names.into_iter().zip(ids);
        let known = known.filter_map(|(name, id)| Some((name, id?.number())));
        Ok(Self {
            known: known.collect(),
        })
    }
    async fn ids(
        handle: &Handle,
        iris: impl Iterator<Item = String>,
    ) -> io::Result<Vec<Option<Id>>> {
        let mut batch = handle.batch();
        // A batch has a term once, and some names are asked for twice.
        // bounded: by the vocabulary.
        let mut places = Vec::new();
        for iri in iris {
            places.push(batch.encoded(&EncodedTerm::iri(&iri)?)? as usize);
        }
        let known = handle.0.lexicon.known(batch).await?;
        Ok(places.into_iter().map(|place| known[place]).collect())
    }
    pub(super) fn get(&self, iri: &str) -> Option<u64> {
        self.known.get(iri).copied()
    }
    /// The properties whose value can be a list, but for those of expressions.
    pub(super) fn with_lists(&self) -> impl Iterator<Item = u64> + '_ {
        let names = Self::LISTS.iter().chain(&Self::OF_TRIPLES);
        let names = names.chain(&Self::PATHS).chain(&v::PATH_KINDS);
        let names = names.chain(&v::DERIVED).chain(&Self::CAN_CALCULATE);
        let names = names.chain(&[v::BODY]);
        names.filter_map(|name| self.get(name))
    }
    /// Whether a statement has a path that is more than one property.
    pub(super) fn has_long_path(&self, [_, predicate, object]: [u64; 3]) -> bool {
        let mut names = Self::PATHS.iter();
        Id::from_number(object).class() == TermClass::Blank
            && names.any(|name| self.get(name) == Some(predicate))
    }
    pub(super) fn is_kind(&self, class: u64) -> bool {
        Self::KINDS.iter().any(|kind| self.get(kind) == Some(class))
    }
    /// Whether the input has a term that only shapes have.
    pub(super) async fn may_have_shapes(&self, handle: &Handle) -> io::Result<bool> {
        if Self::KINDS.iter().any(|kind| self.known.contains_key(kind)) {
            return Ok(true);
        }
        let names = v::SUPPORTED.iter().chain(&v::UNSUPPORTED);
        let names = names.chain(&v::OF_PARTS);
        let ids = Self::ids(handle, names.map(|name| format!("{}{name}", v::SH))).await?;
        Ok(ids.iter().any(Option::is_some))
    }
}
