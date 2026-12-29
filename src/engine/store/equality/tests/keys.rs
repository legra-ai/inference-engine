//! Members with the same key, however many values they share.
use super::super::{
    Edges,
    candidates::{Candidates, EdgeSession},
    keys::Keys,
    repair::conflict,
};
use crate::{
    engine::{
        Settings,
        delivery::Nowhere,
        id::Id,
        source::Store,
        store::{EncodedTerm, Handle, derive::environment},
        work::Work,
    },
    reasoning::{EqualityConflictReason, EqualityVocabulary},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const OWL: &str = "http://www.w3.org/2002/07/owl#";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

/// Numbers that look random, and are the same in every run.
struct Numbers(u64);
impl Numbers {
    fn below(&mut self, end: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(0x5851_f42d_4c95_7f2d)
            .wrapping_add(0x1405_7b7e_f767_814f);
        (self.0 >> 33) % end
    }
}
/// Keys of one class, and the values of its members.
#[derive(Default)]
struct Data {
    /// The properties of each key.
    keys: Vec<Vec<u64>>,
    /// A member, a property and a value.
    values: BTreeSet<[u64; 3]>,
    /// Members that are stated to be different, and to be equal.
    different: BTreeSet<[u64; 2]>,
    same: BTreeSet<[u64; 2]>,
    /// Whether the facts are read from the last to the first.
    backwards: bool,
}
/// How the search is done.
#[derive(Clone, Copy, Debug)]
struct Way {
    few: u64,
    least: u64,
    memory: Option<u64>,
    workers: usize,
}
impl Way {
    const USUAL: Self = Self {
        few: 1 << 12,
        least: 1 << 16,
        memory: None,
        workers: 2,
    };
    /// Only groups, as for every key that has few of them.
    const GROUPS: Self = Self {
        few: u64::MAX,
        ..Self::USUAL
    };
    /// Couples as soon as there are fewer of them.
    const COUPLES: Self = Self {
        few: 1,
        least: 0,
        ..Self::USUAL
    };
}
/// The pairs that a search found, each once for each key.
struct Found {
    /// The key of each pair.
    by_key: Vec<(usize, [u64; 2])>,
    pairs: Vec<[u64; 2]>,
    any: bool,
    work: u64,
    /// Keys whose members were compared as couples.
    changed: usize,
    judged: Judged,
}
/// What is left of the pairs, with those that facts state, where some terms are different.
struct Judged {
    /// Members that are equal in the end, in pairs that connect them.
    equal: Vec<[u64; 2]>,
    findings: Vec<Finding>,
}
/// A pair that was left out, the key that gives it unless a fact states it, and the two terms
/// that would be equal and are stated to be different.
#[derive(Debug)]
struct Finding {
    key: Option<usize>,
    pair: [u64; 2],
    different: [u64; 2],
}
/// The members of the terms.
struct Names(BTreeMap<u64, u64>);
impl Names {
    /// The smaller member first, whatever the order of the terms is.
    fn pair(&self, terms: [u64; 2]) -> [u64; 2] {
        let mut pair = terms.map(|term| self.0[&term]);
        pair.sort_unstable();
        pair
    }
}
impl Data {
    fn members(&self) -> BTreeSet<u64> {
        self.values.iter().map(|[member, ..]| *member).collect()
    }
    fn facts(&self) -> Vec<[String; 3]> {
        let mut facts = Vec::new();
        let mut add = |s: String, p: String, o: String| facts.push([s, p, o]);
        for (key, properties) in self.keys.iter().enumerate() {
            let cell = |place: usize| format!("urn:k{key}-{place}");
            add("urn:c".to_owned(), format!("{OWL}hasKey"), cell(0));
            for (place, property) in properties.iter().enumerate() {
                let rest = match place + 1 == properties.len() {
                    true => format!("{RDF}nil"),
                    false => cell(place + 1),
                };
                add(
                    cell(place),
                    format!("{RDF}first"),
                    format!("urn:p{property}"),
                );
                add(cell(place), format!("{RDF}rest"), rest);
            }
        }
        for member in self.members() {
            let class = "urn:c".to_owned();
            add(format!("urn:m{member}"), format!("{RDF}type"), class);
        }
        for [member, property, value] in &self.values {
            let value = format!("urn:v{value}");
            add(format!("urn:m{member}"), format!("urn:p{property}"), value);
        }
        for (pairs, name) in [(&self.different, "differentFrom"), (&self.same, "sameAs")] {
            for [a, b] in pairs {
                add(
                    format!("urn:m{a}"),
                    format!("{OWL}{name}"),
                    format!("urn:m{b}"),
                );
            }
        }
        if self.backwards {
            facts.reverse();
        }
        facts
    }
    async fn search(&self, way: Way, most_work: u64) -> Found {
        let settings = Settings {
            memory: way.memory,
            ..Settings::default()
        };
        let storage = Handle::open(settings, || Ok(Arc::new(Nowhere))).unwrap();
        let mut batch = storage.batch();
        for fact in self.facts() {
            let terms = fact.map(|iri| {
                let term = EncodedTerm::iri(&iri).unwrap();
                batch.encoded(&term).unwrap()
            });
            batch.state(terms, None);
        }
        let (sender, batches) = tokio::sync::mpsc::channel(1);
        sender.send(tokio::spawn(async { batch })).await.unwrap();
        drop(sender);
        storage.load(batches).await.unwrap();
        let number = async |iri: String| {
            let term = EncodedTerm::iri(&iri).unwrap();
            storage.resolve(term).await.unwrap().number()
        };
        let mut names = BTreeMap::new();
        for member in self.members() {
            names.insert(number(format!("urn:m{member}")).await, member);
        }
        let names = Names(names);
        let mut lists = BTreeMap::new();
        for key in 0..self.keys.len() {
            lists.insert(number(format!("urn:k{key}-0")).await, key);
        }
        let graph = storage.next_graph(None).await.unwrap().unwrap();
        let work = Arc::new(Work::new(u64::MAX));
        let mut store = Store::new(storage.clone(), graph, work);
        let vocabulary = EqualityVocabulary::resolve(&mut store, true).await.unwrap();
        let env = environment(way.workers, way.memory);
        let all = store.graph.current().runs();
        let candidates = Candidates {
            handle: storage.clone(),
            vocabulary,
            values: env.sort_few().finish().await.unwrap(),
            added: all.clone(),
            all,
        };
        let mut edges: EdgeSession = env.sort();
        let mut keys = Keys::new(&candidates).with_few(way.few, way.least);
        keys.most_work = most_work;
        let any = keys.find(&mut edges).await.unwrap();
        let edges = edges.finish().await.unwrap();
        let mut by_key = Vec::new();
        let mut rows = edges.cursor();
        while let Some(rows) = rows.next().await.unwrap() {
            by_key.extend(
                rows.iter()
                    .map(|[a, b, _, list, _]| (lists[list], names.pair([*a, *b]))),
            );
        }
        by_key.sort_unstable();
        // The facts beside the pairs, as `Candidates::find` adds them.
        let mut stated = env.sort();
        let same_as = vocabulary.same_as.number();
        for [a, b] in &self.same {
            let terms = [
                number(format!("urn:m{a}")).await,
                number(format!("urn:m{b}")).await,
            ];
            let [first, second] = [terms[0].min(terms[1]), terms[0].max(terms[1])];
            let row = [first, second, same_as, terms[1], terms[0]];
            stated.extend(&[row]).await.unwrap();
        }
        stated.push_run(edges);
        let edges = stated.finish().await.unwrap();
        let judged = Self::judge(&mut store, &candidates, &edges, (&names, &lists)).await;
        Found {
            pairs: by_key.iter().map(|(_, pair)| *pair).collect(),
            by_key,
            any,
            work: keys.work,
            changed: keys.changed,
            judged,
        }
    }
    async fn judge(
        store: &mut Store,
        candidates: &Candidates,
        edges: &Edges,
        (names, lists): (&Names, &BTreeMap<u64, usize>),
    ) -> Judged {
        let view = store.graph.current();
        let repaired = store.graph.classify(&view, candidates, edges).await;
        let repaired = repaired.unwrap();
        let (mut equal, mut findings) = (Vec::new(), Vec::new());
        let mut rows = repaired.renames.cursor();
        while let Some(rows) = rows.next().await.unwrap() {
            equal.extend(rows.iter().map(|pair| names.pair(*pair)));
        }
        let mut rows = repaired.conflicts.cursor();
        while let Some(rows) = rows.next().await.unwrap() {
            for row in rows {
                let found = conflict(*row, candidates.vocabulary.same_as);
                let EqualityConflictReason::DeclaredDifferent(different) = found.reason else {
                    panic!("only terms that are stated to be different are here");
                };
                findings.push(Finding {
                    key: lists.get(&found.statement[2].number()).copied(),
                    pair: names.pair(found.terms.map(Id::number)),
                    different: names.pair(different.map(Id::number)),
                });
            }
        }
        Judged { equal, findings }
    }
    /// Whether two members share a value of each property of one of the keys.
    fn have_one_key(&self, pair: [u64; 2]) -> bool {
        (0..self.keys.len()).any(|key| self.have_key(key, pair))
    }
    /// The condition of `prp-key`, word for word.
    fn have_key(&self, key: usize, [a, b]: [u64; 2]) -> bool {
        let of = |member, property| {
            let values = self
                .values
                .range([member, property, 0]..=[member, property, u64::MAX]);
            values.map(|[.., value]| *value).collect::<BTreeSet<_>>()
        };
        let shares = |property: &u64| !of(a, *property).is_disjoint(&of(b, *property));
        self.keys[key].iter().all(shares)
    }
    /// Pairs that the definition gives.
    fn expected(&self) -> Vec<[u64; 2]> {
        let members: Vec<_> = self.members().into_iter().collect();
        let pairs = members.iter().enumerate().flat_map(|(place, a)| {
            let others = members[place + 1..].iter();
            others.map(|b| [*a, *b])
        });
        pairs.filter(|pair| self.have_one_key(*pair)).collect()
    }
}
impl Data {
    /// Data that looks random, with several values for many properties.
    fn random(numbers: &mut Numbers, keys: u64) -> Self {
        let mut data = Self::default();
        let properties = 1 + numbers.below(5);
        for _ in 0..keys {
            let length = 1 + numbers.below(properties);
            data.keys
                .push((0..length).map(|_| numbers.below(properties)).collect());
        }
        let (members, domain) = (2 + numbers.below(14), 2 + numbers.below(5));
        for member in 0..members {
            for property in 0..properties {
                // Some have none.
                for _ in 0..numbers.below(5) {
                    data.values
                        .insert([member, property, numbers.below(domain)]);
                }
            }
        }
        data
    }
    /// Add a property before those of each key. All members share its values, and others that
    /// have no key have some of them, in ever different combinations. So the members of each key
    /// are compared as couples if [`Way::COUPLES`] says so, and the result stays the same.
    fn with_many_groups(mut self) -> Self {
        const PROPERTY: u64 = 1000;
        for key in &mut self.keys {
            key.splice(0..0, [PROPERTY; 3]);
        }
        for value in 0..8 {
            for member in self.members() {
                self.values.insert([member, PROPERTY, value]);
            }
        }
        for other in 0..8 {
            for value in (0..8).filter(|value| *value != other) {
                self.values.insert([PROPERTY + other, PROPERTY, value]);
            }
        }
        self
    }
    /// A pair of two of the members.
    fn some_pair(&self, numbers: &mut Numbers) -> Option<[u64; 2]> {
        let members: Vec<_> = self.members().into_iter().filter(|m| *m < 1000).collect();
        if members.is_empty() {
            return None;
        }
        let mut one = || members[numbers.below(members.len() as u64) as usize];
        let pair = [one(), one()];
        (pair[0] != pair[1]).then_some(pair)
    }
    /// Check that all that was concluded and reported follows from the facts.
    fn check(&self, found: &Found, note: &str) {
        for (key, pair) in &found.by_key {
            assert!(self.have_key(*key, *pair), "{note}");
        }
        let given: Vec<_> = found.pairs.iter().chain(&self.same).copied().collect();
        let connected = classes(&given);
        let equal = classes(&found.judged.equal);
        let name = |member| equal.get(&member).copied().unwrap_or(member);
        for [a, b] in &found.judged.equal {
            assert_eq!(connected[a], connected[b], "{note}");
        }
        for [a, b] in &self.different {
            assert_ne!(name(*a), name(*b), "{note}");
        }
        for finding in &found.judged.findings {
            let [a, b] = finding.pair;
            match finding.key {
                Some(key) => assert!(self.have_key(key, [a, b]), "{note}"),
                None => assert!(self.states(&self.same, [a, b]), "{note}"),
            }
            let [x, y] = finding.different;
            assert!(self.states(&self.different, [x, y]), "{note}");
            assert_eq!(connected[&a], connected[&x], "{note}");
            assert_eq!(connected[&a], connected[&y], "{note}");
        }
    }
    fn states(&self, facts: &BTreeSet<[u64; 2]>, [a, b]: [u64; 2]) -> bool {
        facts.contains(&[a, b]) || facts.contains(&[b, a])
    }
}
/// Each member with the smallest one that some pairs connect it to.
fn classes(pairs: &[[u64; 2]]) -> BTreeMap<u64, u64> {
    let mut classes: BTreeMap<u64, u64> = pairs.iter().flatten().map(|m| (*m, *m)).collect();
    loop {
        let mut changed = false;
        for [a, b] in pairs {
            let least = classes[a].min(classes[b]);
            changed |= classes.insert(*a, least) != Some(least);
            changed |= classes.insert(*b, least) != Some(least);
        }
        if !changed {
            return classes;
        }
    }
}

#[tokio::test]
async fn shared_values_do_not_multiply_the_work() {
    let mut data = Data {
        keys: vec![(0..26).collect()],
        ..Data::default()
    };
    for property in 0..26 {
        for member in [1, 2] {
            for value in [1, 2] {
                data.values
                    .insert([member, property, 10 * property + value]);
            }
        }
    }
    // Leaving out groups with the same members is enough here, without comparing couples.
    let merged = Way {
        least: u64::MAX,
        ..Way::USUAL
    };
    for way in [Way::USUAL, merged] {
        let found = data.search(way, 1 << 20).await;
        assert_eq!(found.changed, 0, "{way:?}");
        assert_eq!(found.pairs, [[1, 2]], "{way:?}");
    }
}

/// Only the groups of a key with many more rows are looked at again. Those of the other keys
/// go on as they are.
#[tokio::test]
async fn a_key_that_grows_leaves_the_others_alone() {
    let mut data = Data {
        keys: vec![
            (100..126).collect(),
            (0..26).collect(),
            (200..226).collect(),
        ],
        ..Data::default()
    };
    for place in 0..26 {
        for member in [1, 2] {
            for value in [1, 2] {
                data.values.insert([member, place, value]);
            }
        }
        for (first, members) in [(100, [3, 4]), (200, [5, 6])] {
            for member in members {
                data.values.insert([member, first + place, 1]);
            }
        }
    }
    for least in [0, Way::USUAL.least] {
        let way = Way {
            few: 1,
            least,
            ..Way::USUAL
        };
        let found = data.search(way, 1 << 20).await;
        assert_eq!(
            found.by_key,
            [(0, [3, 4]), (1, [1, 2]), (2, [5, 6])],
            "{way:?}"
        );
    }
}

/// Members that lack one of the two values of a property in turn, so there are ever more
/// different groups. There are only 780 couples.
fn ever_different() -> Data {
    let mut data = Data {
        keys: vec![(0..40).collect()],
        ..Data::default()
    };
    for property in 0..40 {
        for member in 0..40 {
            for value in 0..2 {
                if member != property && member != (property + 1) % 40 || value == member % 2 {
                    data.values.insert([member, property, value]);
                }
            }
        }
    }
    data
}

/// The memory, the workers, the order of the facts and other keys do not matter.
#[tokio::test]
async fn only_the_data_decides_to_compare_couples() {
    let mut data = ever_different();
    let expected = data.expected();
    let mut work = BTreeSet::new();
    let limits = [
        (None, 2),
        (Some(1 << 20), 1),
        (Some(1 << 20), 7),
        (Some(1 << 24), 3),
    ];
    for (memory, workers) in limits {
        for backwards in [false, true] {
            data.backwards = backwards;
            let way = Way {
                memory,
                workers,
                ..Way::USUAL
            };
            let found = data.search(way, 1 << 22).await;
            assert_eq!(found.changed, 1, "{way:?}");
            // Groups only give the pairs with the smallest member.
            assert_eq!(found.pairs, expected, "{way:?}");
            // Which member of a couple is the first one depends on the order.
            work.extend((!backwards).then_some(found.work));
        }
    }
    assert_eq!(work.len(), 1, "{work:?}");
    // A key of which the rows do not multiply, and one of which they do.
    data.keys.extend([vec![0], (0..30).rev().collect()]);
    let found = data.search(Way::USUAL, 1 << 24).await;
    let first = found.by_key.iter().filter(|(key, _)| *key == 0);
    let first: Vec<_> = first.map(|(_, pair)| *pair).collect();
    assert_eq!(first, expected);
}

/// All three members have the same key, and 0 is stated to be different from the others. Any
/// value that 1 and 2 share is one of 0 too, so groups only compare them with 0.
#[tokio::test]
async fn couples_can_find_more_than_groups_beside_a_contradiction() {
    let values = [[0, 7], [0, 8], [0, 9], [1, 7], [1, 8], [2, 7], [2, 9]];
    let data = Data {
        keys: vec![vec![0; 4]],
        values: values.map(|[member, value]| [member, 0, value]).into(),
        different: [[0, 1], [0, 2]].into(),
        ..Data::default()
    };
    // `prp-key` gives all three pairs, and `eq-diff1` forbids two of them.
    assert_eq!(data.expected(), [[0, 1], [0, 2], [1, 2]]);
    let groups = data.search(Way::GROUPS, u64::MAX).await;
    data.check(&groups, "groups");
    assert_eq!(groups.pairs, [[0, 1], [0, 2]]);
    assert!(groups.judged.equal.is_empty());
    let couples = data.search(Way::COUPLES, u64::MAX).await;
    data.check(&couples, "couples");
    assert_eq!([groups.changed, couples.changed], [0, 1]);
    assert_eq!(couples.pairs, [[0, 1], [0, 2], [1, 2]]);
    assert_eq!(couples.judged.equal, [[1, 2]]);
    for found in [groups, couples] {
        let findings = found.judged.findings.iter();
        let findings: Vec<_> = findings.map(|found| (found.key, found.pair)).collect();
        assert_eq!(findings, [(Some(0), [0, 1]), (Some(0), [0, 2])]);
    }
}

/// With one key, a contradiction that groups report is reported for that key by couples too.
/// Without a contradiction the members that are equal are the same.
#[tokio::test]
async fn couples_never_lose_a_contradiction_of_a_key() {
    let mut numbers = Numbers(5);
    let (mut reported, mut sound) = (0, 0);
    for case in 0..150 {
        let mut data = Data::random(&mut numbers, 1).with_many_groups();
        for _ in 0..numbers.below(4) {
            let pair = data.some_pair(&mut numbers);
            data.different.extend(pair);
        }
        for _ in 0..numbers.below(3) {
            let pair = data.some_pair(&mut numbers);
            data.same.extend(pair);
        }
        let groups = data.search(Way::GROUPS, u64::MAX).await;
        let couples = data.search(Way::COUPLES, u64::MAX).await;
        for found in [&groups, &couples] {
            data.check(found, &format!("{case}"));
        }
        let of_key = |found: &Found| {
            found
                .judged
                .findings
                .iter()
                .any(|found| found.key == Some(0))
        };
        assert_eq!([groups.changed, couples.changed], [0, 1], "{case}");
        assert_eq!(of_key(&groups), of_key(&couples), "{case}");
        let [any, still] = [&groups, &couples].map(|found| !found.judged.findings.is_empty());
        assert_eq!(any, still, "{case}");
        if any {
            reported += 1;
        } else {
            sound += 1;
            let [groups, couples] = [groups, couples].map(|found| classes(&found.judged.equal));
            assert_eq!(groups, couples, "{case}");
        }
    }
    assert!(reported > 25 && sound > 25, "{reported} {sound}");
}

/// Two keys beside a contradiction, of one million random cases.
struct Beside {
    /// The key because of which couples report nothing.
    lost: usize,
    /// The values of the members for each key: a word for each member, with its digits for each
    /// property between slashes.
    values: [&'static str; 2],
    same: &'static [[u64; 2]],
    different: &'static [[u64; 2]],
}
impl Beside {
    fn data(&self) -> Data {
        let mut data = Data {
            same: self.same.iter().copied().collect(),
            different: self.different.iter().copied().collect(),
            ..Data::default()
        };
        for (key, members) in (0..).zip(self.values) {
            let mut properties = BTreeSet::new();
            for (member, values) in (0..).zip(members.split(' ')) {
                for (place, values) in (0..).zip(values.split('/')) {
                    let property = 10 * key + place;
                    properties.insert(property);
                    for value in values.chars().filter_map(|digit| digit.to_digit(10)) {
                        let value = u64::from(value);
                        data.values.insert([member, property, value]);
                    }
                }
            }
            data.keys.push(properties.into_iter().collect());
        }
        data.with_many_groups()
    }
}

/// If two keys change to couples, a contradiction is still reported, but perhaps not for both of
/// them. The pair that groups report for the lost key is one that couples accept: they left out
/// others before it.
#[tokio::test]
async fn a_contradiction_can_be_reported_for_another_key() {
    let cases = [
        Beside {
            lost: 0,
            values: ["2/- 2/2 2/- -/01 0/2 0/12 02/1", "1 01 0 02 1 01 -"],
            same: &[[2, 6]],
            different: &[[3, 5], [2, 4], [3, 6]],
        },
        Beside {
            lost: 1,
            values: ["1 01 01 1 - 0 -", "-/- -/0 01/1 0/- -/1 0/01 1/-"],
            same: &[],
            different: &[[0, 1], [3, 5], [2, 3]],
        },
        Beside {
            lost: 0,
            values: ["-/01 -/01 1/1 -/0 1/1", "0/01 0/1 1/0 01/01 01/1"],
            same: &[[0, 3], [2, 3]],
            different: &[[1, 2], [0, 1], [0, 3]],
        },
        Beside {
            lost: 1,
            values: [
                "12/1 2/01 2/13 1/2 12/2 3/3 02/1",
                "2/- 1/3 2/- 02/0123 03/02 02/01 -/0",
            ],
            same: &[[0, 4], [1, 3]],
            different: &[[0, 2], [0, 1], [2, 3]],
        },
    ];
    for (case, beside) in cases.iter().enumerate() {
        let data = beside.data();
        let groups = data.search(Way::GROUPS, u64::MAX).await;
        let couples = data.search(Way::COUPLES, u64::MAX).await;
        assert_eq!([groups.changed, couples.changed], [0, 2], "{case}");
        for found in [&groups, &couples] {
            data.check(found, &format!("{case}"));
        }
        let lost = Some(beside.lost);
        let of_key = |found: &Found| found.judged.findings.iter().any(|found| found.key == lost);
        assert!(of_key(&groups), "{case}");
        assert!(!of_key(&couples), "{case}");
        // For the other key, or for a fact `owl:sameAs`.
        assert!(!couples.judged.findings.is_empty(), "{case}");
    }
}

#[tokio::test]
async fn every_way_gives_what_the_definition_says() {
    let ways = [
        Way::USUAL,
        Way {
            few: 1,
            ..Way::USUAL
        },
        Way {
            few: 1,
            least: 0,
            ..Way::USUAL
        },
        Way {
            few: 1,
            least: 0,
            memory: Some(1 << 20),
            workers: 1,
        },
        Way {
            few: 2,
            least: 9,
            memory: Some(1 << 20),
            workers: 4,
        },
    ];
    let mut numbers = Numbers(11);
    let mut pairs = 0;
    for case in 0..60 {
        let count = 1 + numbers.below(3);
        let data = Data::random(&mut numbers, count);
        let expected = data.expected();
        pairs += expected.len();
        for way in ways {
            let found = data.search(way, u64::MAX).await;
            assert_eq!(found.any, !expected.is_empty(), "{case} {way:?}");
            assert_eq!(classes(&found.pairs), classes(&expected), "{case} {way:?}");
            for [a, b] in found.pairs {
                assert!(expected.contains(&[a.min(b), a.max(b)]), "{case} {way:?}");
            }
        }
    }
    assert!(pairs > 1000, "{pairs}");
}
