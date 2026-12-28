//! Paths between two names that can be names for one thing, or that are the same one.
use super::{errors, folder, inferred, rule, run, shape};
use crate::starts::BOTH_WAYS;

const NOT: &str = "FILTER NOT EXISTS { $this :p* :b }";
/// `:a` and `:b` are equal as soon as both have this identifier.
const IDENTIFIED: &str = ":id a owl:InverseFunctionalProperty . :a :id 1 . :z :p :y .";
const SAME: &str = "<http://www.w3.org/2002/07/owl#sameAs>";

/// Whether the rule for `:a` finds no path from there to `:b`, however equal names are written.
#[track_caller]
fn finds_none(data: &str, rules: &str) -> bool {
    let folder = folder(data, rules);
    let found = ["linked", "expanded", "compact"].map(|names| {
        let args = format!("--rules owl2-rl --same-as {names}");
        let found = inferred(folder.path(), &args);
        found.contains("a is out") || found.contains("b is out")
    });
    assert!(found.iter().all(|one| *one == found[0]), "{rules}");
    found[0]
}
fn in_order(names: &str, rules: &str) -> String {
    format!(":Set a sh:RuleSet ; sh:ruleProcessor \"SRL\" ; sh:hasRule {names} . {rules}")
}
#[test]
fn a_path_between_equal_names_can_have_no_steps() {
    for more in BOTH_WAYS {
        let rules = shape(
            "sh:targetNode :a",
            &format!("{{ $this :is :out }} {{ {NOT} {more} }}"),
        );
        let is_rule = more.is_empty();
        for (data, expected) in [
            (":a owl:sameAs :b . :z :p :y .".to_owned(), false),
            (format!("{IDENTIFIED} :b :id 1 ."), false),
            (format!("{IDENTIFIED} :b :id 2 ."), true),
        ] {
            assert_eq!(finds_none(&data, &rules), expected, "{data} {rules}");
            if is_rule {
                assert_eq!(
                    finds_none(&data, &in_order(":R", &rules)),
                    expected,
                    "{data}"
                );
            }
        }
    }
}
#[test]
fn names_that_a_later_rule_makes_equal_leave_the_result() {
    // As with every NOT, the result of a step stays.
    for head in [":b :id 1", &format!(":a {SAME} :b")] {
        let make = rule(
            "Make",
            "; sh:order 1",
            &format!("{{ {head} }} {{ ?z :p ?y }}"),
        );
        for more in BOTH_WAYS {
            let query = format!("{{ $this :is :out }} {{ {NOT} {more} }}");
            let rules = shape("sh:targetNode :a", &query) + &make;
            assert!(finds_none(IDENTIFIED, &rules), "{rules}");
        }
    }
}
#[test]
fn a_not_before_names_become_equal_is_reported() {
    // The rule that makes them equal has to wait for the first one, and the NOT does not know it.
    for head in [":b :id 1", &format!(":a {SAME} :b")] {
        let later = format!("{{ {head} }} {{ ?z :p ?y FILTER NOT EXISTS {{ ?z :first 7 }} }}");
        let rules = in_order(
            ":First , :R , :Make",
            &(shape(
                "sh:targetNode :a",
                &format!("{{ $this :is :out }} {{ {NOT} }}"),
            ) + &rule("First", "", "{ ?y :first 7 } { ?z :p ?y }")
                + &rule("Make", "", &later)),
        );
        let folder = folder(IDENTIFIED, &rules);
        for names in ["linked", "expanded"] {
            let args = format!("--rules owl2-rl --emit inferred --same-as {names}");
            let output = run(folder.path(), &args);
            let text = String::from_utf8_lossy(&output.stdout);
            assert!(!text.contains("<http://e.org/out>"), "{text}");
            assert!(
                errors(&output).contains("overturned"),
                "{}",
                errors(&output)
            );
        }
    }
}
#[test]
fn each_use_of_a_template_has_its_own_ends() {
    let template = "rdfs:subClassOf sh:Rule ; sh:parameter [ sh:path :from ] , [ sh:path :to ] ;
        sh:construct \"CONSTRUCT { $from :is :out } { FILTER NOT EXISTS { $from :p* $to } }\" .";
    let rules = |uses: &[(&str, &str)]| {
        let mut rules = format!(":T a sh:SPARQLRuleTemplate ; {template}");
        for (number, (from, to)) in uses.iter().enumerate() {
            rules += &format!(" :U{number} a :T ; :from {from} ; :to {to} .");
        }
        rules
    };
    let data = ":z :p :y .";
    let different = rules(&[(":a", ":b"), (":c", ":a")]);
    for rules in [different.clone(), in_order(":U0 , :U1", &different)] {
        let folder = folder(data, &rules);
        let found = inferred(folder.path(), "--rules none");
        let expected = ["a is out", "c is out"];
        assert_eq!(found, expected.map(str::to_owned).into(), "{rules}");
    }
    // Without a step, the second one depends on whether :b is a node, which it makes true.
    let same = rules(&[(":a", ":b"), (":b", ":b")]);
    let alone = folder(data, &same);
    let found = inferred(alone.path(), "--rules none");
    assert_eq!(found, ["a is out", "b is out"].map(str::to_owned).into());
    let ordered = folder(data, &in_order(":U0 , :U1", &same));
    let output = run(ordered.path(), "--rules none");
    let found = errors(&output);
    assert!(
        found.contains("U1") && found.contains("reads what it concludes itself"),
        "{found}"
    );
}
