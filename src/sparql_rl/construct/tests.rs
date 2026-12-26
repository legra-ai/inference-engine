use super::{
    BoundValue, ConstructError, ConstructQuery, Origin, RuleFocus, UnsupportedSparql as Part,
};
use crate::sparql_rl::{Element, ParseOptions, Rule, RuleLimits, RuleSet, Target};
use crate::sparql_syntax::{PredicatePattern, TermPattern, TriplePattern, Variable};
use iri_rfc3987::Iri;
use rdf_structural_model::Literal;

fn iri(text: &str) -> Iri<String> {
    Iri::parse_owned(text.to_owned()).unwrap()
}
fn query(text: &str) -> Result<ConstructQuery, ConstructError> {
    let namespace = iri("http://example.org/");
    ConstructQuery::parse(text, [("", &namespace)], &RuleLimits::standard())
}
pub(super) fn translated(text: &str) -> Result<Rule, ConstructError> {
    query(text)?.into_rule(None, None)
}
/// What a rule says, without the places in its text.
pub(super) fn shown(rule: &Rule) -> String {
    let text = format!("{:?}{:?}{:?}", rule.head, rule.graph, rule.body);
    let mut parts = text.split("Position {");
    let mut shown = parts.next().unwrap().to_owned();
    for part in parts {
        shown.push_str(part.split_once('}').unwrap().1);
    }
    shown
}
pub(super) fn written(rule: &str) -> String {
    let text = format!("PREFIX : <http://example.org/> {rule}");
    let limits = RuleLimits::standard();
    let set = RuleSet::parse(&text, &ParseOptions::default(), &limits).unwrap();
    set.check_well_formed().unwrap();
    shown(&set.rules()[0])
}
#[track_caller]
pub(super) fn same(construct: &str, rule: &str) {
    let translated = translated(construct).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(shown(&translated), written(rule));
}
#[track_caller]
fn refused(construct: &str, part: Part) {
    match translated(construct) {
        Err(ConstructError::Unsupported { part: found, .. }) => assert_eq!(found, part),
        other => panic!("{other:?}"),
    }
}
#[track_caller]
fn unbound(construct: &str, name: &str) {
    match translated(construct) {
        Err(ConstructError::CanBeUnbound { variable, .. }) => assert_eq!(variable.name(), name),
        other => panic!("{other:?}"),
    }
}

#[test]
fn patterns_and_filters_stay_as_they_are() {
    same(
        "CONSTRUCT { ?x :r ?y } WHERE { ?x :p/^:q ?y . FILTER (?y > 3) . }",
        "RULE { ?x :r ?y } WHERE { ?x :p/^:q ?y FILTER (?y > 3) }",
    );
    same("CONSTRUCT { :a :b :c } { }", "RULE { :a :b :c } WHERE { }");
    same(
        "CONSTRUCT WHERE { ?x :p ?y ; :q 1 }",
        "RULE { ?x :p ?y ; :q 1 } WHERE { ?x :p ?y ; :q 1 }",
    );
}
#[test]
fn a_test_waits_for_its_variables() {
    same(
        "CONSTRUCT { ?x :r ?y } WHERE { FILTER (?y > 3) FILTER (?x != :a) ?x :p ?y }",
        "RULE { ?x :r ?y } WHERE { ?x :p ?y FILTER (?y > 3) FILTER (?x != :a) }",
    );
    same(
        "CONSTRUCT { ?x :r ?y } WHERE { ?x :p ?y FILTER (?x != :a) ?y :q ?x }",
        "RULE { ?x :r ?y } WHERE { ?x :p ?y FILTER (?x != :a) ?y :q ?x }",
    );
    same(
        "CONSTRUCT { ?x :r ?y } WHERE { ?x :p ?y FILTER NOT EXISTS { ?x :s ?z } ?y :q ?z }",
        "RULE { ?x :r ?y } WHERE { ?x :p ?y . ?y :q ?z NOT { ?x :s ?z } }",
    );
}
#[test]
fn a_group_at_the_start_is_part_of_the_one_around_it() {
    same(
        "CONSTRUCT { ?x :r ?y } WHERE { { ?x :p ?y FILTER (?y > 3) } ?x :q ?z }",
        "RULE { ?x :r ?y } WHERE { ?x :p ?y FILTER (?y > 3) ?x :q ?z }",
    );
    refused(
        "CONSTRUCT { ?x :r ?y } WHERE { ?x :q ?z { ?x :p ?y } }",
        Part::Group,
    );
}
#[test]
fn the_base_graph_is_ground() {
    same(
        "CONSTRUCT { ?x :r ?y } WHERE { GRAPH <urn:graph:base> { ?x :p ?y } }",
        "RULE { ?x :r ?y } WHERE GROUND { ?x :p ?y }",
    );
    same(
        "CONSTRUCT { ?x :r ?y } WHERE { ?x :p ?y
            FILTER NOT EXISTS { GRAPH <urn:graph:base> { ?x :q ?z } } }",
        "RULE { ?x :r ?y } WHERE { ?x :p ?y NOT GROUND { ?x :q ?z } }",
    );
    for graph in [":g { ?x :p ?y }", "<urn:graph:base> { ?x :p ?y } ?x :q ?z"] {
        let text = format!("CONSTRUCT {{ ?x :r ?y }} WHERE {{ GRAPH {graph} }}");
        refused(&text, Part::Graph);
    }
}
#[test]
fn a_solution_without_a_value_has_to_give_nothing() {
    let set = "RULE { ?x :r ?z } WHERE { ?x :p ?y SET (?z := ?y + 1) }";
    same(
        "CONSTRUCT { ?x :r ?z } WHERE { ?x :p ?y BIND (?y + 1 AS ?z) }",
        set,
    );
    same(
        "CONSTRUCT { ?x :r ?z } WHERE { ?x :p ?y BIND (?y + 1 AS ?z) FILTER BOUND(?z) }",
        set,
    );
    // A comparison has no value either, so the filter drops the solution.
    same(
        "CONSTRUCT { ?x a :Large } WHERE { ?x :p ?y BIND (?y + 1 AS ?z) FILTER (?z > 9) }",
        "RULE { ?x a :Large } WHERE { ?x :p ?y SET (?z := ?y + 1) FILTER (?z > 9) }",
    );
    // The second value needs the first.
    same(
        "CONSTRUCT { ?x :r ?b } WHERE { ?x :p ?y BIND (?y + 1 AS ?a) BIND (?a * 2 AS ?b) }",
        "RULE { ?x :r ?b } WHERE { ?x :p ?y SET (?a := ?y + 1) SET (?b := ?a * 2) }",
    );
    for text in [
        // One triple does not need it.
        "CONSTRUCT { ?x :r ?z ; a :Done } WHERE { ?x :p ?y BIND (?y + 1 AS ?z) }",
        // The pattern gives it a value.
        "CONSTRUCT { ?x :r ?z } WHERE { ?x :p ?y BIND (?y + 1 AS ?z) ?x :q ?z }",
        "CONSTRUCT { ?x a :C } WHERE { ?x :p ?y BIND (?y + 1 AS ?z) FILTER (!BOUND(?z)) }",
        "CONSTRUCT { ?x a :C } WHERE { ?x :p ?y BIND (?y + 1 AS ?z) FILTER (?y > 1 || ?z > 1) }",
        "CONSTRUCT { ?x a :C } WHERE { ?x :p ?y BIND (?y + 1 AS ?z) FILTER (COALESCE(?z, 1) > 0) }",
        "CONSTRUCT { ?x a :C } WHERE { ?x :p ?y BIND (?y + 1 AS ?z)
            FILTER NOT EXISTS { ?x :q ?z } }",
    ] {
        unbound(text, "z");
    }
}
#[test]
fn a_select_becomes_a_group() {
    same(
        "CONSTRUCT { ?x :n ?n } WHERE { ?x a :C .
            { SELECT ?x (COUNT(*) AS ?n) WHERE { ?x :p ?v } GROUP BY ?x } }",
        "RULE { ?x :n ?n } WHERE { ?x a :C GROUP BY ?x { ?x :p ?v } [ ?n := COUNT(*) ] }",
    );
    // What SPARQL RL gives as SPARQL for a key that only the outer part has.
    same(
        "CONSTRUCT { ?x :n ?n } WHERE { ?x :limit ?l .
            { SELECT ?l (COUNT(*) AS ?n)
              WHERE { { SELECT DISTINCT ?l WHERE { ?x :limit ?l } } ?z :p ?v FILTER (?v < ?l) }
              GROUP BY ?l } }",
        "RULE { ?x :n ?n } WHERE { ?x :limit ?l
            GROUP BY ?l { ?z :p ?v FILTER (?v < ?l) } [ ?n := COUNT(*) ] }",
    );
    same(
        "CONSTRUCT { ?x a :D } WHERE { { SELECT DISTINCT ?x WHERE { ?x :p ?v } } }",
        "RULE { ?x a :D } WHERE { GROUP BY ?x { ?x :p ?v } [ ] }",
    );
    unbound(
        "CONSTRUCT { ?x a :D } WHERE { ?x a :C
            { SELECT ?x (SUM(?v) AS ?n) WHERE { ?x :p ?v } GROUP BY ?x } }",
        "n",
    );
    unbound(
        "CONSTRUCT { ?x :n ?n } WHERE { ?x a :C
            { SELECT ?x (COUNT(*) AS ?n) WHERE { ?y :p ?v } GROUP BY ?x } }",
        "x",
    );
    let error = translated(
        "CONSTRUCT { ?x :n ?n } WHERE { { SELECT ?x (COUNT(*) AS ?n) { ?x :p ?v } GROUP BY ?v } }",
    );
    assert!(matches!(error, Err(ConstructError::GroupKeys { .. })));
}
#[test]
fn other_parts_of_sparql_are_refused_by_name() {
    for (part, expected) in [
        ("?x :p ?y OPTIONAL { ?x :q ?z }", Part::Optional),
        ("{ ?x :p ?y } UNION { ?x :q ?y }", Part::Union),
        ("?x :p ?y MINUS { ?x :q ?y }", Part::Minus),
        ("?x :p ?y VALUES ?y { 1 }", Part::Values),
        ("SERVICE :s { ?x :p ?y }", Part::Service),
        ("?x :p ?y FILTER EXISTS { ?x :q ?y }", Part::Exists),
        (
            "?x :p ?y FILTER (?y > 1 || EXISTS { ?x :q ?y })",
            Part::Exists,
        ),
        (
            "?x :p ?y FILTER (?y > 1 && NOT EXISTS { ?x :q ?y })",
            Part::Exists,
        ),
        (
            "?x :p ?y FILTER NOT EXISTS { ?x :q ?z BIND (1 AS ?a) }",
            Part::ExistsPart,
        ),
        ("?x :p|^:q ?y", Part::Path),
        ("?x :p|:q|:p ?y", Part::Path),
        ("?x (:p/:q)|:r ?y", Part::Path),
        ("?x :p?|:q ?y", Part::Path),
        ("?x !(:p|^:q) ?y", Part::Path),
        ("?x :p* <<( ?y :p 1 )>>", Part::PathTerm),
        ("{ SELECT ?x ?y WHERE { ?x :p ?y } }", Part::Select),
        ("{ SELECT * WHERE { ?x :p ?y } }", Part::Select),
        (
            "{ SELECT ?x ?y { ?x :p ?y } ORDER BY ?y LIMIT 1 }",
            Part::Modifier,
        ),
        (
            "{ SELECT ?x (AVG(?z) AS ?y) { ?x :p ?z } GROUP BY ?x }",
            Part::Aggregate,
        ),
    ] {
        refused(
            &format!("CONSTRUCT {{ ?x :r ?y }} WHERE {{ {part} }}"),
            expected,
        );
    }
    refused(
        "CONSTRUCT { ?x :r ?y } WHERE { ?x :p ?y } LIMIT 1",
        Part::Modifier,
    );
    refused(
        "CONSTRUCT { ?x :r ?y } FROM :g WHERE { ?x :p ?y }",
        Part::Dataset,
    );
}
#[test]
fn what_is_no_query_is_an_error_with_its_place() {
    for text in [
        "CONSTRUCT { ?x :r ?y } WHERE { ?x :p ?y",
        "SELECT ?x WHERE { ?x :p ?y }",
        "CONSTRUCT { ?x :r ?y } WHERE { ?x :p ?y } }",
        "CONSTRUCT { ?x :r ?y } WHERE { ?x other:p ?y }",
        "CONSTRUCT { ?x :r ?y } WHERE { ?x :p ?y FILTER (RANDOM() > 1) }",
        "RULE { ?x :r ?y } WHERE { ?x :p ?y }",
    ] {
        assert!(
            matches!(translated(text), Err(ConstructError::Parse(_))),
            "{text}"
        );
    }
    let deep = format!(
        "CONSTRUCT {{ }} WHERE {}{}",
        "{ ".repeat(200),
        "} ".repeat(200)
    );
    let error = translated(&deep).unwrap_err().to_string();
    assert!(error.contains("nested"), "{error}");
}
#[test]
fn rules_of_sparql_rl_do_not_get_the_functions_of_queries() {
    for condition in ["BOUND(?y)", "COALESCE(?y, 1) > 0"] {
        let text = format!(
            "PREFIX : <http://example.org/> RULE {{ ?x a :C }} WHERE {{ ?x :p ?y FILTER ({condition}) }}"
        );
        let limits = RuleLimits::standard();
        assert!(RuleSet::parse(&text, &ParseOptions::default(), &limits).is_err());
    }
}

fn bound(text: &str, value: &BoundValue) -> String {
    let this = Variable::new("this".to_owned());
    let query = query(text).unwrap().bind(&this, value).unwrap();
    shown(&query.into_rule(None, None).unwrap())
}
#[test]
fn a_target_node_takes_the_place_of_its_variable() {
    let node = BoundValue::Iri(iri("http://example.org/n"));
    let text = "CONSTRUCT { $this :r ?y } WHERE { $this :p ?y FILTER (?y != $this && BOUND(?this))
        FILTER NOT EXISTS { ?y :q <<( $this :p 1 )>> } }";
    let rule = "RULE { :n :r ?y } WHERE { :n :p ?y FILTER (?y != :n && true)
        NOT { ?y :q <<( :n :p 1 )>> } }";
    assert_eq!(bound(text, &node), written(rule));

    let text = "CONSTRUCT { $this :n ?n } WHERE {
        { SELECT $this (COUNT(*) AS ?n) WHERE { $this :p ?v } GROUP BY $this } }";
    // Without a match a key has no group, and a rule without a key has one.
    let rule = "RULE { :n :n ?n } WHERE {
        GROUP { :n :p ?v } [ ?n := COUNT(*) , ?own := COUNT(*) ] FILTER (?own != 0) }";
    let found = bound(text, &node);
    let (_, own) = found.split_once("\"solutions at ").unwrap();
    let (place, _) = own.split_once('"').unwrap();
    let found = found.replace(&format!("solutions at {place}"), "own");
    assert_eq!(found, written(rule));
}
#[test]
fn a_literal_is_no_subject() {
    let node = BoundValue::Literal(Literal::string("n"));
    let text = "CONSTRUCT { $this :r ?y . ?y :s $this } WHERE { ?y :p $this }";
    let rule = "RULE { ?y :s \"n\" } WHERE { ?y :p \"n\" }";
    assert_eq!(bound(text, &node), written(rule));
    let text = "CONSTRUCT { ?y :s $this } WHERE { ?y a :C . $this :p ?y }";
    let rule = "RULE { ?y :s \"n\" } WHERE { ?y a :C FILTER (false) }";
    assert_eq!(bound(text, &node), written(rule));
}
/// The rule of a query for the instances of `:C`.
fn for_instances(text: &str) -> Result<Rule, ConstructError> {
    let variable = |name: &str| TermPattern::Variable(Variable::new(name.to_owned()));
    let pattern = TriplePattern {
        subject: variable("this"),
        predicate: PredicatePattern::Iri(iri("http://example.org/a")),
        object: variable("its class"),
    };
    let class = Some(iri("http://example.org/C"));
    query(text)?.into_rule(None, Some(Target { pattern, class }))
}
#[test]
fn a_target_comes_first() {
    let mut rule = for_instances(
        "CONSTRUCT { $this :r ?n } WHERE { FILTER ($this != :x)
        { SELECT $this (COUNT(*) AS ?n) WHERE { ?z :p ?v } GROUP BY $this } }",
    )
    .unwrap();
    assert!(matches!(rule.body[0].element, Element::Target(_)));
    // The same but for the class.
    rule.body[0].element = Element::Triple(TriplePattern {
        subject: TermPattern::Variable(Variable::new("this".to_owned())),
        predicate: PredicatePattern::Iri(iri("http://example.org/a")),
        object: TermPattern::Iri(iri("http://example.org/C")),
    });
    let expected = "RULE { ?this :r ?n } WHERE { ?this :a :C FILTER (?this != :x)
        GROUP BY ?this { ?z :p ?v } [ ?n := COUNT(*) ] }";
    assert_eq!(shown(&rule), written(expected));
}
#[test]
fn rules_with_an_order_are_told_apart() {
    let limits = RuleLimits::standard();
    let compile = |rule: Result<Rule, _>| {
        let rule = rule.unwrap();
        let origin = Origin {
            owner: 7,
            focus: RuleFocus::Graph,
        };
        (
            rule.depends_on_order(),
            rule.compile(7, &origin, &limits).unwrap(),
        )
    };
    let base = "GRAPH <urn:graph:base>";
    for text in [
        "CONSTRUCT { $this :r ?z } WHERE { $this :p ?y BIND (?y + 1 AS ?z) }".to_owned(),
        "CONSTRUCT { <<( $this :r 1 )>> :s 2 } WHERE { $this :p/:q ?y }".to_owned(),
        format!(
            "CONSTRUCT {{ $this :r 1 }} {{ $this :p 1 FILTER NOT EXISTS {{ {base} {{ $this :q ?z }} }} }}"
        ),
        format!(
            "CONSTRUCT {{ $this :r 1 }} WHERE {{ {base} {{ $this :p 1 FILTER NOT EXISTS {{ $this :q ?z }} }} }}"
        ),
        // Each solution has its own new terms, however often the rule runs.
        "CONSTRUCT { $this :r [] } WHERE { $this :p 1 }".to_owned(),
        "CONSTRUCT { $this :r ?z } WHERE { $this :p 1 BIND (IRI(CONCAT(STR($this), STRUUID())) AS ?z) }"
            .to_owned(),
    ] {
        assert!(!compile(translated(&text)).0, "{text}");
        let (depends, program) = compile(for_instances(&text));
        assert!(!depends && program.reads_groups(), "{text}");
        let classes: Vec<_> = program.subclasses().map(|(_, class)| class).collect();
        assert_eq!(classes, ["http://example.org/C"]);
    }
    let count = "{ SELECT ?x (COUNT(*) AS ?n) WHERE { ?x :p ?v } GROUP BY ?x }";
    let of_base = format!("CONSTRUCT {{ ?x :n ?n }} WHERE {{ {base} {{ {count} }} }}");
    assert!(!compile(translated(&of_base)).0);
    for text in [
        "CONSTRUCT { ?x :r 1 } { ?x :p 1 FILTER NOT EXISTS { ?x :q ?z } }".to_owned(),
        // The rule can infer what it asks for, and then has no order of its own.
        "CONSTRUCT { ?x :q 1 } { ?x :p 1 FILTER NOT EXISTS { ?x :q ?z } }".to_owned(),
        format!(
            "CONSTRUCT {{ ?x :r 1 }} {{ ?x :p ?y FILTER NOT EXISTS {{ {base} {{ ?x :q ?z FILTER (?z > ?y) }} }} }}"
        ),
        format!("CONSTRUCT {{ ?x :n ?n }} WHERE {{ {count} }}"),
    ] {
        assert!(compile(translated(&text)).0, "{text}");
    }
}
#[test]
fn a_parameter_without_a_value_is_known_to_have_none() {
    let prefix = [Variable::new("prefix".to_owned())];
    let query = query(
        "CONSTRUCT { ?x :label ?l ; :prefix $prefix } WHERE { ?x :name ?n
            BIND (CONCAT(COALESCE($prefix, \"\"), IF(BOUND($prefix), \"a\", ?n)) AS ?l) }",
    );
    let rule = query.unwrap().without_values(&prefix).into_rule(None, None);
    let expected = "RULE { ?x :label ?l } WHERE { ?x :name ?n SET (?l := CONCAT(\"\", ?n)) }";
    assert_eq!(shown(&rule.unwrap()), written(expected));
}
