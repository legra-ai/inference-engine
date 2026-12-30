//! Gives facts of the engine to the runner.
use owl2_conformance::conformance_core::product::{FactSink, SinkError};
use rdf_line_codec::{LineEncoder, RdfVersion, WriteError};
use rdf_structural_model::Quad;
use std::{error::Error, fmt, num::NonZeroUsize};

pub struct Sender<'a> {
    facts: &'a mut FactSink,
    encoder: LineEncoder,
}
impl<'a> Sender<'a> {
    pub fn new(facts: &'a mut FactSink) -> Self {
        Self {
            facts,
            encoder: LineEncoder::new(RdfVersion::V12, NonZeroUsize::MAX, 8),
        }
    }
    pub async fn send(&mut self, facts: &[Quad]) -> Result<(), NotTaken> {
        let mut lines = Vec::new();
        for fact in facts {
            let written = self.encoder.encode_nquad(fact, &mut lines);
            written.map_err(NotTaken::Write)?;
        }
        let taken = self.facts.send_all(lines.as_slice()).await;
        taken.map_err(NotTaken::Sink)
    }
}

/// Why the runner did not get a fact.
#[derive(Debug)]
pub enum NotTaken {
    Write(WriteError),
    Sink(SinkError),
}
impl fmt::Display for NotTaken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Write(error) => error.fmt(f),
            Self::Sink(error) => error.fmt(f),
        }
    }
}
impl Error for NotTaken {}
