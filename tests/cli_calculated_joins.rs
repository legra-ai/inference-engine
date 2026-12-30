//! A value that a rule calculates is looked up in the pattern after it. Each match reads its own
//! rows, and not those of all others. So with four times the data a rule takes four times the
//! steps, and not sixteen times.
#![cfg(feature = "cli")]
#[allow(dead_code, reason = "it also has the results of checks")]
mod checked;
mod sparql_rl_command_support;
use checked::run;
use sparql_rl_command_support::{Scene, set};
use std::{collections::BTreeSet, fmt::Write};

/// Each set of options has to find the same.
const OPTIONS: [&str; 3] = ["--workers 1", "--workers 8", "--workers 2 --max-memory 1"];
/// The number of nodes, and the steps that the rules here may take for them. The most that one
/// of them takes is 32 for a node, and each one took more than 160 for 100 nodes when it read
/// all rows for each match.
const SIZES: [(usize, usize); 2] = [(1000, 40_000), (4000, 160_000)];

/// Things with a node, and with its name as a text. The node has two values of one property, and
/// one of another.
fn named(count: usize) -> String {
    let mut data = String::new();
    for n in 0..count {
        writeln!(
            data,
            ":n{n} a :T ; :name \"http://e.org/m{n}\" ; :next :m{n} ."
        )
        .unwrap();
        writeln!(data, ":m{n} :q {n} , {} ; :is {n} .", n + 1).unwrap();
    }
    data
}
/// The node with that name, which is calculated.
const NODE: &str = "[ sparql:iri ( [ shnex:pathValues :name ] ) ]";

/// The facts of a triple rule, as subject and value.
fn facts(shapes: &str, data: &str, options: &str) -> BTreeSet<[String; 2]> {
    let args = "data.ttl --shapes shapes.ttl --rules none --emit inferred --no-metadata";
    let output = run(shapes, data, &format!("{args} {options}"));
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{shapes} {options}: {errors}");
    let text = String::from_utf8(output.stdout).unwrap();
    let facts = text.lines().filter_map(|line| {
        let (subject, value) = line.split_once(" <http://e.org/r> ")?;
        let value = value.split(['"', '^']).nth(1)?;
        let subject = subject.trim_start_matches("<http://e.org/");
        Some([subject.trim_end_matches('>').to_owned(), value.to_owned()])
    });
    facts.collect()
}
/// A triple rule has these values for each of the things, and takes few steps.
fn assert_linear(functions: &str, object: &str, values: impl Fn(usize) -> Vec<usize>) {
    assert_steps(functions, object, 1, values);
}
/// The same for a rule that can take some times as many steps.
fn assert_steps(functions: &str, object: &str, times: usize, values: impl Fn(usize) -> Vec<usize>) {
    let shapes = format!(
        "{functions} :S sh:targetClass :T ; sh:rule
            [ a sh:TripleRule ; sh:predicate :r ; sh:object {object} ] ."
    );
    for (count, steps) in SIZES {
        let data = named(count);
        let expected = (0..count).flat_map(|n| {
            let values = values(n).into_iter();
            values.map(move |value| [format!("n{n}"), value.to_string()])
        });
        let expected: BTreeSet<_> = expected.collect();
        for options in OPTIONS {
            let options = format!("{options} --max-steps {}", times * steps);
            let found = facts(&shapes, &data, &options);
            assert!(found == expected, "{object} {options}");
        }
    }
}
fn function(body: &str) -> String {
    format!(":g a sh:ListParameterExpressionFunction ; sh:bodyExpression {body} .")
}
const FROM_ARGUMENT: &str = "[ shnex:pathValues :q ; shnex:focusNode [ shnex:arg 0 ] ]";

#[test]
fn a_path_from_a_calculated_node() {
    let path = format!("[ shnex:pathValues :q ; shnex:focusNode {NODE} ]");
    assert_linear("", &path, |n| vec![n, n + 1]);
}
#[test]
fn a_count_of_a_path_from_a_calculated_argument() {
    let count = function(&format!("[ shnex:count {FROM_ARGUMENT} ]"));
    assert_linear(&count, &format!("[ :g ( {NODE} ) ]"), |_| vec![2]);
}
#[test]
fn a_condition_about_a_calculated_argument() {
    let exists = format!("[ shnex:exists {FROM_ARGUMENT} ]");
    let choice = format!("[ shnex:if {exists} ; shnex:then 1 ; shnex:else 2 ]");
    assert_linear(&function(&choice), &format!("[ :g ( {NODE} ) ]"), |_| {
        vec![1]
    });
}
/// The functions that handle errors calculate the start of each path, also of one from `:next`.
/// They count its nodes first, so they take more steps than others.
#[test]
fn functions_that_handle_errors() {
    for start in [NODE, "[ shnex:pathValues :next ]"] {
        let from = |path: &str| format!("[ shnex:pathValues {path} ; shnex:focusNode {start} ]");
        let path = from(":is");
        // The path of no steps gives the node.
        let itself = from("[ sh:zeroOrMorePath :none ]");
        let is_node = format!("[ sparql:isIRI ( [ sparql:coalesce ( {itself} 8 ) ] ) ]");
        let is_less = format!("[ sparql:less-than ( {path} 10 ) ]");
        let either = format!("[ sparql:logical-or ( {is_less} false ) ]");
        let first = |n| if n < 10 { 1 } else { 2 };
        type Value<'v> = &'v dyn Fn(usize) -> usize;
        let all: [(String, Value<'_>); 4] = [
            (format!("[ sparql:coalesce ( {path} 8 ) ]"), &|n| n),
            (format!("[ sparql:if ( true {path} 8 ) ]"), &|n| n),
            (format!("[ sparql:if ( {is_node} 7 8 ) ]"), &|_| 7),
            (format!("[ sparql:if ( {either} 1 2 ) ]"), &first),
        ];
        for (object, value) in all {
            assert_steps("", &object, 12, |n| vec![value(n)]);
        }
    }
}

/// A rule of a rule file with few steps.
fn assert_rule(rule: &str, data: &str, steps: usize, expected: &BTreeSet<String>) {
    let scene = Scene::new(&[("d.ttl", data), ("r.srl", rule)]);
    for options in OPTIONS {
        let steps = steps.to_string();
        let mut args = vec!["--rules", "r.srl", "d.ttl", "--emit", "inferred"];
        args.extend(["--max-steps", &steps]);
        args.extend(options.split(' '));
        assert!(scene.facts(&args) == *expected, "{rule} {options}");
    }
}
#[test]
fn patterns_after_a_set() {
    // The second value is made from what the first one finds.
    let rule = "RULE { ?x :r ?z } WHERE {
        ?x :name ?n . SET (?m := IRI(?n)) ?m :q ?v .
        SET (?k := IRI(CONCAT('http://example.org/n', STR(?v)))) ?k :name ?z }";
    // The order of the patterns in the file does not matter.
    let turned = "RULE { ?x :r ?v } WHERE { ?m :q ?v . ?x :name ?n . SET (?k := IRI(?n))
        FILTER (sameTerm(?k, ?m)) }";
    for (count, steps) in SIZES {
        let data = named(count).replace("e.org", "example.org");
        let expected = (0..count).flat_map(|n| {
            let names = (n..=n + 1).filter(|other| *other < count);
            names.map(move |other| format!(":n{n} :r \":m{other}\""))
        });
        assert_rule(rule, &data, steps, &expected.collect());
        let expected = (0..count).flat_map(|n| {
            let values = [n, n + 1];
            values.map(|value| format!(":n{n} :r \"{value}\""))
        });
        assert_rule(turned, &data, steps, &expected.collect());
    }
}
/// Both keys of the group are known when it is looked up. All groups have the first.
#[test]
fn a_group_whose_first_key_is_the_same_for_all() {
    let rule = "RULE { ?v :r ?n } WHERE { ?x :also ?v .
        GROUP BY ?x ?v { ?x :also ?v . ?v :q ?w } [ ?n := COUNT(*) ] }";
    for (count, steps) in SIZES {
        let mut data = named(count);
        for n in 0..count {
            writeln!(data, ":one :also :m{n} .").unwrap();
        }
        let expected = (0..count).map(|n| format!(":m{n} :r \"2\""));
        assert_rule(rule, &data, 2 * steps, &expected.collect());
    }
}
/// A calculated term is looked up as the term that the graph has for it.
#[test]
fn a_calculated_term_that_is_equal_to_another() {
    let data = "@prefix owl: <http://www.w3.org/2002/07/owl#> .
        :x :name 'http://example.org/other' . :m owl:sameAs :other . :m :q :found .
        :y :n 4 . :z :at '05'^^<http://www.w3.org/2001/XMLSchema#integer> .";
    let rules = "RULE { ?x :r ?v } WHERE { ?x :name ?n . SET (?m := IRI(?n)) ?m :q ?v }
        RULE { ?x :r ?z } WHERE { ?x :n ?n . SET (?k := ?n + 1) ?z :at ?k }";
    let scene = Scene::new(&[("d.ttl", data), ("r.srl", rules)]);
    let found = |more: &[&str]| {
        let args = ["d.ttl", "--emit", "inferred", "--rules"];
        let mut found = scene.facts(&[&args[..], more].concat());
        found.retain(|fact| fact.contains(" :r "));
        found
    };
    assert_eq!(found(&["owl2-rl,r.srl"]), set([":x :r :found", ":y :r :z"]));
    assert_eq!(found(&["r.srl"]), set([]));
}
/// The rules of the first step add to what those of the second count, and to what they miss.
#[test]
fn groups_and_absences_that_an_earlier_rule_changes() {
    let count = 300;
    let functions = [
        function(&format!("[ shnex:count {FROM_ARGUMENT} ]")),
        "[] a sh:ShapesGraph ; sh:declare [ sh:prefix '' ; sh:namespace 'http://e.org/' ] .".into(),
    ]
    .concat();
    let more = "CONSTRUCT { ?m :q ?v } WHERE { $this :more ?n . BIND (IRI(?n) AS ?m) ?m :p ?v }";
    let shapes = format!(
        "{functions} :S sh:targetClass :T ; sh:rule
            [ a sh:SPARQLRule ; sh:order 0 ; sh:construct \"{more}\" ] ,
            [ a sh:TripleRule ; sh:order 1 ; sh:predicate :r ; sh:object [ :g ( {NODE} ) ] ] ."
    );
    let mut data = String::new();
    for n in 0..count {
        writeln!(data, ":n{n} a :T ; :name \"http://e.org/m{n}\" .").unwrap();
        // Every third has a value from the start, and every second gets another one.
        if n % 3 == 0 {
            writeln!(data, ":m{n} :q 1 .").unwrap();
        }
        if n % 2 == 0 {
            writeln!(data, ":n{n} :more \"http://e.org/m{n}\" . :m{n} :p 2 .").unwrap();
        }
    }
    let expected = (0..count).map(|n| {
        let values = usize::from(n % 3 == 0) + usize::from(n % 2 == 0);
        [format!("n{n}"), values.to_string()]
    });
    let expected: BTreeSet<_> = expected.collect();
    for options in OPTIONS {
        assert_eq!(facts(&shapes, &data, options), expected, "{options}");
    }
}

/// The rows of the pattern come later than those before the `SET`: other rules derive them, one
/// of them recursively.
#[test]
fn patterns_that_read_what_rules_derive() {
    let rules = "RULE { ?m :found ?v } WHERE { ?m :q ?v }
        RULE { ?m :found ?v } WHERE { ?m :to ?o . ?o :found ?v }
        RULE { ?x :r ?v } WHERE { ?x :name ?n . SET (?m := IRI(?n)) ?m :found ?v }";
    for (count, steps) in SIZES {
        let mut data = named(count).replace("e.org", "example.org");
        for n in (0..count).filter(|n| n % 4 != 3) {
            writeln!(data, ":m{n} :to :m{} .", n + 1).unwrap();
        }
        let expected = (0..count).flat_map(|n| {
            let last = (n / 4) * 4 + 3;
            (n..=last + 1).flat_map(move |value| {
                [
                    format!(":n{n} :r \"{value}\""),
                    format!(":m{n} :found \"{value}\""),
                ]
            })
        });
        let expected: BTreeSet<_> = expected.collect();
        assert_rule(rules, &data, 3 * steps, &expected);
    }
}
