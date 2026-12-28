//! Statements for the engine as a library.
use inference_engine::engine::StatementSource;
use rdf_line_codec::{LineSyntax, RdfVersion};
use rdf_structural_model::{GraphName, Quad, Subject, Term};
use std::convert::Infallible;

/// A small generator, so that each case can be run again by its number.
pub struct Choice(pub u64);
impl Choice {
    pub fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        usize::try_from((value ^ (value >> 31)) % end as u64).unwrap()
    }
    pub fn of<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        choices[self.below(choices.len())]
    }
}
/// Reads N-Quads, one statement on a line.
pub struct Reader(LineSyntax);
impl Reader {
    pub const SCOPE: &str = "urn:test:document";

    pub fn new() -> Self {
        let scope = iri_rfc3987::Iri::parse(Self::SCOPE).unwrap();
        Self(LineSyntax::new(scope.into(), RdfVersion::V12, 200))
    }
    pub fn term(&self, text: &str) -> Term {
        let term = self.0.parse_term(text.as_bytes());
        term.unwrap_or_else(|error| panic!("{text}: {error}"))
    }
    fn quad(&self, line: &str) -> Quad {
        let line = line.strip_suffix(" .").unwrap();
        let triple = |text: &str| self.0.parse_term(format!("<<( {text} )>>").as_bytes());
        let (term, graph) = match triple(line) {
            Ok(term) => (term, GraphName::Default),
            Err(_) => {
                let (start, graph) = line.rsplit_once(' ').unwrap();
                let graph = match Subject::try_from(self.term(graph)).unwrap() {
                    Subject::Iri(iri) => GraphName::Iri(iri),
                    Subject::BlankNode(node) => GraphName::BlankNode(node),
                    Subject::Extension(never) => match never {},
                };
                (triple(start).unwrap(), graph)
            }
        };
        let Term::Triple(triple) = term else {
            panic!("{line} is no statement");
        };
        Quad::new(*triple, graph)
    }
    pub fn quads(&self, text: &str) -> Vec<Quad> {
        text.lines().map(|line| self.quad(line)).collect()
    }
}

/// Gives as many statements at a time as a test wants.
pub struct Batches<'a> {
    quads: std::slice::Iter<'a, Quad>,
    size: usize,
}
impl<'a> Batches<'a> {
    pub fn new(quads: &'a [Quad], size: usize) -> Self {
        Self {
            quads: quads.iter(),
            size,
        }
    }
}
impl StatementSource for Batches<'_> {
    type Error = Infallible;
    async fn next(&mut self) -> Result<Option<Vec<Quad>>, Infallible> {
        // A source can also have nothing for now.
        tokio::task::yield_now().await;
        let next: Vec<_> = self.quads.by_ref().take(self.size).cloned().collect();
        Ok((!next.is_empty()).then_some(next))
    }
}
