//! How often the solutions of a path count in SHACL rules: in aggregates, and for new terms.
#![cfg(feature = "cli")]
use std::{
    path::Path,
    process::{Command, Stdio},
};
use tempfile::TempDir;

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
";
const NAMES: &str = ":G a sh:ShapesGraph ; sh:declare [ sh:prefix \"\" ;
    sh:namespace \"http://e.org/\" ] . ";
fn rule(name: &str, query: &str) -> String {
    format!(":{name} a sh:SPARQLRule ; sh:construct \"CONSTRUCT {query}\" . ")
}
fn folder(data: &str, shapes: &str) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("data.ttl", data),
        ("shapes.ttl", &[NAMES, shapes].concat()),
    ] {
        std::fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
    }
    folder
}
/// What the rules infer, with short names.
fn inferred(folder: &Path, more: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder)
        .args([
            "data.ttl",
            "shapes.ttl",
            "--rules",
            "none",
            "--emit",
            "inferred",
            "--no-metadata",
        ])
        .args(more)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{errors}");
    let text = String::from_utf8(output.stdout).unwrap();
    text.replace("http://e.org/", "")
}

/// Two properties lead from `:a` to `:b`, and two from `:c` to `:a`.
const TWICE: &str = ":a :p :b ; :q :b . :b :s :d . :c :p :a ; :q :a . :b :v 5 .";

#[test]
fn a_solution_of_a_negated_path_counts_once() {
    for (path, solutions) in [
        ("!:r", 1),
        ("!(:r|:t)", 1),
        ("!()", 1),
        ("^!^:r", 1),
        ("!^:r", 1),
        ("!:p", 1),
        // Of each step.
        ("!:r/:s", 1),
        ("!:r/!:v", 1),
        // What the rules make must not lead to `:a`, or there is no end.
        ("!(^:r|^:to)/!:r", 1),
        ("(!:r)+", 3),
        // A choice counts for each side.
        (":p|:q", 2),
        ("(:p|:q)/!:v", 2),
        ("!^:r/(:p|:q)", 2),
        ("(!:p|!:p)?", 2),
    ] {
        let steps = format!(":a {path} ?y");
        let count = |name: &str, aggregate: &str| {
            let select = format!("SELECT ({aggregate} AS ?n) {{ {steps} . :b :v ?v }}");
            rule(name, &format!("{{ :{name} :is ?n }} {{ {{ {select} }} }}"))
        };
        let select = format!("SELECT (COUNT(DISTINCT *) AS ?n) (COUNT(*) AS ?m) {{ {steps} }}");
        let shapes = [
            count("Values", "COUNT(?y)"),
            count("Rows", "COUNT(*)"),
            count("Sum", "SUM(?v)"),
            count("Most", "MAX(?v)"),
            count("Nodes", "COUNT(DISTINCT ?y)"),
            count("Distinct", "COUNT(DISTINCT *)"),
            rule(
                "Both",
                &format!("{{ :One :is ?n . :Other :is ?m }} {{ {{ {select} }} }}"),
            ),
            rule("New", &format!("{{ [] :to ?y }} {{ {steps} }}")),
            rule(
                "Own",
                &format!("{{ :own :has ?u }} {{ {steps} BIND (UUID() AS ?u) }}"),
            ),
        ];
        let folder = folder(TWICE, &shapes.concat());
        // Only these have another node for each solution.
        let nodes = match path {
            "(!:r)+" | "(!:p|!:p)?" => solutions,
            _ => 1,
        };
        for more in [&[][..], &["--max-memory", "1"]] {
            let text = inferred(folder.path(), more);
            for (name, number) in [
                ("Values", solutions),
                ("Rows", solutions),
                ("Sum", 5 * solutions),
                ("Most", 5),
                ("Nodes", nodes),
                ("Distinct", nodes),
                ("One", nodes),
                ("Other", solutions),
            ] {
                let fact = format!("<{name}> <is> \"{number}\"");
                assert!(text.contains(&fact), "{path}: {fact}\n{text}");
            }
            for made in ["<to>", "<has>"] {
                assert_eq!(text.matches(made).count(), solutions, "{path}\n{text}");
            }
        }
    }
}
#[test]
fn a_choice_counts_for_each_side_whatever_is_known_of_its_ends() {
    let data = ":a a :C ; :q :b , :c ; :r :b ; :p :a , :d . :d :q :b ; :p :a . :b :q :a .";
    // The solutions and the different ends: from `:a`, from `:a` to `:b`, from `:a` to itself, and
    // between all nodes. They are counted by hand, by section 18.4 of SPARQL 1.2.
    for (path, from, to, own, all) in [
        ("(:q|:r)", (3, 2), (2, 1), (0, 0), (5, 3)),
        ("^(:q|:r)", (1, 1), (1, 1), (0, 0), (5, 3)),
        ("(:p|^:p)", (4, 2), (0, 0), (2, 1), (6, 2)),
        ("((:p/:q)|(:q|:r))", (6, 2), (4, 1), (0, 0), (10, 3)),
        ("(:p/(:q|:r))", (4, 2), (3, 1), (0, 0), (7, 2)),
        ("((:q|:r)/^(:q|:r))", (7, 2), (0, 0), (5, 1), (11, 3)),
        ("(:q|:r)+", (3, 3), (1, 1), (1, 1), (9, 3)),
        // One solution for each direction, and not for each property. This is our choice: the draft
        // says for which nodes there is a solution, but not how often it comes.
        ("!(:p|:is|a|^:p|^:is)", (3, 2), (2, 1), (0, 0), (8, 4)),
        ("(:p/:q)", (3, 2), (2, 1), (0, 0), (5, 2)),
    ] {
        let patterns = [
            (format!("$this {path} ?o"), from),
            (format!(":a {path} ?o"), from),
            (format!("$this {path} ?o FILTER (?o = :b)"), to),
            (format!("?o :q :a . $this {path} ?o"), to),
            (format!("$this {path} :b BIND (:b AS ?o)"), to),
            (format!("$this {path} $this BIND ($this AS ?o)"), own),
            // Without the nodes of the shapes, which `!` finds too.
            (format!("?s {path} ?o FILTER (?s IN (:a, :b, :c, :d))"), all),
        ];
        // The second has every query evaluated by itself.
        for more in ["", "OPTIONAL { ?none :none ?no }"] {
            let mut shapes = vec![":S sh:targetClass :C . ".to_owned()];
            let mut facts = Vec::new();
            for (at, (pattern, (solutions, ends))) in patterns.iter().enumerate() {
                for (name, aggregate, number) in [
                    ("rows", "COUNT(*)", solutions),
                    ("values", "COUNT(?o)", solutions),
                    ("ends", "COUNT(DISTINCT ?o)", ends),
                ] {
                    let name = format!("{name}{at}");
                    let select = format!(
                        "SELECT $this ({aggregate} AS ?n) {{ {pattern} {more} }} GROUP BY $this"
                    );
                    shapes.push(format!(":S sh:rule :{name} . "));
                    shapes.push(rule(
                        &name,
                        &format!("{{ :{name} :is ?n }} {{ {{ {select} }} }}"),
                    ));
                    // Without a solution there is no group.
                    if *number > 0 {
                        facts.push(format!("<{name}> <is> \"{number}\""));
                    }
                }
            }
            let folder = folder(data, &shapes.concat());
            for options in [&[][..], &["--max-memory", "1"]] {
                let text = inferred(folder.path(), options);
                for fact in &facts {
                    assert!(text.contains(fact), "{path}: {fact}\n{text}");
                }
                assert_eq!(text.matches("<is>").count(), facts.len(), "{path}\n{text}");
            }
        }
    }
}
#[test]
fn a_negated_path_that_is_counted_has_what_the_others_have() {
    // From a target, in the stated facts, in a `NOT EXISTS`, and with new facts in each round.
    let made = ":v|:to|:each|:known|:none";
    let each = format!(
        "{{ $this :each ?n }} {{ {{ SELECT $this (COUNT(?y) AS ?n) {{ $this !({made}) ?y }} GROUP BY $this }} }}"
    );
    let absent = format!(
        "{{ [] :none $this }} {{ $this :s ?z FILTER NOT EXISTS {{ $this !(:s|{made}) ?y }} }}"
    );
    let shapes = [
        ":S sh:targetNode :a, :b, :c ; sh:rule :Each, :Stated, :Absent, :Grow . ".to_owned(),
        rule("Each", &each),
        rule(
            "Stated",
            "{ $this :known [ :of ?y ] } { GRAPH <urn:graph:base> { $this !:v ?y } }",
        ),
        rule("Absent", &absent),
        rule(
            "Grow",
            &format!("{{ ?y :to :e }} {{ $this !({made}) ?y . ?y :s ?z }}"),
        ),
    ];
    let text = inferred(folder(TWICE, &shapes.concat()).path(), &[]);
    let counted = ["<known>", "<of>", "<none>", "<each> \"1\"", "<each>"]
        .map(|part| text.matches(part).count());
    assert_eq!(counted, [3, 3, 1, 3, 3], "{text}");
    assert!(text.contains("<b> <to> <e>"), "{text}");
}
#[test]
fn distinct_solutions_can_differ_in_a_node_without_a_name() {
    // Two nodes lie between `:x` and `:z`.
    let data = ":x :p :m1 , :m2 , :z ; :r :z . :m1 :q :z ; :i :x . :m2 :q :z ; :i :x . \
        :z :h :m1 , :m2 .";
    // How many solutions there are, how many of them differ, and in the variables with a name.
    for (pattern, solutions, distinct, named) in [
        (":x :p/:q ?z", 2, 2, 1),
        (":x :p _:b . _:b :q ?z", 2, 2, 1),
        (":x :p [ :q ?z ]", 2, 2, 1),
        ("[] :q ?z", 2, 2, 1),
        (":x (:p/^:p)/(:p/:q) ?z", 6, 6, 1),
        (":x (:p/:q)/^:r ?z", 2, 2, 1),
        (":x :p/(:q/^:r) ?z", 2, 2, 1),
        (":x :p/^(^:q) ?z", 2, 2, 1),
        (":x ^:i/^:h ?z", 2, 2, 1),
        // The node is not in the solutions of a path that is more than a sequence.
        (":x ^(^:q/^:p) ?z", 2, 1, 1),
        (":x ^(^:q/^:p)/^:r ?z", 2, 1, 1),
        (":x (:p/:q)|:r ?z", 3, 1, 1),
        (":x (:p/:q)+ ?z", 1, 1, 1),
        (":x (:p/:q)* ?z", 2, 2, 2),
        (":x (:p/:q)? ?z", 2, 2, 2),
        // There is no node between.
        (":x :p|:r ?z", 4, 3, 3),
        (":x :p/(:q|:q) ?z", 4, 2, 1),
        (":x :p+ ?z", 3, 3, 3),
        (":x :p* ?z", 4, 4, 4),
    ] {
        let count = |name: &str, aggregate: &str, pattern: &str| {
            let select = format!("SELECT ({aggregate} AS ?n) {{ {pattern} }}");
            rule(name, &format!("{{ :{name} :is ?n }} {{ {{ {select} }} }}"))
        };
        for more in ["", "OPTIONAL { ?none :none ?no }"] {
            let pattern = format!("{pattern} {more}");
            let shapes = [
                count("All", "COUNT(*)", &pattern),
                count("Distinct", "COUNT(DISTINCT *)", &pattern),
                count(
                    "Rows",
                    "COUNT(*)",
                    &format!("{{ SELECT DISTINCT * {{ {pattern} }} }}"),
                ),
                count(
                    "Outside",
                    "COUNT(DISTINCT *)",
                    &format!("{{ SELECT ?z {{ {pattern} }} }}"),
                ),
            ];
            let folder = folder(data, &shapes.concat());
            for options in [&[][..], &["--max-memory", "1"]] {
                let text = inferred(folder.path(), options);
                for (name, number) in [
                    ("All", solutions),
                    ("Distinct", distinct),
                    ("Rows", named),
                    ("Outside", named),
                ] {
                    let fact = format!("<{name}> <is> \"{number}\"");
                    assert!(text.contains(&fact), "{pattern}: {fact}\n{text}");
                }
            }
        }
    }
}
