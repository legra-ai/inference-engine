//! `$this` and parameters have their value everywhere in a query, as if it stood there.
#![cfg(feature = "cli")]
use std::{
    collections::BTreeSet,
    process::{Command, Output, Stdio},
};

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
: sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\"^^xsd:anyURI ] .
";
const DATA: &str = ":a :v 1 , 2 , 3 . :b :v 1 .";

/// What can have a query with values from outside.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Constraint,
    SelectValidator,
    AskValidator,
    /// The other parts of its query decide whether it becomes a rule or is evaluated.
    Rule,
    RuleTemplate,
}
impl Kind {
    const ALL: [Self; 5] = [
        Self::Constraint,
        Self::SelectValidator,
        Self::AskValidator,
        Self::Rule,
        Self::RuleTemplate,
    ];
    const fn has_parameter(self) -> bool {
        !matches!(self, Self::Constraint | Self::Rule)
    }
    const fn is_rule(self) -> bool {
        matches!(self, Self::Rule | Self::RuleTemplate)
    }
    fn shapes(self, pattern: &str) -> String {
        let shape = ":S a sh:NodeShape ; sh:targetNode :a , :b , :c ;";
        let select = format!("sh:select \"SELECT $this WHERE {{ {pattern} }}\"");
        let construct =
            format!("sh:construct \"CONSTRUCT {{ $this :found true }} WHERE {{ {pattern} }}\"");
        let component = |property: &str, query: &str| {
            format!(
                ":C a sh:ConstraintComponent ; sh:parameter [ sh:path :limit ] ;
                 {property} [ sh:prefixes : ; {query} ] . {shape} :limit 2 ."
            )
        };
        match self {
            Self::Constraint => format!("{shape} sh:sparql [ sh:prefixes : ; {select} ] ."),
            Self::SelectValidator => component("sh:nodeValidator", &select),
            Self::AskValidator => {
                let pattern = pattern.replace("$this", "$value");
                let ask = format!("sh:ask \"ASK {{ FILTER NOT EXISTS {{ {pattern} }} }}\"");
                component("sh:validator", &ask)
            }
            Self::Rule => {
                format!("{shape} sh:rule [ a sh:SPARQLRule ; sh:prefixes : ; {construct} ] .")
            }
            Self::RuleTemplate => format!(
                ":R a sh:SPARQLRuleTemplate ; rdfs:subClassOf sh:Rule ;
                 sh:parameter [ sh:path :limit ] ; sh:prefixes : ; {construct} .
                 {shape} sh:rule [ a :R ; :limit 2 ] ."
            ),
        }
    }
    fn run(self, pattern: &str, more: &str) -> Output {
        let folder = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            std::fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
        };
        write("data.ttl", DATA);
        write("shapes.ttl", &self.shapes(pattern));
        let args = match self.is_rule() {
            true => "data.ttl --shapes shapes.ttl --rules none --emit inferred --no-metadata",
            false => "check data.ttl shapes.ttl",
        };
        Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(folder.path())
            .args(args.split_whitespace())
            .args(more.split_whitespace())
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }
    /// The focus nodes for which the pattern has a solution.
    fn found(self, pattern: &str, more: &str) -> String {
        let output = self.run(pattern, more);
        let errors = String::from_utf8_lossy(&output.stderr);
        let code = output.status.code();
        assert!(matches!(code, Some(0 | 1)), "{self:?} {pattern}: {errors}");
        let text = String::from_utf8(output.stdout).unwrap();
        let mut found = BTreeSet::new();
        for line in text.lines() {
            let node = match self.is_rule() {
                true => line
                    .split_once(" <http://e.org/found>")
                    .map(|(node, _)| node),
                false => line
                    .split_once("shacl#focusNode> ")
                    .map(|(_, rest)| rest.split(' ').next().unwrap()),
            };
            found.extend(node.map(|node| node.replace("<http://e.org/", "").replace('>', "")));
        }
        found.into_iter().collect::<Vec<_>>().join(" ")
    }
}
/// Patterns with a limit of 2, and the nodes of `:a`, `:b` and `:c` that they find.
const PATTERNS: [(&str, &str); 10] = [
    (
        "{ SELECT (COUNT(?x) AS ?k) { $this :v ?x } } FILTER (?k > $limit)",
        "a",
    ),
    ("{ SELECT ?x { $this :v ?x } } FILTER (?x > $limit)", "a"),
    (
        "{ SELECT (COUNT(?x) AS ?k) { $this :v ?x FILTER (?x < $limit) } HAVING (COUNT(?x) = 1) }",
        "a b",
    ),
    // There is one group without `GROUP BY`, also for a node without values.
    (
        "{ SELECT (COUNT(?x) AS ?k) { $this :v ?x } HAVING (COUNT(?x) < $limit) }",
        "b c",
    ),
    // And no group with it.
    (
        "{ SELECT $this (COUNT(?x) AS ?k) { $this :v ?x } GROUP BY $this \
         HAVING (COUNT(?x) < $limit) }",
        "b",
    ),
    (
        "VALUES ?x { 1 3 } FILTER (?x > $limit && $this != :a)",
        "b c",
    ),
    (
        "{ SELECT ?k { VALUES ?k { 3 } } } BIND ($limit AS ?l) FILTER (?k > ?l)",
        "a b c",
    ),
    (
        "{ VALUES ?x { 3 } FILTER (BOUND($this) && $this = :b) }",
        "b",
    ),
    (
        "VALUES ?x { 3 } FILTER EXISTS { VALUES ?y { 3 } FILTER (?y > $limit && $this = :b) }",
        "b",
    ),
    (
        "VALUES ?x { 3 } FILTER NOT EXISTS { { SELECT ?y { VALUES ?y { 3 } } } \
         FILTER (?x = ?y && $this = :b) }",
        "a c",
    ),
];
#[test]
fn a_value_from_outside_is_there_in_every_expression() {
    for kind in Kind::ALL {
        for (pattern, expected) in PATTERNS {
            let constant = pattern.replace("$limit", "2");
            let mut queries = vec![constant.clone()];
            if kind.has_parameter() {
                queries.push(pattern.to_owned());
            }
            if kind.is_rule() {
                queries.push(format!("{constant} OPTIONAL {{ $this :none ?none }}"));
            }
            for query in queries {
                // Everything on disk.
                for more in ["", "--workers 1 --max-memory 1"] {
                    let found = kind.found(&query, more);
                    assert_eq!(found, expected, "{kind:?}: {query}");
                }
            }
        }
    }
}
/// It is no query of SPARQL.
#[test]
fn a_parameter_beside_an_aggregate_is_refused_with_what_helps() {
    let pattern = "{ SELECT ($limit + COUNT(?x) AS ?k) { $this :v ?x } } FILTER (?k = 2)";
    let repaired = "{ SELECT (COUNT(?x) AS ?n) { $this :v ?x } } BIND ($limit + ?n AS ?k) \
                    FILTER (?k = 2)";
    let this = "{ SELECT ($this AS ?t) (COUNT(?x) AS ?k) { ?y :v ?x } }";
    for kind in Kind::ALL {
        let mut refused = vec![(
            this,
            if matches!(kind, Kind::AskValidator) {
                "?value"
            } else {
                "?this"
            },
        )];
        if kind.has_parameter() {
            refused.push((pattern, "?limit"));
            assert_eq!(kind.found(repaired, ""), "c", "{kind:?}");
        }
        for (pattern, name) in refused {
            let output = kind.run(pattern, "");
            let errors = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(2), "{kind:?}: {errors}");
            let reason =
                format!("SPARQL does not allow {name} beside an aggregate; use it in a BIND");
            assert!(errors.contains(&reason), "{kind:?}: {errors}");
        }
    }
}
/// SHACL does not allow it, also where nothing would be taken away.
#[test]
fn minus_is_refused_beside_values_from_outside() {
    let pattern = "$this :v ?x MINUS { SELECT ?y WHERE { $this :v ?y } }";
    for kind in Kind::ALL {
        let output = kind.run(pattern, "");
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{kind:?}: {errors}");
        assert!(errors.contains("MINUS"), "{kind:?}: {errors}");
        assert!(output.stdout.is_empty(), "{kind:?}");
    }
}
