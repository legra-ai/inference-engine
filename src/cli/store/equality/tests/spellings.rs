//! Literals with one value, whatever the hash and the memory are.
use super::super::Spellings;
use crate::cli::{
    args::Args,
    store::{EncodedTerm, Handle, Service},
};
use clap::Parser;
use oxrdf::{Literal, NamedNode, Term};
use rdf_reasoning::{NumericIdentityCase, NumericIdentityPolicy};
use std::collections::{BTreeMap, BTreeSet};

const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// A run whose input has these literals.
struct Input {
    _output: tempfile::TempDir,
    service: Service,
    storage: Handle,
    names: BTreeMap<u64, Literal>,
}
fn typed(datatype: &str, lexical: &str) -> Literal {
    Literal::new_typed_literal(lexical, NamedNode::new(datatype).unwrap())
}
fn xsd(datatype: &str, lexical: &str) -> Literal {
    typed(&format!("{XSD}{datatype}"), lexical)
}
impl Input {
    async fn new(literals: &[Literal], options: &[&str]) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let output = directory.path().join("out.nq");
        let command = ["inference-engine", "-o", output.to_str().unwrap()];
        let command = command.iter().chain(&["--rules", "rdfs,owl-equality"]);
        let args = Args::parse_from(command.chain(options));
        let (service, storage) = Service::start(&args).unwrap();
        let mut batch = storage.batch();
        for literal in literals {
            let iri = EncodedTerm::iri("urn:p").unwrap();
            let term = Term::from(literal.clone());
            let term = EncodedTerm::new(&term, args.term_limits()).unwrap();
            let [iri, term] = [iri, term].map(|term| batch.encoded(&term).unwrap());
            batch.state([iri, iri, term], None);
        }
        let (sender, batches) = tokio::sync::mpsc::channel(1);
        sender.send(tokio::spawn(async { batch })).await.unwrap();
        drop(sender);
        storage.load(batches).await.unwrap();
        let mut names = BTreeMap::new();
        for literal in literals {
            let term = Term::from(literal.clone());
            let term = EncodedTerm::new(&term, args.term_limits()).unwrap();
            let id = storage.resolve(term).await.unwrap();
            names.insert(id.number(), literal.clone());
        }
        Self {
            _output: directory,
            service,
            storage,
            names,
        }
    }
    /// The sets of literals with one value, and nothing about those that are alone.
    async fn classes(&self, fold: fn(u64) -> u64) -> BTreeSet<BTreeSet<String>> {
        let spellings = Spellings::new(&self.storage).with_fold(fold);
        let found = spellings.find().await.unwrap();
        let mut classes: BTreeMap<u64, BTreeSet<String>> = BTreeMap::new();
        let mut rows = found.literals.cursor();
        while let Some(rows) = rows.next().await.unwrap() {
            for [literal, first] in rows {
                assert!(first <= literal);
                let class = classes.entry(*first).or_default();
                class.insert(self.names[literal].to_string());
            }
        }
        assert_eq!(classes.len() as u64, found.values);
        classes.into_values().collect()
    }
    fn finish(self) {
        let Self {
            service, storage, ..
        } = self;
        drop(storage);
        service.join().unwrap();
    }
}
fn set(literals: &[Literal]) -> BTreeSet<String> {
    literals.iter().map(ToString::to_string).collect()
}

/// A hash only tells which literals to compare.
#[tokio::test]
async fn values_with_the_same_hash_stay_apart() {
    let numbers = |forms: [&str; 3]| forms.map(|form| xsd("integer", form));
    let mut literals = Vec::new();
    let mut expected = BTreeSet::new();
    for number in 1..40 {
        let class = numbers([
            &number.to_string(),
            &format!("0{number}"),
            &format!("+{number}"),
        ]);
        expected.insert(set(&class));
        literals.extend(class);
        // These are alone.
        literals.push(xsd("integer", &(number + 1000).to_string()));
    }
    for memory in [&[][..], &["--max-memory", "1"]] {
        let input = Input::new(&literals, memory).await;
        assert_eq!(input.classes(|hash| hash).await, expected);
        assert_eq!(input.classes(|_| 7).await, expected);
        assert_eq!(input.classes(|hash| hash % 3).await, expected);
        input.finish();
    }
}

/// Every way to write a number. The hash of a decimal number is made of its digits.
#[tokio::test]
async fn numbers_are_found_however_they_are_written() {
    let classes = [
        vec![
            xsd("integer", "0"),
            xsd("integer", "-0"),
            xsd("integer", "+000"),
            xsd("decimal", "0.0"),
            xsd("decimal", "-.0"),
            xsd("decimal", "0."),
        ],
        vec![
            xsd("integer", "-10"),
            xsd("integer", "-010"),
            xsd("decimal", "-10.0"),
            xsd("decimal", "-0010."),
        ],
        vec![
            xsd("decimal", "0.10"),
            xsd("decimal", ".1"),
            xsd("decimal", "+00.1"),
        ],
        vec![xsd("integer", "10"), xsd("byte", "+10")],
    ];
    // These are alone, also a number with white space, which is not valid in RDF.
    let alone = [
        xsd("integer", " 10"),
        xsd("integer", "1"),
        xsd("integer", "100"),
        xsd("decimal", ".01"),
    ];
    let literals: Vec<_> = classes.iter().flatten().chain(&alone).cloned().collect();
    let expected: BTreeSet<_> = classes.iter().map(|class| set(class)).collect();
    for policy in ["xsd-value-spaces", "exact-number"] {
        let input = Input::new(&literals, &["--numeric-identity", policy]).await;
        assert_eq!(input.classes(|hash| hash).await, expected, "{policy}");
        input.finish();
    }
}

/// The table of the shared crate, which every implementation of the policies runs.
#[tokio::test]
async fn numbers_are_equal_as_the_policy_says() {
    for policy in NumericIdentityPolicy::ALL {
        for case in NumericIdentityCase::ALL {
            let [left, right] = [case.left, case.right].map(|(d, form)| typed(d.iri(), form));
            if left == right {
                continue;
            }
            let options = ["--numeric-identity", policy.name()];
            let input = Input::new(&[left.clone(), right.clone()], &options).await;
            let found = input.classes(|hash| hash).await;
            assert_eq!(!found.is_empty(), case.is_same(policy), "{case:?} {policy}");
            input.finish();
        }
    }
}

/// These differ under every policy.
#[tokio::test]
async fn some_literals_are_only_equal_to_themselves() {
    let moment = |form| xsd("time", form);
    let pairs = [
        [moment("12:00:00Z"), moment("13:00:00+01:00")],
        [xsd("integer", "one"), xsd("integer", "+one")],
        [xsd("integer", "1.0"), xsd("integer", "1")],
        [typed("urn:length", "1"), typed("urn:length", "01")],
        [xsd("string", "1"), xsd("integer", "1")],
        [xsd("string", "a"), xsd("string", "a ")],
        [
            Literal::new_language_tagged_literal("a", "en").unwrap(),
            Literal::new_language_tagged_literal("a", "de").unwrap(),
        ],
        [
            Literal::new_simple_literal("a"),
            Literal::new_language_tagged_literal("a", "en").unwrap(),
        ],
    ];
    for policy in NumericIdentityPolicy::ALL {
        let options = ["--numeric-identity", policy.name()];
        for pair in &pairs {
            let input = Input::new(pair, &options).await;
            let found = input.classes(|hash| hash).await;
            assert!(found.is_empty(), "{pair:?} {policy}");
            input.finish();
        }
    }
}

/// An ignored datatype is as an unknown one.
#[tokio::test]
async fn literals_of_an_ignored_datatype_are_only_equal_to_themselves() {
    let literals = [xsd("integer", "1"), xsd("integer", "01")];
    let input = Input::new(&literals, &["--ignore-datatype", "xsd:integer"]).await;
    assert!(input.classes(|hash| hash).await.is_empty());
    input.finish();
}

/// Not only numbers have several spellings.
#[tokio::test]
async fn other_values_have_several_spellings_too() {
    let pairs = [
        [xsd("boolean", "true"), xsd("boolean", "1")],
        [xsd("hexBinary", "0fb7"), xsd("hexBinary", "0FB7")],
        [xsd("time", "12:00:00Z"), xsd("time", "12:00:00.0+00:00")],
        [xsd("string", "a b"), xsd("token", "a b")],
    ];
    for pair in pairs {
        let input = Input::new(&pair, &[]).await;
        let found = input.classes(|hash| hash).await;
        assert_eq!(found, [set(&pair)].into(), "{pair:?}");
        input.finish();
    }
}
