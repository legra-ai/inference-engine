//! What makes a run differ from every other one.
use chrono::{DateTime, SecondsFormat, Utc};
use iri_rfc3987::Iri;
use rdf_structural_model::{Literal, Term};
use std::{
    hash::{BuildHasher as _, RandomState},
    time::SystemTime,
};

pub(super) struct Origin {
    /// A random number, for what no other run may make.
    pub number: u128,
    /// The value of `NOW()` everywhere in the run.
    pub now: Option<Term>,
}
impl Origin {
    pub fn new(now: SystemTime) -> Self {
        let random = RandomState::new();
        let [high, low] = [0, 1].map(|half: u64| u128::from(random.hash_one(half)));
        Self {
            number: (high << 64) | low,
            now: Self::literal(now),
        }
    }
    fn literal(time: SystemTime) -> Option<Term> {
        const DATE_TIME: &str = "http://www.w3.org/2001/XMLSchema#dateTime";
        let text = DateTime::<Utc>::from(time).to_rfc3339_opts(SecondsFormat::Millis, true);
        let datatype = Iri::parse(DATE_TIME).ok()?.to_owned();
        Literal::typed(text, datatype).ok().map(Term::Literal)
    }
}
