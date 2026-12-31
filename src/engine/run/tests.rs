//! What a run of an engine finds ready.
use super::{Engine, job};
use crate::{
    engine::{RuleSet, SameAs, thread},
    reasoning::{RuleBlock, program::COMPILED},
};
use iri_rfc3987::Iri;
use rdf_structural_model::{GraphName, Quad, Subject, Term, Triple};
use std::num::NonZeroUsize;
use tokio::sync::{mpsc, oneshot};

const SAME: &str = "http://www.w3.org/2002/07/owl#sameAs";
const SUBCLASS: &str = "http://www.w3.org/2000/01/rdf-schema#subClassOf";

fn statement(subject: &str, predicate: &str, object: &str) -> Quad {
    let iri = |text| Iri::<String>::from(Iri::parse(text).unwrap());
    let object = Term::Iri(iri(object));
    let triple = Triple::new(Subject::Iri(iri(subject)), iri(predicate), object);
    Quad::new(triple, GraphName::Default)
}
/// How many times a run compiles the rules of a selection. All of it is on one thread.
fn compiled(engine: &Engine, statements: Vec<Quad>) -> usize {
    let engine = engine.clone().workers(NonZeroUsize::MIN);
    let job = engine.job().ok().expect("the run can start");
    let (sender, received) = mpsc::channel(1);
    sender.try_send(statements).unwrap();
    drop(sender);
    let (outputs, mut results) = mpsc::channel(1000);
    let (_alive, left) = oneshot::channel();
    let channels = job::Channels {
        statements: received,
        outputs,
        left,
    };
    let run = move || {
        job.run(channels);
        COMPILED.get()
    };
    let thread = thread::for_run("counted").spawn(run).unwrap();
    let compiled = thread.join().unwrap();
    let ended = std::iter::from_fn(|| results.try_recv().ok()).any(
        |output| matches!(output, job::Output::End(job::Ended { result, .. }) if result.is_ok()),
    );
    assert!(ended);
    compiled
}

/// Preparing takes longer than everything else that a run does for a small graph.
#[test]
fn an_engine_compiles_the_built_in_rules_once() {
    let plain = || vec![statement("urn:a", SUBCLASS, "urn:b")];
    let equal = || vec![statement("urn:a", SAME, "urn:b")];
    let subclass = RuleSet::Block(RuleBlock::RdfsSubclass);
    for set in [RuleSet::Owl2Rl, RuleSet::Rdfs, subclass] {
        let engine = Engine::new().rule_sets([set]);
        assert!(compiled(&engine, plain()) > 0, "{set:?}");
        // The rules of equality are only prepared for data that needs them.
        compiled(&engine, equal());
        for again in [plain(), equal(), plain()] {
            assert_eq!(compiled(&engine, again), 0, "{set:?}");
        }
        let clone = engine.clone().same_as(SameAs::Expanded).include_axioms();
        assert_eq!(compiled(&clone, equal()), 0, "{set:?}");
        // Another one does not have them.
        let other = engine.clone().rule_sets([set]);
        assert!(compiled(&other, plain()) > 0, "{set:?}");
        assert_eq!(compiled(&engine, plain()), 0, "{set:?}");
    }
}
