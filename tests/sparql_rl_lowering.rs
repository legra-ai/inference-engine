//! The Datalog that rules become, and what has no translation yet.

use datalog_structural_model::{
    AggregateGrouping, BindExpr, BuiltinFilter, EmptyGroupPolicy, Literal, Rule, RuleIndex, Term,
};
use inference_engine::sparql_rl::{
    BASE_TRIPLE_RELATION, BuiltInFunction, LoweredRuleSet, LoweringError, LoweringErrorReason,
    ParseOptions, RuleLimits, RuleSet,
};
use rdf_reasoning::TRIPLE_RELATION;

fn lower(text: &str) -> Result<LoweredRuleSet, LoweringError> {
    let text =
        format!("PREFIX : <http://e/> PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>\n{text}");
    let limits = RuleLimits::standard();
    let rules = RuleSet::parse(&text, &ParseOptions::default(), &limits)
        .unwrap_or_else(|error| panic!("{text}: {error}"));
    let checked = rules.check(&limits);
    let checked = checked.unwrap_or_else(|error| panic!("{text}: {error}"));
    checked.lower(&limits)
}
/// The Datalog rules of a rule set with one rule.
fn rules(text: &str) -> Vec<Rule> {
    let lowered = lower(text).unwrap_or_else(|error| panic!("{text}: {error}"));
    let [layer] = lowered.layers() else {
        panic!("{text} has several layers");
    };
    let programs = [layer.once.program(), layer.repeated.program()];
    programs
        .iter()
        .flat_map(|part| part.rules.clone())
        .collect()
}
/// Short names for the relations, and literals in the order of the body.
fn body(literals: &[Literal]) -> Vec<String> {
    let atom = |atom: &datalog_structural_model::Atom| {
        let name = match atom.predicate.as_str() {
            TRIPLE_RELATION => "triple",
            BASE_TRIPLE_RELATION => "base",
            own => own.strip_prefix("urn:inference-engine:sparql-rl:").unwrap(),
        };
        let terms: Vec<_> = atom.terms.iter().map(ToString::to_string).collect();
        format!("{name}({})", terms.join(" ")).replace("http://e/", ":")
    };
    let each = |literal: &Literal| match literal {
        Literal::Positive(positive) => atom(positive),
        Literal::Negative(negative) => format!("not {}", atom(negative)),
        Literal::Filter(BuiltinFilter::SameTerm(left, right)) => format!("{left} is {right}"),
        Literal::Filter(BuiltinFilter::Gt(left, right)) => format!("{left} > {right}"),
        Literal::Filter(BuiltinFilter::Eq(left, right)) => format!("{left} = {right}"),
        Literal::Filter(other) => format!("{other:?}"),
        Literal::Bind { var, .. } => format!("bind {}", var.as_str()),
        Literal::Aggregate(aggregate) => {
            let keys: Vec<_> = aggregate
                .group_by()
                .iter()
                .map(|key| key.as_str())
                .collect();
            format!(
                "group [{}] {{{}}}",
                keys.join(" "),
                body(&aggregate.inner_body).join(", ")
            )
        }
    };
    literals.iter().map(each).collect()
}
fn bodies(text: &str) -> Vec<Vec<String>> {
    rules(text).iter().map(|rule| body(&rule.body)).collect()
}

const INTEGER: &str = "\"1\"^^<http://www.w3.org/2001/XMLSchema#integer>";

#[test]
fn a_path_uses_new_variables_and_all_head_triples_stay_together() {
    let rules = rules("RULE { ?x :q ?y . ?y :r ?x } WHERE { ?x :a/^:b ?y }");
    let [rule] = rules.as_slice() else {
        panic!("{rules:?}");
    };
    assert_eq!(rule.head.atoms().count(), 2);
    assert_eq!(
        body(&rule.body),
        ["triple(?x :a ?_:#1)", "triple(?y :b ?_:#1)"]
    );
}

#[test]
fn not_without_variables_of_its_own_is_a_negated_atom() {
    let text = "RULE { ?x :q 1 } WHERE { ?x :p ?y NOT { ?x :r ?y } NOT GROUND { ?y :r ?x } }";
    assert_eq!(
        bodies(text),
        [[
            "triple(?x :p ?y)",
            "not triple(?x :r ?y)",
            "not base(?y :r ?x)"
        ]]
    );
}

#[test]
fn not_with_variables_of_its_own_is_a_negated_relation() {
    let text = "RULE { ?x :q 1 } WHERE { ?x :p ?y NOT { ?x :r ?z . ?z :s [] } }";
    assert_eq!(
        bodies(text),
        [
            ["triple(?x :r ?z)", "triple(?z :s ?_:#1)"],
            ["triple(?x :p ?y)", "not not:0:1(?x)"],
        ]
    );
}

#[test]
fn a_filter_in_not_can_read_the_solution_outside() {
    let text = "RULE { ?x :q 1 } WHERE { ?x :p ?y NOT { ?x :r ?z FILTER(?z > ?y) } ?x :t ?u }";
    assert_eq!(
        bodies(text),
        [
            vec!["triple(?x :p ?y)"],
            vec!["solutions:0:1(?x ?y)", "triple(?x :r ?z)", "?z > ?y"],
            vec![
                "solutions:0:1(?x ?y)",
                "not not:0:2(?x ?y)",
                "triple(?x :t ?u)"
            ],
        ]
    );
}

#[test]
fn an_empty_not_matches_always() {
    let text = "RULE { ?x :q 1 } WHERE { ?x :p ?y NOT { } }";
    assert_eq!(
        bodies(text),
        [vec![], vec!["triple(?x :p ?y)", "not not:0:1()"]]
    );
}

#[test]
fn everything_in_a_ground_rule_matches_the_base_graph() {
    let text = "RULE { ?x :q 1 } WHERE GROUND { ?x :p <<( :a :b ?y )>> NOT { ?x :r ?y } }";
    let expected = format!("base(?x :p << {TRIPLE_RELATION}(:a, :b, ?y) >>)");
    assert_eq!(bodies(text), [[expected.as_str(), "not base(?x :r ?y)"]]);
}

#[test]
fn a_calculated_value_has_to_be_the_same_term_in_a_later_pattern() {
    let text = "RULE { ?x :q ?z } WHERE { ?x :p ?y SET(?z := ?y + 1) ?z :r ?x }";
    assert_eq!(
        bodies(text),
        [[
            "triple(?x :p ?y)",
            "bind z",
            "triple(?#1 :r ?x)",
            "?#1 is ?z"
        ]]
    );
}

#[test]
fn a_filter_with_calculated_operands_keeps_errors_inside_it() {
    let rules = rules("RULE { ?x :q 1 } WHERE { ?x :p ?y FILTER(?y || ?y + 1 > 2) }");
    let expected = [
        "triple(?x :p ?y)",
        "bind #1",
        "?#1 = \"true\"^^<http://www.w3.org/2001/XMLSchema#boolean>",
    ];
    assert_eq!(body(&rules[0].body), expected);
    let Literal::Bind { expr, .. } = &rules[0].body[1] else {
        panic!("{rules:?}");
    };
    let BindExpr::Boolean(condition) = expr else {
        panic!("{expr:?}");
    };
    assert!(matches!(**condition, BuiltinFilter::Or(..)));
}

/// The bodies, and what the only group does without matches.
fn group(text: &str) -> (Vec<Vec<String>>, Option<EmptyGroupPolicy>) {
    let rules = rules(text);
    let mut empty = None;
    for literal in rules.iter().flat_map(|rule| &rule.body) {
        if let Literal::Aggregate(aggregate) = literal
            && let AggregateGrouping::Global { empty: policy } = aggregate.grouping
        {
            empty = Some(policy);
        }
    }
    (rules.iter().map(|rule| body(&rule.body)).collect(), empty)
}

#[test]
fn a_group_without_by_exists_even_if_nothing_matches() {
    let text = "RULE { :all :n ?n } WHERE { GROUP { ?x :p ?y } [ ?n := COUNT(*) ] }";
    let expected = vec![vec!["group [] {triple(?x :p ?y)}".to_owned()]];
    assert_eq!(group(text), (expected, Some(EmptyGroupPolicy::Emit)));
}

#[test]
fn a_key_that_the_group_does_not_mention_makes_no_group_without_matches() {
    let text = "RULE { ?x :n ?n } WHERE { ?x :a :T GROUP BY ?x { ?y :p ?z } [ ?n := COUNT(?z) ] }";
    let expected = vec![vec![
        "triple(?x :a :T)".to_owned(),
        "group [] {triple(?y :p ?z)}".to_owned(),
    ]];
    assert_eq!(group(text), (expected, Some(EmptyGroupPolicy::Omit)));
}

#[test]
fn a_key_that_the_group_only_reads_comes_from_outside() {
    for (inside, call, more) in [
        ("?x :p ?y FILTER(?y > ?k)", "COUNT(*)", ", ?y > ?k"),
        ("?x :p ?y", "SUM(?k)", ""),
    ] {
        let text = format!(
            "RULE {{ ?x :n ?n }} WHERE {{ ?x :k ?k GROUP BY ?x ?k {{ {inside} }} [ ?n := {call} ] }}"
        );
        let expected = vec![
            vec!["triple(?x :k ?k)".to_owned()],
            vec!["solutions:0:1(?x ?k)".to_owned()],
            vec![
                "solutions:0:1(?x ?k)".to_owned(),
                format!("group [x k] {{keys:0:2(?k), triple(?x :p ?y){more}}}"),
            ],
        ];
        assert_eq!(group(&text), (expected, None));
    }
}

#[test]
fn a_blank_node_of_a_head_is_new_for_each_solution() {
    let rules = rules("RULE { _:a :of ?x ; :in _:b . _:b :has _:a } WHERE { ?x :p _:a }");
    let expected = ["triple(?x :p ?_:a)", "bind new_:a", "bind new_:b"];
    assert_eq!(body(&rules[0].body), expected);
    for literal in &rules[0].body[1..] {
        assert!(matches!(
            literal,
            Literal::Bind {
                expr: BindExpr::FreshBNode,
                ..
            }
        ));
    }
}

#[test]
fn data_becomes_facts_in_canonical_form() {
    let lowered = lower(
        "DATA { _:x :p 1 , \"a\\tb\\u0007\\\"\"@EN--rtl , <<( :a :b _:x )>> } DATA { _:x :q \"c\" }",
    )
    .unwrap();
    let facts: Vec<_> = lowered.facts().iter().map(ToString::to_string).collect();
    let name = TRIPLE_RELATION;
    assert_eq!(
        facts,
        [
            format!("{name}(_:x, http://e/p, {INTEGER})"),
            format!("{name}(_:x, http://e/p, \"a\\tb\\u0007\\\"\"@en--rtl)"),
            format!("{name}(_:x, http://e/p, << {name}(http://e/a, http://e/b, _:x) >>)"),
            format!("{name}(_:x, http://e/q, \"c\")"),
        ]
    );
}

#[test]
fn a_rule_without_a_head_is_reported_and_still_checked() {
    let lowered = lower("RULE { } WHERE { ?x :p ?y } RULE { ?x :q 1 } WHERE { ?x :p ?y }").unwrap();
    assert_eq!(lowered.without_conclusion(), [RuleIndex::new(0)]);
    let rules = &lowered.layers()[0].repeated;
    assert_eq!(rules.program().rules.len(), 1);
    assert_eq!(rules.origin(RuleIndex::new(0)), Some(RuleIndex::new(1)));
    assert!(lower("RULE { } WHERE { ?x :p ?y FILTER(NOW() > ?y) }").is_err());
}

#[test]
fn functions_on_directions_reach_the_expressions() {
    let part = |part: &str| {
        let text = format!("RULE {{ ?x :q ?y }} WHERE {{ ?x :p ?y {part} }}");
        rules(&text)[0].body[1].clone()
    };
    let bound = |call: &str| match part(&format!("SET(?z := {call})")) {
        Literal::Bind { expr, .. } => expr,
        other => panic!("{other:?}"),
    };
    let name = |value: &BindExpr| match value {
        BindExpr::Term(term) => term.to_string(),
        other => panic!("{other:?}"),
    };
    assert!(matches!(bound("LANGDIR(?y)"), BindExpr::LangDir(value) if name(&value) == "?y"));
    let BindExpr::StrLangDir {
        lexical,
        language,
        direction,
    } = bound("STRLANGDIR(?y, 'en', 'ltr')")
    else {
        panic!("another function")
    };
    let operands = [lexical, language, direction].map(|operand| name(&operand));
    assert_eq!(operands, ["?y", "\"en\"", "\"ltr\""]);
    // A filter about a variable needs no calculated value.
    assert!(matches!(
        part("FILTER(hasLANG(?y))"),
        Literal::Filter(BuiltinFilter::HasLang(Term::Variable(_)))
    ));
    assert!(matches!(
        part("FILTER(hasLANGDIR(?y))"),
        Literal::Filter(BuiltinFilter::HasLangDir(Term::Variable(_)))
    ));
}

#[test]
fn what_has_no_translation_is_an_error() {
    use BuiltInFunction as Function;
    use LoweringErrorReason as Reason;
    for (call, function) in [("NOW()", Function::Now), ("BNODE(?y)", Function::BNode)] {
        let text = format!("RULE {{ ?x :q ?z }} WHERE {{ ?x :p ?y SET(?z := STR({call})) }}");
        let error = lower(&text).unwrap_err();
        assert_eq!(error.reason, Reason::Function(function));
        assert_eq!((error.position.line(), error.position.column()), (2, 36));
    }
    let reason = |text: &str| lower(text).unwrap_err().reason;
    let filter = |call: &str| format!("RULE {{ ?x :q 1 }} WHERE {{ ?x :p ?y FILTER({call}) }}");
    assert!(matches!(
        reason(&filter(":f(?y)")),
        Reason::CustomFunction(_)
    ));
    assert!(matches!(
        reason(&filter("xsd:date(?y)")),
        Reason::CustomFunction(_)
    ));
    assert!(matches!(
        reason(&filter("xsd:integer(?y, 1)")),
        Reason::CastArguments { found: 2, .. }
    ));
    let nested = |levels: usize| {
        let (open, close) = ("<<( :a :b ".repeat(levels), " )>>".repeat(levels));
        format!("DATA {{ :a :p {open} :c {close} }}")
    };
    assert!(lower(&nested(4)).is_ok());
    assert_eq!(reason(&nested(5)), Reason::NestedTripleTerm { limit: 4 });
}

#[test]
fn a_recursive_rule_whose_translation_has_no_order_is_an_error() {
    for text in [
        "RULE { ?x :p ?z } WHERE { ?x :p ?y . ?y :e ?z NOT { ?x :w ?w FILTER(?w > ?z) } }",
        "RULE { [] :p ?x } WHERE { ?x :t 1 NOT { :c :p ?x } }",
    ] {
        assert_eq!(
            lower(text).unwrap_err().reason,
            LoweringErrorReason::NoOrder
        );
    }
}

#[test]
fn casts_and_bases_reach_the_expressions() {
    let rules = rules(
        "BASE <http://b/x> RULE { ?x :q ?z } WHERE { ?x :p ?y SET(?z := IRI(xsd:string(?y))) }",
    );
    let Literal::Bind { expr, .. } = &rules[0].body[1] else {
        panic!("{rules:?}");
    };
    let BindExpr::IriWithBase(value, base) = expr else {
        panic!("{expr:?}");
    };
    assert!(matches!(**value, BindExpr::CastString(_)));
    assert!(
        matches!(&**base, BindExpr::Term(Term::Constant(base)) if base.as_str() == "http://b/x")
    );
}
