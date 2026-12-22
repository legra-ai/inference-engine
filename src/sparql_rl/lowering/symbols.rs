use super::LoweringErrorReason;
use crate::sparql_rl::MatchedGraph;
use crate::sparql_syntax::{BlankNode, PredicatePattern, TermPattern, TriplePattern, Variable};
use datalog_structural_model::{
    Atom, ConstantSymbol, GroundAtom, GroundTerm, PredicateSymbol, Term, ValidationLimits,
    VariableSymbol,
};
use rdf_reasoning::TRIPLE_RELATION;
use rdf_structural_model::{BaseDirection, Literal, LiteralFacets};
use std::fmt::{self, Write};

/// The relation of the triples in the base graph, without data blocks and conclusions.
pub const BASE_TRIPLE_RELATION: &str = "urn:inference-engine:sparql-rl:base-triple";

const XSD_STRING: &str = "http://www.w3.org/2001/XMLSchema#string";

impl MatchedGraph {
    pub(super) fn relation(self) -> PredicateSymbol {
        PredicateSymbol::new(match self {
            Self::Everything => TRIPLE_RELATION,
            Self::Base => BASE_TRIPLE_RELATION,
        })
    }
}
impl From<&Variable> for VariableSymbol {
    fn from(variable: &Variable) -> Self {
        Self::new(variable.name())
    }
}
/// A blank node of a body is a variable. No variable of the text has such a name.
impl From<&BlankNode> for VariableSymbol {
    fn from(node: &BlankNode) -> Self {
        Self::new(node.symbol())
    }
}
impl BlankNode {
    fn symbol(&self) -> String {
        match self {
            Self::Labelled(label) => format!("_:{}", label.as_str()),
            // A label cannot contain this mark, so these stay apart.
            Self::Anonymous(number) => format!("_:#{number}"),
        }
    }
    /// The variable for the new blank node that this one stands for in a head. The body
    /// can use the same label for something else.
    pub(super) fn made(&self) -> VariableSymbol {
        VariableSymbol::new(format!("new{}", self.symbol()))
    }
}

/// A literal in canonical N-Triples.
pub(super) struct LiteralText<'a>(pub &'a Literal);
impl fmt::Display for LiteralText<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('"')?;
        for character in self.0.lexical().chars() {
            match character {
                '"' => f.write_str("\\\"")?,
                '\\' => f.write_str("\\\\")?,
                '\n' => f.write_str("\\n")?,
                '\r' => f.write_str("\\r")?,
                '\t' => f.write_str("\\t")?,
                '\u{8}' => f.write_str("\\b")?,
                '\u{C}' => f.write_str("\\f")?,
                '\0'..='\u{1F}' | '\u{7F}' => write!(f, "\\u{:04X}", u32::from(character))?,
                other => f.write_char(other)?,
            }
        }
        f.write_char('"')?;
        let metadata = self.0.metadata();
        match (metadata.facets(), metadata.datatype().as_str()) {
            (LiteralFacets::Language(language), _) => {
                write!(f, "@{}", language.as_str().to_ascii_lowercase())
            }
            (
                LiteralFacets::Directional {
                    language,
                    direction,
                },
                _,
            ) => {
                let direction = match direction {
                    BaseDirection::Ltr => "ltr",
                    BaseDirection::Rtl => "rtl",
                };
                write!(
                    f,
                    "@{}--{direction}",
                    language.as_str().to_ascii_lowercase()
                )
            }
            (LiteralFacets::None, XSD_STRING) => Ok(()),
            (LiteralFacets::None, datatype) => write!(f, "^^<{datatype}>"),
        }
    }
}
impl LiteralText<'_> {
    pub fn constant(&self) -> Term {
        Term::Constant(ConstantSymbol::new(self.to_string()))
    }
}

/// Turns the triples of patterns, templates and data into atoms.
pub(super) struct Atoms {
    relation: PredicateSymbol,
    blank_node: fn(&BlankNode) -> Term,
}
impl Atoms {
    /// For patterns, whose blank nodes are variables.
    pub fn pattern(graph: MatchedGraph) -> Self {
        Self {
            relation: graph.relation(),
            blank_node: |node| Term::Variable(node.into()),
        }
    }
    /// For heads, whose blank nodes are new each time.
    pub fn template() -> Self {
        Self {
            relation: MatchedGraph::Everything.relation(),
            blank_node: |node| Term::Variable(node.made()),
        }
    }
    /// For data blocks, whose blank nodes are always the same.
    fn data() -> Self {
        Self {
            relation: MatchedGraph::Everything.relation(),
            blank_node: |node| Term::Constant(ConstantSymbol::new(node.symbol())),
        }
    }
    pub fn fact(triple: &TriplePattern) -> Result<GroundAtom, LoweringErrorReason> {
        let atom = Self::data().atom(triple)?;
        Self::ground(atom)
    }
    fn ground(atom: Atom) -> Result<GroundAtom, LoweringErrorReason> {
        let args = atom.terms.into_iter().map(|term| match term {
            Term::TripleTerm(atom) => {
                Self::ground(*atom).map(|atom| GroundTerm::TripleTerm(Box::new(atom)))
            }
            Term::Constant(constant) => Ok(GroundTerm::Constant(constant)),
            Term::Variable(_) | Term::Skolem { .. } => Err(LoweringErrorReason::VariableInData),
        });
        Ok(GroundAtom {
            predicate: atom.predicate,
            args: args.collect::<Result<_, _>>()?,
        })
    }
    pub fn atom(&self, triple: &TriplePattern) -> Result<Atom, LoweringErrorReason> {
        self.nested(&self.relation, triple, 0)
    }
    fn nested(
        &self,
        relation: &PredicateSymbol,
        triple: &TriplePattern,
        depth: usize,
    ) -> Result<Atom, LoweringErrorReason> {
        let limit = ValidationLimits::STANDARD_TRIPLE_TERM_NESTING;
        if depth > limit {
            return Err(LoweringErrorReason::NestedTripleTerm { limit });
        }
        let predicate = match &triple.predicate {
            PredicatePattern::Variable(variable) => Term::Variable(variable.into()),
            PredicatePattern::Iri(iri) => Term::Constant(ConstantSymbol::new(iri.as_str())),
        };
        Ok(Atom {
            predicate: relation.clone(),
            terms: vec![
                self.term(&triple.subject, depth)?,
                predicate,
                self.term(&triple.object, depth)?,
            ],
        })
    }
    fn term(&self, term: &TermPattern, depth: usize) -> Result<Term, LoweringErrorReason> {
        Ok(match term {
            TermPattern::Variable(variable) => Term::Variable(variable.into()),
            TermPattern::Iri(iri) => Term::Constant(ConstantSymbol::new(iri.as_str())),
            TermPattern::Literal(literal) => LiteralText(literal).constant(),
            TermPattern::BlankNode(node) => (self.blank_node)(node),
            TermPattern::Triple(triple) => {
                // A triple term is a value and belongs to no graph.
                let relation = MatchedGraph::Everything.relation();
                Term::TripleTerm(Box::new(self.nested(&relation, triple, depth + 1)?))
            }
        })
    }
}
