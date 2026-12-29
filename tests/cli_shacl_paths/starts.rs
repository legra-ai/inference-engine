//! Where a path can start if it may have no steps.
use super::{assert_infers, errors, folder, inferred, rule, run, shape};

/// Parts that put the evaluation of the store in the place of rules, and change nothing else.
pub const BOTH_WAYS: [&str; 2] = ["", "OPTIONAL { ?none :none ?no }"];

#[test]
fn a_path_without_steps_leads_from_a_term_of_the_query_to_itself() {
    let data = ":a :p :b .";
    for more in BOTH_WAYS {
        let is = |pattern: &str| rule("R", "", &format!("{{ ?y :is :it }} {{ {pattern} {more} }}"));
        assert_infers(data, &is(":alone :p? ?y"), &["alone is it"]);
        assert_infers(data, &is("?y :p* :alone"), &["alone is it"]);
        // There is a variable between two steps, and :alone is not one of the nodes for it.
        for path in [":p*/:p?", "(:p*/:p?)+", "(:p?/:p?)+", "(^:p*/:p?)+"] {
            assert_infers(data, &is(&format!(":alone {path} ?y")), &[]);
        }
        for path in ["(:p*)+", "(:p*/:p?)*", "(:p?/:p?|:p?)+", "(:p?/:p?|:p*)+"] {
            assert_infers(data, &is(&format!(":alone {path} ?y")), &["alone is it"]);
        }
    }
}
#[test]
fn a_path_without_steps_leads_from_a_variable_only_to_nodes() {
    // SHACL gives `$this` its value beside the path, so it is a variable in there.
    let data = ":a :p :b .";
    for more in BOTH_WAYS {
        for (target, path, expected) in [
            ("sh:targetNode :alone", "$this :p* ?y", &[][..]),
            ("sh:targetNode :alone", "?y :p? $this", &[]),
            (
                "sh:targetNode :alone",
                "$this :p* $this BIND (1 AS ?y)",
                &[],
            ),
            (
                "sh:targetNode :alone",
                "$this :p* :alone BIND (:c AS ?y)",
                &["alone to c"],
            ),
            (
                "sh:targetNode :alone",
                ":alone :p* $this BIND (:c AS ?y)",
                &["alone to c"],
            ),
            ("sh:targetNode 5", "$this :p* ?y", &[]),
            ("sh:targetNode :b", "$this :p* ?y", &["b to b"]),
        ] {
            let query = format!("{{ $this :to ?y }} {{ {path} {more} }}");
            assert_infers(data, &shape(target, &query), expected);
        }
        let absent = format!(
            "{{ :b :is ?y }} {{ :a :p ?x BIND (:alone AS ?y) FILTER (BOUND(?y)) FILTER NOT EXISTS {{ ?y :p* ?z }} {more} }}"
        );
        assert_infers(data, &rule("R", "", &absent), &["b is alone"]);
        let absent = absent.replace("?y :p* ?z", "?y :p* :alone");
        assert_infers(data, &rule("R", "", &absent), &[]);
    }
}
#[test]
fn a_parameter_of_a_template_is_a_variable_in_a_path() {
    let template = ":T a sh:SPARQLRuleTemplate ; rdfs:subClassOf sh:Rule ; sh:parameter [ sh:path :from ] ; \
        sh:construct \"CONSTRUCT { :r :to ?y } { $from PATH }\" . :R a :T ; :from NODE .";
    for more in BOTH_WAYS {
        for (node, path, expected) in [
            (":alone", ":p* ?y", &[][..]),
            (":alone", ":p* :alone . :a :p ?y", &["r to b"]),
            (":a", ":p* ?y", &["r to a", "r to b"]),
        ] {
            let rules = template.replace("NODE", node);
            let rules = rules.replace("PATH", &format!("{path} {more}"));
            assert_infers(":a :p :b .", &rules, expected);
        }
    }
}
#[test]
fn a_rule_can_make_the_start_of_a_path_a_node() {
    // It needs four rounds until :alone is one. The path starts there itself.
    let rules = |more: &str| {
        let path = format!("{{ $this :to ?y }} {{ $this :p* ?y {more} }}");
        let next = "{ ?x :p ?z } { ?x :p ?y . ?y :q ?z }";
        let last = "{ ?x :p :alone } { ?x :p :end }";
        shape("sh:targetNode :alone", &path) + &rule("Next", "", next) + &rule("Last", "", last)
    };
    let data = ":a :p :b . :b :q :c . :c :q :d . :d :q :end .";
    for more in BOTH_WAYS {
        let folder = folder(data, &rules(more));
        for options in [
            "--rules none",
            "--rules none --workers 1 --max-memory 1",
            "--rules rdfs",
        ] {
            let found = inferred(folder.path(), options);
            assert!(found.contains("alone to alone"), "{options}: {found:?}");
        }
    }
}
#[test]
fn a_node_that_was_inferred_is_none_of_the_base_graph() {
    let make = rule("Make", "", "{ ?y :new ?x } { ?x :p ?z BIND (:made AS ?y) }");
    for more in BOTH_WAYS {
        let query =
            format!("{{ $this :to ?y }} {{ GRAPH <urn:graph:base> {{ $this :p* ?y }} {more} }}");
        let rules = make.clone() + &shape("sh:targetSubjectsOf :new", &query);
        assert_infers(":a :p :b .", &rules, &["made new a"]);
        let everywhere = rules.replace("GRAPH <urn:graph:base> ", "");
        assert_infers(":a :p :b .", &everywhere, &["made new a", "made to made"]);
    }
}
/// Rules in the order of SPARQL RL, and what a second rule makes a node.
fn in_order(target: &str, query: &str) -> String {
    let set = ":Set a sh:RuleSet ; sh:ruleProcessor \"SRL\" ; sh:hasRule :R , :Make . ";
    set.to_owned() + &shape(target, query) + &rule("Make", "", "{ :alone :q :c } { :a :p ?x }")
}
#[test]
fn a_not_about_all_nodes_cannot_wait_for_its_own_rule() {
    // What the first rule concludes makes its target a node, so that its NOT has a match.
    for (target, query) in [
        (
            "sh:targetNode :alone",
            "{ $this :is :out } { :a :p ?x FILTER NOT EXISTS { $this :p* ?y } }",
        ),
        (
            "sh:targetNode :alone",
            "{ ?y :is :out } { :alone (:p*)+ ?y FILTER NOT EXISTS { ?y (:p?|:q)+ ?z } }",
        ),
        // The query names the start, but there is a variable between two steps.
        (
            "sh:targetNode :a",
            "{ :z :is :out } { FILTER NOT EXISTS { :alone (:p*/:q*)+ ?y } }",
        ),
        (
            "sh:targetClass :None",
            "{ ?z :is :out } { BIND (:alone AS ?z) FILTER NOT EXISTS { ?z :p* ?y } }",
        ),
    ] {
        let folder = folder(":a :p :b .", &in_order(target, query));
        let output = run(folder.path(), "--emit inferred");
        let found = errors(&output);
        assert!(found.contains("reads what it concludes itself"), "{found}");
        assert!(!String::from_utf8_lossy(&output.stdout).contains("<http://e.org/out>"));
    }
}
#[test]
fn a_not_does_not_wait_if_the_start_is_a_node_already() {
    let data = ":a :p :b ; a :C . :c :r :d ; a :C . :e :t :c , :a .";
    let not = "FILTER NOT EXISTS { $this :p* :b }";
    let this = |target: &str, pattern: &str| {
        (
            target.to_owned(),
            format!("{{ $this :is :out }} {{ {pattern} }}"),
        )
    };
    let nodes = "sh:targetNode :a , :c";
    for (target, query) in [
        // The target says it.
        this("sh:targetClass :C", not),
        this("sh:targetSubjectsOf :r", not),
        this("sh:targetObjectsOf :t", not),
        // A pattern beside the NOT says it, before it or after it, or one in the NOT.
        this(nodes, &format!("$this a :C {not}")),
        this(nodes, &format!("{not} $this a :C")),
        this(nodes, &format!("?e :t+ $this {not}")),
        this(
            nodes,
            "FILTER NOT EXISTS { $this :p* ?y . ?y a ?c . ?y :p ?z }",
        ),
        // It is another term, so the path has steps.
        this(nodes, not),
        this(nodes, "FILTER NOT EXISTS { $this :p*/:q* :b }"),
        // The variable has its value from one that is a node. The sequence has another variable
        // between its steps, so `:b` alone does not decide it.
        this(
            "sh:targetClass :C",
            "BIND ($this AS ?s) FILTER NOT EXISTS { ?s :p*/:q* :b }",
        ),
    ] {
        let ordered = in_order(&target, &query);
        assert_infers(data, &ordered, &["alone q c", "c is out"]);
        let set = ordered.find(":S sh:target").unwrap();
        assert_infers(data, &ordered[set..], &["alone q c", "c is out"]);
    }
}
#[test]
fn a_not_does_not_wait_if_the_start_is_a_key_that_is_a_node() {
    let data = ":a :p :b ; a :C . :c :r :d ; a :C .";
    let query = "{ ?s :is :out } { { SELECT ?s (COUNT(?o) AS ?n) { ?s a :C ; a ?o } GROUP BY ?s } \
        FILTER NOT EXISTS { ?s :p*/:q* :b } }";
    let ordered = in_order("sh:targetNode :a", query);
    let set = ordered.find(":S sh:target").unwrap();
    for rules in [&ordered, &ordered[set..]] {
        assert_infers(data, rules, &["alone q c", "c is out"]);
    }
}
