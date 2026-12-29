//! `BNODE` of a text gives one node for the text and a solution, however a query is run.
use super::{DATA, Files, PATTERNS, shape};
use crate::engine_support::Choice;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn a_text_has_a_blank_node_for_each_solution() {
    let is_one_each = |found: &BTreeSet<[String; 3]>, context: &str| {
        assert_eq!(found.len(), 4, "{context}: {found:?}");
        let nodes: BTreeSet<_> = found.iter().map(|[from, _, to]| (from, to)).collect();
        assert_eq!(nodes.len(), 2, "{context}: {nodes:?}");
        let nodes: BTreeSet<_> = nodes.iter().map(|(_, to)| to).collect();
        assert_eq!(nodes.len(), 2, "{context}: {nodes:?}");
        assert!(nodes.iter().all(|node| node.starts_with("_:")));
    };
    for pattern in PATTERNS {
        let query = format!(
            "CONSTRUCT {{ $this :m ?m ; :n ?n }} \
             {{ {pattern} BIND(BNODE(?x) AS ?m) BIND(BNODE('abc') AS ?n) }}"
        );
        let files = Files::new(DATA, &shape(&query));
        for args in ["", " --workers 1 --max-memory 1"] {
            let args = format!("--shapes rules.ttl{args}");
            is_one_each(&files.inferred(&args, &[":m", ":n"]), pattern);
        }
    }
    let rules = "RULE { ?x :m ?m ; :n ?n } WHERE { ?x :p ?v SET(?m := BNODE(?v))
        SET(?n := BNODE('abc')) }";
    let files = Files::new(DATA, rules);
    is_one_each(&files.inferred("--rules rules.srl", &[":m", ":n"]), "SRL");
}

const VALUES: &str = ":a a :T ; :p 1 , 2 , 3 ; :q 4 , 5 . :b a :T ; :p 1 , 2 , 3 ; :q 4 , 5 .";
/// How many nodes each of some variables has, and which pairs are equal in every solution.
/// No pair may be equal in some solutions only.
type Nodes = (Vec<usize>, BTreeSet<(usize, usize)>);

/// A query that gives `?m0`, `?m1` and so on a node each.
struct Asked {
    pattern: String,
    nodes: usize,
}
impl Asked {
    fn pairs(&self) -> impl Iterator<Item = (usize, usize)> {
        let nodes = self.nodes;
        (0..nodes).flat_map(move |one| (one + 1..nodes).map(move |other| (one, other)))
    }
    fn template(&self) -> String {
        let nodes = (0..self.nodes).map(|node| format!("?m{node} :is {node} . "));
        let pairs = self
            .pairs()
            .map(|(a, b)| format!("?t :e{a}{b} ?e{a}{b} . "));
        nodes.chain(pairs).collect()
    }
    fn found(&self, files: &Files, args: &str) -> Nodes {
        let pairs: BTreeMap<_, _> = self
            .pairs()
            .map(|(a, b)| (format!(":e{a}{b}"), (a, b)))
            .collect();
        let mut properties: Vec<_> = pairs.keys().map(String::as_str).collect();
        properties.push(":is");
        let mut nodes = vec![0; self.nodes];
        let mut equal = BTreeSet::new();
        let mut different = BTreeSet::new();
        for [_, property, value] in files.inferred(args, &properties) {
            let value = value.split('"').nth(1).unwrap();
            match (pairs.get(&property), value) {
                (None, node) => nodes[node.parse::<usize>().unwrap()] += 1,
                (Some(pair), "true") => _ = equal.insert(*pair),
                (Some(pair), _) => _ = different.insert(*pair),
            }
        }
        let some = equal.intersection(&different).count();
        assert_eq!(some, 0, "{}", self.pattern);
        (nodes, equal)
    }
    /// The nodes for each way to run the query of a shape.
    fn of_shapes(&self) -> Vec<Nodes> {
        let pairs = self.pairs();
        let pairs: String = pairs
            .map(|(a, b)| format!("BIND(?m{a} = ?m{b} AS ?e{a}{b}) "))
            .collect();
        // The second one is evaluated, here with everything on disk.
        let ways = [
            ("", ""),
            (
                "OPTIONAL { $this :none ?none }",
                "--workers 1 --max-memory 1",
            ),
        ];
        let found = ways.map(|(more, args)| {
            let query = format!(
                "CONSTRUCT {{ {} }} {{ {} {pairs} {more} }}",
                self.template().replace("?t ", "$this "),
                self.pattern
            );
            let files = Files::new(VALUES, &shape(&query));
            self.found(&files, &format!("--shapes rules.ttl --rules none {args}"))
        });
        found.into()
    }
    /// The nodes for the same as a rule of a rule file.
    fn of_rule_file(&self) -> Nodes {
        let pairs = self.pairs();
        let pairs: String = pairs
            .map(|(a, b)| format!("SET(?e{a}{b} := ?m{a} = ?m{b}) "))
            .collect();
        let mut parts = self.pattern.split("BIND(");
        let mut pattern = parts.next().unwrap().to_owned();
        for part in parts {
            let (value, rest) = part.split_once(" AS ").unwrap();
            let (variable, rest) = rest.split_once(')').unwrap();
            pattern += &format!("SET({variable} := {value}){rest}");
        }
        let rule = format!(
            "RULE {{ {} }} WHERE {{ ?t a :T . {} {pairs} }}",
            self.template(),
            pattern.replace("$this", "?t")
        );
        self.found(&Files::new(VALUES, &rule), "--rules rules.srl")
    }
}
/// A pattern makes other solutions, also if it gives no variable a value.
#[test]
fn only_a_pattern_makes_other_solutions() {
    let yes = [(0, 1)].as_slice();
    // The numbers are for each of two target nodes.
    for (pattern, nodes, equal) in [
        (
            "$this :p ?x BIND(BNODE('x') AS ?m0) $this :p ?y BIND(BNODE('x') AS ?m1)",
            [3, 9],
            &[][..],
        ),
        (
            "BIND(BNODE('x') AS ?m0) $this :p ?x BIND(BNODE('x') AS ?m1)",
            [1, 3],
            &[],
        ),
        (
            "BIND(BNODE() AS ?m0) $this :p ?x BIND(BNODE() AS ?m1)",
            [1, 3],
            &[],
        ),
        (
            "$this :p ?x BIND(BNODE('x') AS ?m0) $this a :T BIND(BNODE('x') AS ?m1)",
            [3, 3],
            &[],
        ),
        (
            "$this :p ?x BIND(BNODE('x') AS ?m0) $this :p ?x BIND(BNODE('x') AS ?m1)",
            [3, 3],
            &[],
        ),
        (
            "BIND(BNODE('x') AS ?m0) BIND(BNODE('x') AS ?m1) $this :p ?x",
            [1, 1],
            yes,
        ),
        (
            "{ $this :p ?x BIND(BNODE('x') AS ?m0) } BIND(BNODE('x') AS ?m1)",
            [3, 3],
            yes,
        ),
        (
            "$this a :T { $this :p ?x BIND(BNODE('x') AS ?m0) } BIND(BNODE('x') AS ?m1)",
            [3, 3],
            &[],
        ),
        (
            "{ SELECT $this (BNODE('x') AS ?m0) ?m1 { $this :p ?x BIND(BNODE('x') AS ?m1) } }",
            [3, 3],
            yes,
        ),
        (
            "{ SELECT $this ?m0 (BNODE('x') AS ?m1) { $this :p ?x BIND(BNODE('x') AS ?m0) } \
             GROUP BY $this ?m0 }",
            [3, 3],
            &[],
        ),
        // Each group has one solution of the pattern, with the same values, and is another one.
        (
            "{ SELECT $this ?x ?m0 (BNODE('x') AS ?m1) { $this :p ?x BIND(BNODE('x') AS ?m0) } \
             GROUP BY $this ?x ?m0 }",
            [3, 3],
            &[],
        ),
        // A filter is for the solutions at the end of its group.
        (
            "$this :p ?x BIND(BNODE('x') AS ?m0) FILTER(?m0 != BNODE('x')) $this a :T \
             BIND(?m0 AS ?m1)",
            [3, 3],
            yes,
        ),
        // The values of ?z are those of ?x, but the solutions are others.
        (
            "$this :p ?x BIND(BNODE('x') AS ?m0) BIND(BNODE('x') AS ?m1) \
             FILTER NOT EXISTS { $this :p ?z FILTER(?m0 = BNODE('x')) }",
            [3, 3],
            yes,
        ),
    ] {
        let pattern = pattern.to_owned();
        let asked = Asked { pattern, nodes: 2 };
        let expected = (
            nodes.map(|count| count * 2).to_vec(),
            equal.iter().copied().collect(),
        );
        for found in asked.of_shapes() {
            assert_eq!(found, expected, "{}", asked.pattern);
        }
        let is_for_files = ["{", "FILTER"]
            .iter()
            .all(|part| !asked.pattern.contains(part));
        if is_for_files {
            assert_eq!(asked.of_rule_file(), expected, "{}", asked.pattern);
        }
    }
}
/// The texts differ, so the nodes do.
#[test]
fn a_text_can_be_a_new_one() {
    let pattern = "$this :p ?x BIND(BNODE(STRUUID()) AS ?m0) BIND(BNODE(STRUUID()) AS ?m1)";
    let asked = Asked {
        pattern: pattern.to_owned(),
        nodes: 2,
    };
    assert_eq!(asked.of_rule_file(), (vec![6, 6], BTreeSet::new()));
}
/// A random query, and the nodes that follow from the order of its parts.
fn random(choice: &mut Choice) -> (Asked, Nodes) {
    let mut parts = Vec::new();
    let mut nodes: Vec<(usize, usize)> = Vec::new();
    let (mut solutions, mut patterns) = (2, 0);
    let length = 3 + choice.below(6);
    while parts.len() < length || nodes.len() < 2 {
        let number = parts.len();
        parts.push(match choice.below(9) {
            0..4 if nodes.len() < 4 => {
                nodes.push((patterns, solutions));
                format!("BIND(BNODE('x') AS ?m{})", nodes.len() - 1)
            }
            kind @ 4..7 if patterns < 4 => {
                patterns += 1;
                let (pattern, matches) = match kind {
                    4 => (format!("$this :p ?v{number} ."), 3),
                    5 => (format!("$this :q ?v{number} ."), 2),
                    _ => ("$this a :T .".to_owned(), 1),
                };
                solutions *= matches;
                pattern
            }
            7 => format!("BIND({number} AS ?v{number})"),
            _ => "FILTER(isIRI($this))".to_owned(),
        });
    }
    // Braces around the first parts change nothing.
    let braces = choice.below(4 * parts.len());
    if (1..=parts.len()).contains(&braces) {
        parts.insert(braces, "}".to_owned());
        parts.insert(0, "{".to_owned());
    }
    let asked = Asked {
        pattern: parts.join(" "),
        nodes: nodes.len(),
    };
    let equal = asked.pairs().filter(|(a, b)| nodes[*a].0 == nodes[*b].0);
    let equal = equal.collect();
    (
        asked,
        (nodes.iter().map(|(_, count)| *count).collect(), equal),
    )
}
#[test]
fn random_queries_have_the_nodes_of_their_solutions() {
    for seed in 0..30 {
        let (asked, expected) = random(&mut Choice(seed));
        for found in asked.of_shapes() {
            assert_eq!(found, expected, "{seed}: {}", asked.pattern);
        }
        if !asked.pattern.contains('{') {
            assert_eq!(asked.of_rule_file(), expected, "{seed}: {}", asked.pattern);
        }
    }
}
