//! Values with several spellings, as 5 and 05, in runs whose shapes see inferred facts.
#![cfg(feature = "cli")]
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    path::Path,
    process::{Command, Output, Stdio},
};

const PREFIXES: &str = "@prefix : <http://e.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
";
/// Several spellings of a few values, and one that is no number.
const VALUES: [&str; 12] = [
    "5",
    "05",
    "\"+5\"^^xsd:integer",
    "5.0",
    "\"5\"^^xsd:byte",
    "1",
    "\"01\"^^xsd:integer",
    "1.0",
    "true",
    "\"1\"^^xsd:boolean",
    "\"5\"",
    ":n1",
];
/// All ways to write the same results.
const FORMS: [&str; 6] = [
    "check data.ttl --rules owl2-rl",
    "data.ttl --rules owl2-rl --same-as linked",
    "data.ttl --rules owl2-rl --same-as compact",
    "data.ttl --rules owl2-rl --same-as expanded",
    "check data.ttl --rules owl2-rl,other.srl",
    "data.ttl --rules owl2-rl,other.srl",
];

/// Numbers that are the same in every run.
struct Random(u64);
impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 8) % limit
    }
    fn value(&mut self) -> &'static str {
        VALUES[self.below(VALUES.len() as u64) as usize]
    }
    fn data(&mut self) -> String {
        let mut data = String::new();
        for _ in 0..3 + self.below(8) {
            let (node, property) = (self.below(4), self.below(2));
            writeln!(data, ":n{node} :p{property} {} .", self.value()).unwrap();
        }
        if self.below(3) == 0 {
            let property = self.below(2);
            writeln!(data, ":p{property} a owl:FunctionalProperty .").unwrap();
        }
        data
    }
    fn shapes(&mut self) -> String {
        let mut shapes = String::new();
        for number in 0..4 {
            let property = self.below(2);
            let constraint = match self.below(4) {
                0 => format!("sh:hasValue {}", self.value()),
                1 => format!("sh:in ( {} {} )", self.value(), self.value()),
                2 => "sh:maxCount 1".to_owned(),
                _ => format!("sh:not [ sh:in ( {} ) ]", self.value()),
            };
            let target = match self.below(3) {
                0 => format!("sh:targetNode {}", self.value()),
                1 => format!("sh:targetObjectsOf :p{}", self.below(2)),
                _ => format!("sh:targetSubjectsOf :p{}", self.below(2)),
            };
            writeln!(
                shapes,
                ":S{number} {target} ; sh:property :P{number} .
                 :P{number} sh:path :p{property} ; {constraint} ; sh:message \"{number}\" ."
            )
            .unwrap();
        }
        shapes
    }
}
fn write(folder: &Path, name: &str, text: &str) {
    std::fs::write(folder.join(name), format!("{PREFIXES}{text}")).unwrap();
}
fn run(folder: &Path, args: &str) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
        .current_dir(folder)
        .args(args.split_whitespace())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let status = output.status.code();
    // A check that finds something ends with 1.
    let is_good = status == Some(0) || (status == Some(1) && args.starts_with("check "));
    let errors = errors(&output);
    // Rules and shapes that cannot be used are only a warning for a normal run.
    let has_all = !errors.contains("was used") && !errors.contains("were used");
    assert!(is_good && has_all, "{args}: {status:?} {errors}");
    output
}
fn errors(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}
/// What the results of the shapes say, without their names in the report.
fn results(output: &Output) -> BTreeSet<String> {
    let mut results = BTreeMap::<&str, BTreeSet<&str>>::new();
    for line in std::str::from_utf8(&output.stdout).unwrap().lines() {
        if let Some((statement, _)) = line.rsplit_once(" <urn:uuid:")
            && let Some((result, rest)) = statement.split_once(' ')
        {
            results.entry(result).or_default().insert(rest);
        }
    }
    let of_shapes = results.into_values().filter(|result| {
        let mut parts = result.iter();
        parts.any(|part| part.contains("#sourceShape>"))
    });
    of_shapes
        .map(|result| result.into_iter().collect::<Vec<_>>().join(" "))
        .collect()
}

#[test]
fn the_report_does_not_depend_on_the_output() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let rule = "RULE { ?x <urn:q> ?y } WHERE { ?x <urn:nothing> ?y }";
    std::fs::write(folder.join("other.srl"), rule).unwrap();
    let mut random = Random(0x3c6e_f372_fe94_f82b);
    let mut found = 0;
    for round in 0..10 {
        let (data, shapes) = (random.data(), random.shapes());
        write(folder, "data.ttl", &data);
        write(folder, "shapes.ttl", &shapes);
        let seen = "--shapes shapes.ttl --shapes-on inferred";
        let report = |form: &str| results(&run(folder, &format!("{form} {seen}")));
        let facts = |form: &str, shapes: &str| {
            let output = run(folder, &format!("{form} --no-metadata {shapes}"));
            let text = String::from_utf8(output.stdout).unwrap();
            // Two runs can write them in another order.
            let mut lines: Vec<_> = text.lines().map(str::to_owned).collect();
            lines.sort_unstable();
            lines
        };
        let expected = &report(FORMS[0]);
        let (data, shapes, report, facts) = (&data, &shapes, &report, &facts);
        std::thread::scope(|scope| {
            for form in &FORMS[1..] {
                scope.spawn(move || {
                    let found = report(form);
                    assert_eq!(&found, expected, "round {round}, {form}\n{data}{shapes}");
                });
            }
            for form in &FORMS[1..4] {
                scope.spawn(move || {
                    // The facts do not show that shapes looked at them.
                    let (without, with) = (facts(form, ""), facts(form, seen));
                    assert_eq!(without, with, "round {round}, {form}\n{data}{shapes}");
                });
            }
        });
        found += expected.len();
    }
    assert!(found > 20, "{found}");
}

#[test]
fn a_value_can_stand_in_the_shapes_alone() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    std::fs::write(folder.join("other.srl"), "").unwrap();
    write(
        folder,
        "data.ttl",
        ":a :p0 05 . :b :p0 6 . :c :p0 05, 5.0 .",
    );
    write(
        folder,
        "shapes.ttl",
        ":S sh:targetSubjectsOf :p0 ; sh:property :A, :B, :C .
         :A sh:path :p0 ; sh:hasValue 5 . :B sh:path :p0 ; sh:in ( 5 7 ) .
         :C sh:path :p0 ; sh:maxCount 1 .",
    );
    for form in FORMS {
        let args = format!("{form} --shapes shapes.ttl --shapes-on inferred");
        let results = results(&run(folder, &args));
        let of_b = |result: &String| result.contains("#focusNode> <http://e.org/b>");
        assert_eq!(results.len(), 2, "{form}: {results:#?}");
        assert!(results.iter().all(of_b), "{form}: {results:#?}");
    }
}

/// Inferred facts have the first spelling in alphabetical order, wherever the input has it.
#[test]
fn a_report_has_the_spelling_of_inferred_facts() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    std::fs::write(folder.join("other.srl"), "").unwrap();
    write(
        folder,
        "shapes.ttl",
        ": sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\"^^xsd:anyURI ] .
         :S sh:targetSubjectsOf :p ; sh:property [ sh:path :p ; sh:maxInclusive 4 ] ;
           sh:not [ sh:property [ sh:path :p ; sh:minCount 1 ] ] ;
           sh:sparql [ sh:prefixes : ; sh:message \"It is {?value}.\" ;
             sh:select \"SELECT $this ?value { $this :p ?value }\" ] .
         :T sh:targetNode 5 ; sh:nodeKind sh:IRI .",
    );
    let facts = [":a :from 5 .", ":a :p 05 .", ":p rdfs:subPropertyOf :q ."];
    let is_there = |text: &str, part: &str| text.contains(part);
    for order in [[0, 1, 2], [1, 0, 2], [2, 0, 1]] {
        let rdfs = "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .";
        let data = order.map(|place| facts[place]).join("\n");
        write(folder, "data.ttl", &format!("{rdfs}\n{data}"));
        for form in FORMS {
            let args = format!("{form} --shapes shapes.ttl --shapes-on inferred");
            let output = run(folder, &args);
            let results = results(&output);
            assert_eq!(results.len(), 4, "{form}: {results:#?}");
            let all = results.into_iter().collect::<Vec<_>>().join("\n");
            assert!(!is_there(&all, "\"5\""), "{data}\n{form}: {all}");
            for part in ["#value> \"05\"", "#focusNode> \"05\"", "\"It is 05.\""] {
                assert!(is_there(&all, part), "{data}\n{form}: {part}\n{all}");
            }
            let text = std::str::from_utf8(&output.stdout).unwrap();
            let is_check = form.starts_with("check ");
            assert!(
                is_check || is_there(text, "e.org/q> \"05\""),
                "{form}\n{text}"
            );
        }
    }
}

/// Values that a query names, gets from a parameter or calculates.
#[test]
fn queries_find_other_spellings_of_their_values() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    std::fs::write(folder.join("other.srl"), "").unwrap();
    write(
        folder,
        "data.ttl",
        ":a :k 05 ; :t \"a\" . :b :k 6 ; :t \"b\" .",
    );
    for (name, pattern) in [
        ("named", "$this :k 5"),
        ("a table", "VALUES ?n { 5 } $this :k ?n"),
        ("calculated", "BIND(4 + 1 AS ?n) $this :k ?n"),
        ("in EXISTS", "$this :k ?k FILTER EXISTS { $this :k 5 }"),
        ("compared", "$this :k ?k FILTER (?k = 5)"),
        ("from a parameter", "$this :k $five"),
        ("text", "$this :t 'a'^^xsd:token"),
    ] {
        let component = format!(
            ": sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\"^^xsd:anyURI ] ,
               [ sh:prefix \"xsd\" ; sh:namespace \"http://www.w3.org/2001/XMLSchema#\"^^xsd:anyURI ] .
             :C a sh:ConstraintComponent ; sh:parameter [ sh:path :five ] ;
               sh:nodeValidator [ sh:prefixes : ; sh:select \"SELECT $this {{ {pattern} }}\" ] .
             :S :five 5 ."
        );
        write(
            folder,
            "shapes.ttl",
            &format!("{component} :S sh:targetSubjectsOf :k ."),
        );
        for form in FORMS {
            let args = format!("{form} --shapes shapes.ttl --shapes-on inferred");
            let results = results(&run(folder, &args));
            let of_a = |result: &String| result.contains("#focusNode> <http://e.org/a>");
            assert_eq!(results.len(), 1, "{name}, {form}: {results:#?}");
            assert!(results.iter().all(of_a), "{name}, {form}: {results:#?}");
        }
        // The same in a condition of a rule, which holds for the other node.
        let rule = "sh:targetSubjectsOf :k ; sh:rule [ a sh:TripleRule ; sh:condition :S ;
             sh:subject sh:this ; sh:predicate :is ; sh:object :other ]";
        write(folder, "rules.ttl", &format!("{component} :R {rule} ."));
        for form in ["linked", "compact", "expanded"] {
            let args = format!("data.ttl rules.ttl --rules owl2-rl --no-metadata --same-as {form}");
            let output = run(folder, &args);
            let text = std::str::from_utf8(&output.stdout).unwrap();
            let is_other = |node| text.contains(&format!("e.org/{node}> <http://e.org/is>"));
            assert!(is_other("b") && !is_other("a"), "{name}, {form}\n{text}");
        }
    }
}

/// Each round reaches one node further, and looks at the values of a graph that has grown.
#[test]
fn conditions_of_rules_find_a_value_in_every_round() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let mut data = String::from(":n0 :on :yes .\n");
    for node in 0..6 {
        let spelling = ["05", "\"+5\"^^xsd:integer", "5.0"][node % 3];
        writeln!(data, ":n{node} :next :n{} ; :k {spelling} .", node + 1).unwrap();
    }
    write(folder, "data.ttl", &data);
    write(
        folder,
        "rules.ttl",
        ": sh:declare [ sh:prefix \"\" ; sh:namespace \"http://e.org/\"^^xsd:anyURI ] .
         :S sh:targetSubjectsOf :on ; sh:rule [ a sh:SPARQLRule ; sh:prefixes : ;
           sh:construct \"\"\"CONSTRUCT { ?n :on :yes . ?n :size ?size }
             WHERE { $this :next ?n BIND(4 + 1 AS ?size) }\"\"\" ;
           sh:condition [ sh:property [ sh:path :k ; sh:hasValue 5 ] ] ] .",
    );
    for form in ["linked", "compact", "expanded"] {
        let args = format!("data.ttl rules.ttl --rules owl2-rl --no-metadata --same-as {form}");
        let output = run(folder, &args);
        assert!(output.status.success(), "{}", errors(&output));
        let text = std::str::from_utf8(&output.stdout).unwrap();
        let reached = (0..=6).filter(|node| {
            text.contains(&format!(
                "<http://e.org/n{node}> <http://e.org/on> <http://e.org/yes>"
            ))
        });
        assert_eq!(reached.count(), 7, "{form}\n{text}");
    }
}

/// The line about spellings is there if somebody looked for them.
#[test]
fn only_shapes_on_inferred_facts_look_for_spellings() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    write(folder, "data.ttl", ":a :p0 05, 5 .");
    write(folder, "shapes.ttl", ":S sh:targetSubjectsOf :p0 .");
    for (shapes, looks) in [
        ("", false),
        ("--shapes shapes.ttl", false),
        ("--shapes shapes.ttl --shapes-on inferred", true),
    ] {
        let output = run(folder, &format!("data.ttl --rules owl2-rl {shapes}"));
        let line = "1 value is written in several ways";
        assert_eq!(errors(&output).contains(line), looks, "{}", errors(&output));
    }
}
