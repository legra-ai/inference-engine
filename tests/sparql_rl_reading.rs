//! Messages, limits and orders of rule sets that the W3C suite does not test.

use datalog_structural_model::RuleIndex;
use inference_engine::sparql_rl::{
    CheckError, CheckedRuleSet, DependencyKind, ParseError, ParseOptions, RuleLimits, RuleSet,
    SyntaxErrorReason, SyntaxLimits,
};

const PREFIX: &str = "PREFIX : <http://example.org/>\n";

fn parse(text: &str) -> Result<RuleSet, ParseError> {
    let text = [PREFIX, text].concat();
    RuleSet::parse(&text, &ParseOptions::default(), &RuleLimits::standard())
}
fn check(text: &str) -> Result<CheckedRuleSet, CheckError> {
    let rules = parse(text).unwrap_or_else(|error| panic!("{text}: {error}"));
    rules.check(&RuleLimits::standard())
}
fn message(text: &str) -> String {
    parse(text).expect_err(text).to_string()
}
fn with_limits(text: &str, syntax: SyntaxLimits, rules: &RuleLimits) -> Result<(), ParseError> {
    let options = ParseOptions {
        base: None,
        limits: syntax,
    };
    RuleSet::parse(&[PREFIX, text].concat(), &options, rules).map(|_| ())
}
fn reason(outcome: Result<(), ParseError>) -> SyntaxErrorReason {
    match outcome {
        Err(ParseError::Syntax(error)) => error.reason().clone(),
        other => panic!("expected a syntax error, not {other:?}"),
    }
}

#[test]
fn errors_say_where_and_what_to_do() {
    for (text, expected) in [
        (
            "RULE { ?x x:p 1 } WHERE { }",
            "line 2, column 11: the prefix x: is not declared; add PREFIX x: <...> before it",
        ),
        (
            "RULE { <a> :p 1 } WHERE { }",
            "line 2, column 8: the relative IRI <a> needs a base; add a BASE declaration before it",
        ),
        (
            "# comment\r\n\r\nRULE { } WHERE { ?x :p \"ü\" ?y }",
            "line 4, column 28: expected a triple pattern, FILTER, NOT, SET, GROUP or \"}\", \
             but found ?y",
        ),
        (
            "RULE { } WHERE { FILTER(REGEX(?x)) }",
            "line 2, column 25: REGEX takes 2 to 3 arguments, but has 1",
        ),
        (
            "DATA { :a :p \"x\n\" }",
            "line 2, column 14: a string between single quotation marks cannot contain a line \
             break; use three quotation marks on each side, or \\n",
        ),
        (
            "DATA { :a :p \"\\ud800\" }",
            "line 2, column 15: \\ud800 does not stand for a Unicode character",
        ),
        (
            "RULE { } WHERE { ?x :p/:q ?y {| :r 1 |} }",
            "line 2, column 30: a reifier or annotation needs one predicate before it, not a path",
        ),
        (
            "rule",
            "line 2, column 5: expected \"{\", but found the end of the text",
        ),
        (
            "RULES",
            "line 2, column 1: expected RULE, DATA, PREFIX, BASE, VERSION or IMPORTS, but found \"RULES\"",
        ),
    ] {
        assert_eq!(message(text), expected);
    }
}

#[test]
fn a_base_applies_from_where_it_stands() {
    let text = "BASE <http://a/b/c#d> RULE <x> { } WHERE { } BASE <../y/> RULE <#z> { } WHERE { }";
    let rules = parse(text).unwrap();
    let names: Vec<_> = rules
        .labels()
        .map(|label| label.name.unwrap().as_str().to_owned())
        .collect();
    assert_eq!(names, ["http://a/b/x", "http://a/y/#z"]);
}

/// Every form that can contain itself, as text before and after what is inside.
const NESTED: [(&str, &str, &str, &str, &str); 11] = [
    ("RULE { } WHERE { ?x :p ?y FILTER(", "(", "?x", ")", ") }"),
    ("RULE { } WHERE { ?x :p ?y FILTER(", "!(", "?x", ")", ") }"),
    (
        "RULE { } WHERE { ?x :p ?y FILTER(",
        "STR(",
        "?x",
        ")",
        ") }",
    ),
    (
        "RULE { } WHERE { ?x :p ?y FILTER(",
        "?x IN (",
        "?x",
        ")",
        ") }",
    ),
    ("RULE { } WHERE { ?x :p ?y FILTER(", ":f(", "?x", ")", ") }"),
    ("RULE { } WHERE { ?x :p ", "<<( :a :p ", "?y", " )>>", " }"),
    (
        "RULE { } WHERE { ?x :p ?y SET(?z := ",
        "<<( ?x :p ",
        "?y",
        " )>>",
        ") }",
    ),
    ("RULE { } WHERE { ?x :p ", "[ :p ", "?y", " ]", " }"),
    ("RULE { } WHERE { ?x :p ", "( ", "?y", " )", " }"),
    ("RULE { } WHERE { ?x :p ", "<< :a :p ", "?y", " >>", " }"),
    ("RULE { } WHERE { ?x ", "^(", ":p", ")", " ?y }"),
];

#[test]
fn deep_nesting_is_an_error_and_the_deepest_allowed_works() {
    for (start, open, inside, close, end) in NESTED {
        let nested = |levels: usize| {
            let (open, close) = (open.repeat(levels), close.repeat(levels));
            [start, &open, inside, &close, end].concat()
        };
        for levels in [SyntaxLimits::MAX_NESTING + 1, 200_000] {
            let limits = (SyntaxLimits::standard(), RuleLimits::standard());
            let reason = reason(with_limits(&nested(levels), limits.0, &limits.1));
            let limit = SyntaxLimits::MAX_NESTING;
            assert_eq!(reason, SyntaxErrorReason::NestedTooDeep { limit }, "{open}");
        }
        // Reading, checking and translating use the stack; a test has 2 MiB of it.
        let deepest = (1..=SyntaxLimits::MAX_NESTING)
            .rev()
            .find(|levels| parse(&nested(*levels)).is_ok())
            .unwrap();
        assert!(deepest >= 20, "{open}: {deepest}");
        let checked = check(&nested(deepest)).unwrap_or_else(|error| panic!("{open}: {error}"));
        let _ = checked.lower(&RuleLimits::standard());
    }
}

#[test]
fn a_long_sum_is_deep_but_a_long_disjunction_is_not() {
    let chain = |operator: &str, count: usize| {
        let parts = vec!["?x"; count].join(operator);
        format!("RULE {{ ?x :q 1 }} WHERE {{ ?x :p ?y FILTER({parts}) }}")
    };
    assert!(message(&chain(" + ", 100_000)).contains("nested deeper"));
    assert!(parse(&chain("-1 + ", 20)).is_ok());
    let checked = check(&chain(" || ", 100_000)).unwrap();
    checked.lower(&RuleLimits::standard()).unwrap();
}

#[test]
fn limits_on_size_are_typed_errors() {
    let (syntax, rules) = (SyntaxLimits::standard(), RuleLimits::standard());
    let text = "RULE { ?x :q 1 } WHERE { ?x :p 1 , 2 , 3 }\n";
    let text = text.repeat(3);
    assert!(with_limits(&text, syntax, &rules).is_ok());
    assert!(matches!(
        reason(with_limits(&text, syntax.with_text_bytes(50), &rules)),
        SyntaxErrorReason::TextTooLong { limit: 50, .. }
    ));
    assert!(matches!(
        with_limits(&text, syntax, &rules.with_rules(2)),
        Err(ParseError::TooManyRules { limit: 2, position }) if position.line() == 4
    ));
    assert!(matches!(
        with_limits(&text, syntax, &rules.with_body_elements(2)),
        Err(ParseError::BodyTooLong { limit: 2, .. })
    ));
    // A short text that would need much more memory than it has bytes.
    let long = format!(
        "PREFIX l: <http://example.org/{}> DATA {{ {} }}",
        "x".repeat(100_000),
        "l:a l:b l:c . ".repeat(10_000)
    );
    assert!(matches!(
        reason(with_limits(&long, syntax, &rules)),
        SyntaxErrorReason::TermsTooLong { .. }
    ));
    let repeated = format!(
        "DATA {{ \"{}\" :p {} }}",
        "x".repeat(100_000),
        vec!["1"; 10_000].join(",")
    );
    assert!(matches!(
        reason(with_limits(&repeated, syntax, &rules)),
        SyntaxErrorReason::TermsTooLong { .. }
    ));
}

#[test]
fn comparing_rules_has_a_limit() {
    // Every pattern can match every head.
    let text = "RULE { ?x ?y ?z } WHERE { ?x ?y ?z }\n".repeat(200);
    let rules = parse(&text).unwrap();
    let limits = RuleLimits::standard().with_comparisons(1_000);
    let error = rules.clone().check(&limits).unwrap_err();
    assert_eq!(error, CheckError::TooManyComparisons { limit: 1_000 });
    let checked = rules.check(&RuleLimits::standard()).unwrap();
    assert!(checked.lower(&limits).is_err());
}

#[test]
fn many_rules_in_a_line_have_as_many_layers() {
    let rule = |number: usize| {
        format!(
            "RULE {{ ?x :p{number} 1 }} WHERE {{ ?x :q 1 NOT {{ ?x :p{} 1 }} }}\n",
            number + 1
        )
    };
    let text: String = (0..5_000).map(rule).collect();
    let checked = check(&text).unwrap();
    assert_eq!(checked.layers().len(), 5_000);
    assert_eq!(checked.layers()[0].repeated, [RuleIndex::new(4_999)]);
}

#[test]
fn imports_are_refused_and_not_ignored() {
    let error = check("IMPORTS <http://example.org/other> RULE { } WHERE { }").unwrap_err();
    assert!(matches!(error, CheckError::Import(_)));
    assert!(
        error
            .to_string()
            .starts_with("line 2, column 1: IMPORTS <http://example.org/other>")
    );
}

#[test]
fn a_circle_names_its_rules() {
    let error = check(
        "RULE :a { ?x :p 1 } WHERE { ?x :q 1 NOT { ?x :r 1 } }
         RULE :b { ?x :r 1 } WHERE { ?x :s 1 }
         RULE :c { ?x :s 1 } WHERE { ?x :p 1 }
         RULE :d { ?x :t 1 } WHERE { ?x :p 1 }",
    );
    let Err(CheckError::Unstratifiable(error)) = error else {
        panic!("{error:?}");
    };
    let names: Vec<_> = error
        .circle
        .iter()
        .map(|rule| rule.name.as_ref().unwrap().as_str())
        .collect();
    assert_eq!(
        names,
        [
            "http://example.org/a",
            "http://example.org/b",
            "http://example.org/c"
        ]
    );
}

/// Whether the first rule depends on the second one.
fn depends(pattern: &str, template: &str) -> bool {
    let checked = check(&format!(
        "RULE {{ :x :unused 1 }} WHERE {{ {pattern} }} RULE {{ {template} }} WHERE {{ ?a :in ?b . ?c :in ?d }}"
    ))
    .unwrap();
    let dependencies = checked.dependencies().of(RuleIndex::new(0));
    dependencies
        .iter()
        .any(|dependency| dependency.on.get() == 1)
}

#[test]
fn a_dependency_needs_a_triple_that_both_sides_can_be() {
    for (pattern, template) in [
        ("?x :p ?y", "?a :p ?b"),
        ("?x ?p 1", "?a :p ?b"),
        ("?x :p ?x", "?a :p ?b"),
        ("?x :p :c", ":c :p ?a"),
        ("?x :p _:b", "_:b :p :c"),
        ("?x :p <<( ?y :q ?x )>>", "?a :p <<( ?b :q ?a )>>"),
        ("?x :p ?t", "?a :p <<( ?b :q ?a )>>"),
        ("?x :p \"a\"@EN", ":c :p \"a\"@en"),
        ("?x ^:p ?y", "?a :p ?b"),
        ("?x :o/:p ?y", "?a :p ?b"),
    ] {
        assert!(depends(pattern, template), "{pattern} / {template}");
    }
    for (pattern, template) in [
        ("?x :p ?y", "?a :q ?b"),
        ("?x :p 1", "?a :p 01"),
        ("?x :p ?x", ":c :p :d"),
        // Two new blank nodes, or a new one and an IRI, are never the same.
        ("?x :p ?x", "_:a :p _:b"),
        (":c :p ?x", "_:a :p ?b"),
        // A literal is no predicate.
        ("?x ?p ?p", ":c ?a 1"),
        ("?p :q ?r . 1 :p <<( :a :p :b )>>", "?a :p <<( :b ?a :c )>>"),
        // A term cannot contain itself.
        ("?x :p <<( :a :q ?x )>>", "?a :p ?a"),
        ("?x :p \"a\"@en--ltr", ":c :p \"a\"@en"),
    ] {
        assert!(!depends(pattern, template), "{pattern} / {template}");
    }
}

#[test]
fn a_rule_that_runs_once_waits_for_everything_it_reads() {
    let checked = check(
        "RULE { ?x :q ?z } WHERE { ?x :p ?y SET(?z := ?y + 1) }
         RULE { ?x :p ?y } WHERE { ?x :r ?y }
         RULE { ?x :s ?y } WHERE { ?x :q ?y }",
    )
    .unwrap();
    let first = checked.dependencies().of(RuleIndex::new(0));
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].kind, DependencyKind::Closed);
    let layers = checked.layers();
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].repeated, [RuleIndex::new(1)]);
    assert_eq!(layers[1].once, [RuleIndex::new(0)]);
    assert_eq!(layers[1].repeated, [RuleIndex::new(2)]);
}

#[test]
fn ground_reads_nothing_that_rules_conclude() {
    let checked = check(
        "RULE { ?x :p 1 } WHERE GROUND { ?x :q 1 NOT { ?x :p 1 } }
         RULE { ?x :p 2 } WHERE { ?x :q 1 NOT GROUND { ?x :p ?y } }",
    )
    .unwrap();
    for rule in 0..2 {
        assert!(checked.dependencies().of(RuleIndex::new(rule)).is_empty());
    }
}
