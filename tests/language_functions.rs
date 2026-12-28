//! `LANGDIR`, `STRLANGDIR`, `hasLANG`, `hasLANGDIR` and `langMatches` in each kind of rule.
#![cfg(feature = "cli")]
mod sparql_rl_command_support;
use sparql_rl_command_support::{Scene, set};
use std::{collections::BTreeSet, fmt::Write as _};

const DATA: &str = ":plain :text 'a' . :tagged :text 'a'@en-GB . :ltr :text 'a'@en--ltr .
    :rtl :text 'a'@ar--rtl . :number :text 1 . :iri :text :x . :blank :text [] .";

/// The start of a file with SHACL rules.
const SHAPES: &str = "@prefix sh: <http://www.w3.org/ns/shacl#> . [] a sh:ShapesGraph ;
    sh:declare [ sh:prefix '' ; sh:namespace 'http://example.org/' ] .\n";

/// What a rule concludes about `?s` with `?s :text ?t`, and the value or condition for it.
enum Part {
    Value(&'static str),
    Condition(&'static str),
    /// The conclusion is about the texts that are this value.
    Text(&'static str),
}
use Part::{Condition, Text, Value};
const RULES: [(&str, Part); 9] = [
    ("direction", Value("LANGDIR(?t)")),
    ("made", Value("STRLANGDIR(STR(?t), 'en', 'rtl')")),
    ("capitals", Value("STRLANGDIR(STR(?t), 'en', 'RTL')")),
    (
        "datatype",
        Value("DATATYPE(STRLANGDIR(LANG(?t), 'en', 'ltr'))"),
    ),
    ("hasLanguage", Condition("hasLANG(?t)")),
    ("hasNoLanguage", Condition("!hasLANG(?t)")),
    ("hasDirection", Condition("hasLANGDIR(?t)")),
    ("hasNoDirection", Condition("!hasLANGDIR(?t)")),
    // The case of a tag means nothing.
    ("equal", Text("STRLANGDIR('a', 'EN', 'ltr')")),
];
fn expected() -> BTreeSet<String> {
    let mut facts = set([
        ":plain :direction \"\"",
        ":tagged :direction \"\"",
        ":number :direction \"\"",
        ":ltr :direction \"ltr\"",
        ":rtl :direction \"rtl\"",
        // STR of a blank node has no value.
        ":plain :made \"a\"@en--rtl",
        ":tagged :made \"a\"@en--rtl",
        ":ltr :made \"a\"@en--rtl",
        ":rtl :made \"a\"@en--rtl",
        ":number :made \"1\"@en--rtl",
        ":iri :made \":x\"@en--rtl",
        ":ltr :equal :ltr",
    ]);
    for (property, subjects) in [
        ("hasLanguage", "tagged ltr rtl"),
        ("hasNoLanguage", "plain number iri blank"),
        ("hasDirection", "ltr rtl"),
        ("hasNoDirection", "plain tagged number iri blank"),
    ] {
        let subjects = subjects.split(' ');
        facts.extend(subjects.map(|subject| format!(":{subject} :{property} :{subject}")));
    }
    for subject in ["plain", "tagged", "ltr", "rtl", "number"] {
        facts.insert(format!(":{subject} :datatype rdf:dirLangString"));
    }
    facts
}
/// The conclusions of the rules above.
fn found(scene: &Scene, arguments: &str) -> BTreeSet<String> {
    let arguments = format!("d.ttl --emit inferred {arguments}");
    let arguments: Vec<_> = arguments.split(' ').collect();
    let mut facts = scene.facts(&arguments);
    facts.retain(|fact| {
        let property = fact.split(' ').nth(1).unwrap().trim_start_matches(':');
        RULES.iter().any(|(name, _)| *name == property)
    });
    facts
}

#[test]
fn sparql_rl_rules_have_them() {
    let mut rules = String::new();
    for (name, part) in &RULES {
        let (object, rest) = match part {
            Value(value) => ("?v", format!("?s :text ?t SET(?v := {value})")),
            Condition(condition) => ("?s", format!("?s :text ?t FILTER({condition})")),
            Text(value) => (
                "?s",
                format!(":plain :text ?a SET(?t := {value}) ?s :text ?t"),
            ),
        };
        writeln!(rules, "RULE {{ ?s :{name} {object} }} WHERE {{ {rest} }}").unwrap();
    }
    let scene = Scene::new(&[("d.ttl", DATA), ("r.srl", &rules)]);
    for rules in ["r.srl", "rdfs,r.srl", "owl2-rl,r.srl"] {
        assert_eq!(
            found(&scene, &format!("--rules {rules}")),
            expected(),
            "{rules}"
        );
    }
}
/// As rules, and with an `OPTIONAL`, for which the store evaluates the query.
#[test]
fn queries_of_shacl_rules_have_them() {
    for more in ["", "OPTIONAL { ?s :absent ?none }"] {
        let mut rules = SHAPES.to_owned();
        for (name, part) in &RULES {
            let (object, rest) = match part {
                Value(value) => ("?v", format!("?s :text ?t {more} BIND({value} AS ?v)")),
                Condition(condition) => ("?s", format!("?s :text ?t {more} FILTER({condition})")),
                Text(value) => {
                    let start = format!(":plain :text ?a {more} BIND({value} AS ?m)");
                    (
                        "?s",
                        format!("{start} ?s :text ?t FILTER(sameTerm(?t, ?m))"),
                    )
                }
            };
            let query = format!("CONSTRUCT {{ ?s :{name} {object} }} WHERE {{ {rest} }}");
            writeln!(
                rules,
                ":{name} a sh:SPARQLRule ; sh:construct \"{query}\" ."
            )
            .unwrap();
        }
        let scene = Scene::new(&[("d.ttl", DATA), ("rules.ttl", &rules)]);
        for options in ["none", "none --workers 1 --max-memory 1", "rdfs", "owl2-rl"] {
            let arguments = format!("--shapes rules.ttl --rules {options}");
            assert_eq!(found(&scene, &arguments), expected(), "{more} {options}");
        }
    }
}
/// The facts of a rule with this node expression, or the message of a run that fails.
fn node_expression(target: &str, expression: &str) -> Result<BTreeSet<String>, String> {
    let rules = format!(
        "@prefix sh: <http://www.w3.org/ns/shacl#> .
        @prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .
        @prefix sparql: <http://www.w3.org/ns/sparql#> .
        :S sh:targetNode :{target} ; sh:rule [ a sh:TripleRule ; sh:predicate :made ;
            sh:object [ {expression} ] ] ."
    );
    let scene = Scene::new(&[("d.ttl", DATA), ("rules.ttl", &rules)]);
    let arguments = "d.ttl --shapes rules.ttl --rules none --emit inferred --no-metadata";
    let arguments: Vec<_> = arguments.split(' ').collect();
    let output = scene.run(&arguments);
    match output.status.success() {
        true => Ok(Scene::read(output.stdout)),
        false => Err(String::from_utf8(output.stderr).unwrap()),
    }
}
#[test]
fn node_expressions_have_them() {
    let text = "[ shnex:pathValues :text ]";
    for (target, expression, value) in [
        ("rtl", format!("sparql:langdir ( {text} )"), "\"rtl\""),
        ("tagged", format!("sparql:langdir ( {text} )"), "\"\""),
        (
            "tagged",
            format!("sparql:hasLang ( {text} )"),
            "\"true\"^^xsd:boolean",
        ),
        (
            "iri",
            format!("sparql:hasLang ( {text} )"),
            "\"false\"^^xsd:boolean",
        ),
        (
            "tagged",
            format!("sparql:hasLangdir ( {text} )"),
            "\"false\"^^xsd:boolean",
        ),
        (
            "ltr",
            format!("sparql:hasLangdir ( {text} )"),
            "\"true\"^^xsd:boolean",
        ),
        (
            "plain",
            format!("sparql:strlangdir ( {text} 'en' 'ltr' )"),
            "\"a\"@en--ltr",
        ),
    ] {
        let expected = format!(":{target} :made {value}");
        assert_eq!(
            node_expression(target, &expression),
            Ok(set([&*expected])),
            "{expression}"
        );
    }
    for (target, expression) in [
        ("iri", format!("sparql:langdir ( {text} )")),
        ("plain", format!("sparql:strlangdir ( {text} 'en' 'LTR' )")),
    ] {
        let error = node_expression(target, &expression).unwrap_err();
        assert!(error.contains("no result"), "{expression}: {error}");
    }
}

/// A language, a range, and whether they match by SPARQL 1.2, 17.4.3.11.
const RANGES: [(&str, &str, bool); 10] = [
    ("", "", false),
    ("", "*", false),
    ("en", "", false),
    ("en", "*", true),
    ("en-GB", "en", true),
    ("en", "en-GB", false),
    ("eng", "en", false),
    ("en-GB", "EN", true),
    ("EN", "en", true),
    ("EN-gb", "en-GB", true),
];
#[test]
fn a_language_matches_the_same_ranges_everywhere() {
    let (mut rules, mut queries) = (String::new(), SHAPES.to_owned());
    let mut expected = BTreeSet::new();
    for (place, (language, range, matches)) in RANGES.iter().enumerate() {
        let call = format!("langMatches('{language}', '{range}')");
        let head = format!("{{ ?s :match{place} ?v }}");
        let start = "?s :text ?t FILTER(?s = :plain)";
        writeln!(rules, "RULE {head} WHERE {{ {start} SET(?v := {call}) }}").unwrap();
        // The second one is evaluated by the store.
        for (name, more) in [("rule", ""), ("query", "OPTIONAL { ?s :absent ?none }")] {
            let query = format!("CONSTRUCT {head} WHERE {{ {start} {more} BIND({call} AS ?v) }}");
            let query = query.replace(":match", &format!(":{name}"));
            let rule = format!(":{name}{place} a sh:SPARQLRule ; sh:construct \"{query}\" .");
            writeln!(queries, "{rule}").unwrap();
        }
        let value = format!("\"{matches}\"^^xsd:boolean");
        let node = node_expression(
            "plain",
            &format!("sparql:langMatches ( '{language}' '{range}' )"),
        );
        let fact = format!(":plain :made {value}");
        assert_eq!(node, Ok(set([&*fact])), "{call}");
        expected.insert(format!(":plain :match{place} {value}"));
    }
    let scene = Scene::new(&[("d.ttl", DATA), ("r.srl", &rules), ("rules.ttl", &queries)]);
    let run = |arguments: &str| {
        let arguments = format!("d.ttl --emit inferred {arguments}");
        scene.facts(&arguments.split(' ').collect::<Vec<_>>())
    };
    assert_eq!(run("--rules r.srl"), expected);
    let found = run("--shapes rules.ttl --rules none");
    for name in [":rule", ":query"] {
        let own = found.iter().filter(|fact| fact.contains(name));
        let own: BTreeSet<_> = own.map(|fact| fact.replace(name, ":match")).collect();
        assert_eq!(own, expected, "{name}");
    }
}
