use super::{InferenceRules, Purpose};
use crate::{
    reasoning::Layer,
    shacl::{IllFormed, ShapeError, ShapeProblem, Shapes, tests::graph},
    sparql_rl::RuleLimits,
};

/// Declares the prefix that the queries need.
const DECLARED: &str = ": a sh:ShapesGraph ;
    sh:declare [ sh:prefix \"\" ; sh:namespace \"http://example.org/\"^^xsd:anyURI ] .\n";
const COPY: &str = "a sh:SPARQLRule ; sh:construct \"CONSTRUCT { ?x :q ?y } WHERE { ?x :p ?y }\"";

fn read_for(turtle: &str, purpose: Purpose) -> Result<Option<InferenceRules>, ShapeError> {
    let graph = graph(&format!("{DECLARED}{turtle}"));
    InferenceRules::read(&graph, purpose, &RuleLimits::standard())
}
#[track_caller]
fn read(turtle: &str) -> InferenceRules {
    let rules = read_for(turtle, Purpose::Inference);
    let rules = rules.unwrap_or_else(|error| panic!("{error}\n{turtle}"));
    rules.unwrap()
}
#[track_caller]
fn error(turtle: &str) -> ShapeError {
    match read_for(turtle, Purpose::Inference) {
        Err(error) => error,
        Ok(rules) => panic!("{rules:?}\n{turtle}"),
    }
}
/// How many rules the program of each layer has.
fn sizes(rules: &InferenceRules) -> Vec<usize> {
    rules
        .program
        .layers()
        .iter()
        .map(|layer| layer.programs().map(|program| program.rules()).sum())
        .collect()
}

#[test]
fn a_rule_becomes_one_for_each_target() {
    let this = "a sh:SPARQLRule ; sh:construct \"CONSTRUCT { $this :q ?y } { $this :p ?y }\"";
    // The nodes that name the shape themselves count as well.
    let rules = read(&format!(
        ":S a sh:NodeShape ; sh:targetClass :C, :D ; sh:targetNode :a, 1 ;
           sh:targetSubjectsOf :p ; sh:targetObjectsOf :p ; sh:rule [ {this} ] .
         :T a sh:NodeShape ; sh:targetClass :C ; sh:rule [ {this} ] ."
    ));
    assert_eq!(rules.rules, 2);
    // A literal is no subject, but its rule is there.
    assert!(sizes(&rules)[0] >= 8, "{:?}", sizes(&rules));
    let classes: Vec<_> = rules
        .program
        .whole()
        .subclasses()
        .map(|(_, class)| class)
        .collect();
    assert_eq!(classes, ["http://example.org/C", "http://example.org/D"]);
    // A shape rule without targets has nothing to do, and is no global rule.
    let rules = read(&format!(
        "[ sh:targetNode :a ; sh:deactivated true ; sh:rule [ {this} ] ] ."
    ));
    assert_eq!((rules.rules, sizes(&rules)), (1, vec![0]));
}
#[test]
fn layers_are_in_the_order_of_their_numbers() {
    let rules = read(&format!(
        ":A {COPY} ; sh:layer 10 . :B {COPY} . :C {COPY} ; sh:layer 0.0 ; sh:order 7 .
         :D {COPY} ; sh:layer -1.5 . :E {COPY} ; sh:layer 1.50 . :F {COPY} ; sh:layer 1.5 ."
    ));
    assert_eq!((rules.rules, sizes(&rules)), (6, vec![1, 2, 2, 1]));
    for layer in rules.program.layers() {
        let Layer::Together(program) = layer else {
            panic!("the order of these rules makes no difference");
        };
        assert_eq!(program.constants(), rules.program.whole().constants());
    }
}
#[test]
fn deactivated_rules_do_not_have_to_be_correct() {
    let off = "[] a sh:SPARQLRule ; sh:construct \"SELECT\" ; sh:deactivated true .";
    assert!(read_for(off, Purpose::Inference).unwrap().is_none());
    let rules = read(&format!("{off} :A {COPY} ."));
    assert_eq!(rules.rules, 1);
}
#[test]
fn a_template_has_parameters() {
    let template = ":T a sh:SPARQLRuleTemplate ; rdfs:subClassOf sh:Rule ;
        sh:parameter [ sh:path :from ; sh:nodeKind sh:IRI ], [ sh:path :label ; sh:optional true ] ;
        sh:construct \"CONSTRUCT { ?y $from ?x ; :label $label } WHERE { ?x $from ?y }\" .";
    let rules = read(&format!(
        "{template} :A a :T ; :from :p . :B a :T ; :from :q ; :label 1 ."
    ));
    // The first one has no label.
    assert_eq!((rules.rules, sizes(&rules)), (2, vec![3]));
    // Also through a class below the template.
    let below = format!("{template} :U rdfs:subClassOf :T . :S sh:rule [ a :U ; :from :p ] .");
    assert_eq!(read(&below).rules, 1);
    // Its parameters are no shapes.
    let shapes = Shapes::read(&graph(&format!(
        "{DECLARED}{template} :A a :T ; :from :p ."
    )));
    assert!(shapes.unwrap().is_empty());
    for (rule, reason) in [
        ("a :T", IllFormed::Missing),
        ("a :T ; :from :p, :q", IllFormed::SeveralValues),
    ] {
        let found = error(&format!("{template} :A {rule} ."));
        assert_eq!(found.problem(), &ShapeProblem::IllFormed(reason));
        assert_eq!(found.property().as_str(), "http://example.org/from");
    }
    let alone = template.replace("rdfs:subClassOf sh:Rule ;", "");
    let found = error(&format!("{alone} :S sh:rule [ a :T ; :from :p ] ."));
    assert_eq!(
        found.problem(),
        &ShapeProblem::IllFormed(IllFormed::NoRuleClass)
    );
}
#[test]
fn prefixes_come_from_where_a_rule_says() {
    let rule = "sh:construct \"CONSTRUCT { ?x other:q ?y } WHERE { ?x other:p ?y }\"";
    let other = "sh:declare [ sh:prefix \"other\" ; sh:namespace \"http://example.org/other#\" ]";
    // Through a version and an import. The graph is none whose prefixes are for all.
    let graphs = format!(":G owl:versionIRI :G1 ; owl:imports :H . :H {other} .")
        .replace("owl:", "<http://www.w3.org/2002/07/owl#")
        .replace("#versionIRI", "#versionIRI>")
        .replace("#imports", "#imports>");
    let named = format!("{graphs} [] a sh:SPARQLRule ; sh:prefixes :G1 ; {rule} .");
    let constants = read(&named).program;
    let text = format!("{:?}", constants.whole().constants());
    assert!(text.contains("http://example.org/other#p"), "{text}");
    let found = error(&format!("{graphs} [] a sh:SPARQLRule ; {rule} ."));
    assert!(matches!(found.problem(), ShapeProblem::Query(_)), "{found}");
    // The same prefix again is no problem, and another meaning is one.
    let again = ":H a sh:RulesGraph ; sh:declare [ sh:prefix \"\" ; sh:namespace";
    read(&format!("{again} \"http://example.org/\" ] . :A {COPY} ."));
    let found = error(&format!("{again} \"http://example.org/x\" ] . :A {COPY} ."));
    assert_eq!(
        found.problem(),
        &ShapeProblem::IllFormed(IllFormed::Conflict)
    );
}
#[test]
fn an_entailment_names_the_rules() {
    let rules = format!(
        ":All a sh:RuleSet ; sh:includesRuleSet :One . :One a sh:RuleSet ; sh:hasRule :A ;
           sh:includesRuleSet :All . :A {COPY} . :B {COPY} . :C {COPY} ."
    );
    let count = |more: &str, purpose| {
        let read = read_for(&format!("{rules} {more}"), purpose);
        read.unwrap().map_or(0, |rules| rules.rules)
    };
    for (more, inference, validation) in [
        ("", 3, 0),
        (":G sh:entailment sh:RulesEntailment .", 3, 3),
        (":G sh:entailment :All .", 1, 1),
        (":G sh:entailment :All, sh:RulesEntailment .", 3, 3),
    ] {
        assert_eq!(count(more, Purpose::Inference), inference, "{more}");
        assert_eq!(count(more, Purpose::Validation), validation, "{more}");
        Shapes::read(&graph(&format!("{rules} {more}"))).unwrap();
    }
    let found = error(&format!("{rules} :G sh:entailment :Unknown ."));
    assert_eq!(found.problem(), &ShapeProblem::Unsupported);
}
#[test]
fn a_rule_set_can_ask_for_the_order_of_sparql_rl() {
    let not = "a sh:SPARQLRule ;
        sh:construct \"CONSTRUCT { ?x :r 1 } WHERE { ?x :p ?y FILTER NOT EXISTS { ?x :q ?z } }\"";
    let set = ":Set a sh:RuleSet ; sh:ruleProcessor \"SRL\" ; sh:hasRule :A, :N .";
    let rules = read(&format!("{set} :A {COPY} . :N {not} ."));
    assert_eq!((rules.rules, rules.program.layers().len()), (2, 1));
    assert!(rules.program.whole().has_negation());
    // Subclasses are those of the shapes graph.
    let set = ":Set a sh:RuleSet ; sh:ruleProcessor \"SRL 1.2\" ; sh:hasRule :A .";
    let target = ":E rdfs:subClassOf :D . :D rdfs:subClassOf :C . :S sh:targetClass :C ;";
    let rules = read(&format!("{set} {target} sh:rule :A . :A {COPY} ."));
    assert_eq!(sizes(&rules), [4]);
    assert_eq!(rules.program.whole().subclasses().count(), 0);

    let found = error(&format!("{set} :A {COPY} . :B {COPY} ."));
    assert_eq!(found.problem(), &ShapeProblem::ProcessorOfSome);
    let found = error(&format!("{set} :A {COPY} ; sh:layer 1 ."));
    assert_eq!(
        found.problem(),
        &ShapeProblem::IllFormed(IllFormed::UpToProcessor)
    );
    let circle = not.replace("?x :r 1", "?x :q 1");
    let found = error(&format!("{set} :A {circle} ."));
    assert!(
        matches!(found.problem(), ShapeProblem::RuleSet(_)),
        "{found}"
    );
}
#[test]
fn what_cannot_run_is_refused() {
    let temporary = "CONSTRUCT { ?x sh:tempTriple true } WHERE { ?x a :C }";
    for (rules, problem) in [
        (
            format!(":A {COPY} ; sh:runOnce 1 ."),
            ShapeProblem::IllFormed(IllFormed::NotA("xsd:boolean")),
        ),
        (
            format!(":A {COPY} ; sh:condition :S ."),
            ShapeProblem::Unsupported,
        ),
        (
            format!(":A {COPY} ; sh:expectedPredicate :p ."),
            ShapeProblem::Unsupported,
        ),
        (
            format!(":S sh:targetWhere [] ; sh:rule [ {COPY} ] ."),
            ShapeProblem::Unsupported,
        ),
        (
            format!(":A {COPY} ; sh:ruleProcessor \"SRL\" ."),
            ShapeProblem::Processor,
        ),
        (
            format!(":X a sh:RuleSet ; sh:ruleProcessor :Other . :A {COPY} ."),
            ShapeProblem::Processor,
        ),
        (
            ":A a sh:TripleRule ; sh:subject :a .".to_owned(),
            ShapeProblem::Unsupported,
        ),
        (
            ":S sh:rule [ a :Unknown ] .".to_owned(),
            ShapeProblem::RuleType,
        ),
        (":S sh:rule :Nothing .".to_owned(), ShapeProblem::RuleType),
        (
            ":A a sh:SPARQLRule .".to_owned(),
            ShapeProblem::IllFormed(IllFormed::Missing),
        ),
        (
            format!(":A {COPY} ; sh:layer \"1\" ."),
            ShapeProblem::IllFormed(IllFormed::NotA("xsd:integer or xsd:decimal")),
        ),
    ] {
        let found = error(&rules);
        assert_eq!(found.problem(), &problem, "{rules}");
    }
    let declared = "[] a sh:DataGraph ; sh:declare [ sh:prefix \"sh\" ;
        sh:namespace \"http://www.w3.org/ns/shacl#\" ] .";
    let found = error(&format!(
        "{declared} :A a sh:SPARQLRule ; sh:construct \"{temporary}\" ."
    ));
    assert!(
        found
            .to_string()
            .ends_with("sh:tempTriple is not supported yet"),
        "{found}"
    );
}
/// How many rules the steps of each layer have: those that are made once, and the others.
fn steps(rules: &InferenceRules) -> Vec<[Vec<usize>; 2]> {
    let layers = rules.program.layers().iter();
    let layers = layers.map(|layer| {
        let Layer::InSteps { once, repeated } = layer else {
            panic!("the order of these rules matters");
        };
        [once, repeated].map(|steps| steps.iter().map(|step| step.rules()).collect())
    });
    layers.collect()
}
#[test]
fn a_layer_runs_in_steps_if_the_order_matters() {
    let not = "a sh:SPARQLRule ; sh:construct \"CONSTRUCT { ?x :r 1 } { ?x :p 1 \
        FILTER NOT EXISTS { ?x :q 1 } }\"";
    let rules = read(&format!(
        ":A {COPY} . :B {not} ; sh:order -1 . :C {COPY} ; sh:order 0.0 . :D {COPY} ; sh:order 2 .
         :E {COPY} ; sh:layer 1 ; sh:runOnce true ; sh:order 3 .
         :F {COPY} ; sh:layer 1 ; sh:runOnce true ."
    ));
    assert_eq!(
        steps(&rules),
        [[vec![], vec![1, 2, 1]], [vec![1, 1], vec![]]]
    );
}
