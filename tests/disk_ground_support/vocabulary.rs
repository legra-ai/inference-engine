use inference_engine::entailment::{EntailmentTerms, IriTermAccess};
use oxrdf::{BlankNode, GraphName, NamedNode, Quad, Term, Triple};
use rdf_reasoning::Rdf12Datatype;
use std::{io, num::NonZeroU32};

pub const SOURCE: &str = "urn:ground:source";
pub const POSITIVE: &str = "urn:ground:positive-target";
pub const NEGATIVE: &str = "urn:ground:negative-target";
pub const FOREIGN: &str = "urn:ground:unselected";
pub const PROJECTION: &str = "urn:projection:full-target";
pub const ORDINARY: &str = "urn:projection:ordinary-target";
pub const TRIPLE_TERM: &str = "urn:denotation:target";
pub const PROPERTY: &str = "urn:property:target";
pub const DATATYPES: [&str; 3] = [
    "urn:datatype:string",
    "urn:datatype:lang",
    "urn:datatype:dir",
];

pub struct Vocabulary {
    // bounded: exactly eighteen declared fixture terms, one triple-term level;
    // this is not a graph/dictionary hydration or a production adapter.
    terms: Vec<Term>,
}
impl Vocabulary {
    pub fn new() -> Self {
        let node = |name: &str| NamedNode::new(format!("urn:disk:{name}")).unwrap();
        let mut terms: Vec<Term> = vec![
            node("a").into(),
            node("p").into(),
            node("b").into(),
            node("s").into(),
            node("claims").into(),
            Triple::new(node("a"), node("p"), node("b")).into(),
            NamedNode::new("http://www.w3.org/2000/01/rdf-schema#domain")
                .unwrap()
                .into(),
            node("t").into(),
            BlankNode::new("target-shared").unwrap().into(),
            NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#type")
                .unwrap()
                .into(),
            NamedNode::new("http://www.w3.org/2000/01/rdf-schema#Proposition")
                .unwrap()
                .into(),
            Triple::new(node("b"), node("p"), node("a")).into(),
        ];
        // bounded: exactly the shared map's three default class IRIs, keys 13..=15.
        terms.extend(
            Rdf12Datatype::ALL
                .iter()
                .map(|d| NamedNode::new(d.iri()).unwrap().into()),
        );
        terms.push(
            NamedNode::new("http://www.w3.org/1999/02/22-rdf-syntax-ns#Property")
                .unwrap()
                .into(),
        );
        terms.push(Triple::new(node("a"), node("s"), node("b")).into());
        terms.push(
            NamedNode::new("http://www.w3.org/2000/01/rdf-schema#subClassOf")
                .unwrap()
                .into(),
        );
        Self { terms }
    }
    pub fn term(&self, key: u64) -> io::Result<&Term> {
        let index = usize::try_from(
            key.checked_sub(1)
                .ok_or_else(|| io::Error::other("zero fixture key"))?,
        )
        .map_err(io::Error::other)?;
        self.terms
            .get(index)
            .ok_or_else(|| io::Error::other("unknown disk fixture key"))
    }
    pub fn key(&self, term: &Term) -> io::Result<u64> {
        self.terms
            .iter()
            .position(|known| known == term)
            .map(|index| index as u64 + 1)
            .ok_or_else(|| io::Error::other("undeclared disk fixture term"))
    }
    pub fn quad(&self, triple: [u64; 3], graph: &str) -> io::Result<Quad> {
        Ok(Quad::new(
            oxrdf::NamedOrBlankNode::try_from(self.term(triple[0])?.clone())
                .map_err(io::Error::other)?,
            NamedNode::try_from(self.term(triple[1])?.clone()).map_err(io::Error::other)?,
            self.term(triple[2])?.clone(),
            GraphName::NamedNode(NamedNode::new(graph).map_err(io::Error::other)?),
        ))
    }
}
impl EntailmentTerms for Vocabulary {
    type Term = u64;
    type Error = io::Error;
    async fn is_blank(&self, term: &u64) -> io::Result<bool> {
        Ok(matches!(self.term(*term)?, Term::BlankNode(_)))
    }
    async fn triple_term(&self, term: &u64) -> io::Result<Option<[u64; 3]>> {
        self.term(*term)?;
        Ok(match *term {
            6 => Some([1, 2, 3]),
            12 => Some([3, 2, 1]),
            17 => Some([1, 4, 3]),
            _ => None,
        })
    }
    fn is_cancelled(&self) -> bool {
        false
    }
}
impl IriTermAccess for Vocabulary {
    type Iri<'a> = &'a str;
    async fn iri<'a>(&'a self, term: &'a u64, maximum: NonZeroU32) -> io::Result<Option<&'a str>> {
        let Term::NamedNode(node) = self.term(*term)? else {
            return Ok(None);
        };
        let iri = node.as_str();
        if iri.len() > maximum.get() as usize {
            return Err(io::Error::other("disk fixture IRI metadata limit exceeded"));
        }
        Ok(Some(iri))
    }
}
