use super::{InferenceRules, Purpose};
use crate::{
    reasoning::Layer,
    shacl::{
        EvaluationFailure, IllFormed, ShapeError, ShapeProblem, Shapes, UnsupportedCase,
        tests::graph,
    },
    sparql_rl::RuleLimits,
};
use std::collections::BTreeSet;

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
        // The property that its rules read, and the one that they conclude.
        assert_eq!(program.constants().len(), 2);
    }
}
#[test]
fn a_step_has_only_its_own_constants() {
    let steps = |rules: usize| {
        let rule = |number| {
            format!(
                ":S{number} sh:targetClass :C{number} ; sh:rule [ a sh:SPARQLRule ;
                    sh:order {number} ; sh:condition [ sh:minCount 0 ; sh:path :p ] ;
                    sh:construct \"CONSTRUCT {{ $this :q{number} ?y }} {{ $this :p{number} ?y }}\" ] .\n"
            )
        };
        let rules = read(&(0..rules).map(rule).collect::<String>());
        let layers = rules.program.layers().iter();
        // bounded: the rules of this test.
        let steps = layers
            .flat_map(Layer::programs)
            .map(|step| step.constants().len());
        steps.collect::<Vec<_>>()
    };
    assert_eq!(steps(20), steps(40)[..20]);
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
    let is_syntax = matches!(found.problem(), ShapeProblem::Constraint(_));
    assert!(is_syntax, "{found}");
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
            ShapeProblem::NothingKnown,
        ),
        (
            format!(":A {COPY} ; sh:condition 1 ."),
            ShapeProblem::IllFormed(IllFormed::NoShape),
        ),
        // It has no effect on a rule without a shape, and has to be well-formed there too.
        (
            format!(":A {COPY} ; sh:condition [ sh:js [] ] ."),
            ShapeProblem::Unsupported,
        ),
        (
            format!(
                ":X a sh:RuleSet ; sh:ruleProcessor \"SRL\" ; sh:hasRule :A .
                 :S sh:targetNode :a ; sh:rule :A . :A {COPY} ; sh:condition [ sh:class :C ] ."
            ),
            ShapeProblem::Unsupported,
        ),
        (
            format!(
                ":X a sh:RuleSet ; sh:ruleProcessor \"SRL\" ; sh:hasRule :A .
                 :A {COPY} ; sh:expectedPredicate :p ."
            ),
            ShapeProblem::IllFormed(IllFormed::UpToProcessor),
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
        "{declared} :X a sh:RuleSet ; sh:ruleProcessor \"SRL\" ; sh:hasRule :A .
         :A a sh:SPARQLRule ; sh:construct \"{temporary}\" ."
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
        let Layer::InSteps { once, repeated, .. } = layer else {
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

/// A triple rule of a shape with this object.
fn with_object(object: &str) -> String {
    format!(
        "@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .
         @prefix sparql: <http://www.w3.org/ns/sparql#> .
         :S sh:targetClass :C ; sh:rule [ a sh:TripleRule ; sh:predicate :q ; sh:object {object} ] ."
    )
}
#[test]
fn a_triple_rule_becomes_one_for_each_way_to_a_triple() {
    // Each is for the instances of the class, and for the nodes that name the shape.
    for (object, ways) in [
        (":a", 1),
        ("(1 2 3)", 3),
        ("[ shnex:var \"other\" ]", 0),
        ("[ shnex:distinct (1 1 2) ]", 2),
        ("[ shnex:pathValues ( :p :p [ sh:inversePath :p ] ) ]", 1),
        (
            "[ shnex:pathValues [ sh:alternativePath ( :p ( :p :r ) ) ] ]",
            2,
        ),
        ("[ shnex:pathValues [ sh:zeroOrOnePath :p ] ]", 2),
        ("[ shnex:pathValues ( :p [ sh:zeroOrMorePath :p ] ) ]", 1),
        (
            "[ shnex:pathValues [ sh:oneOrMorePath [ sh:alternativePath ( :p :r ) ] ] ]",
            1,
        ),
        // A literal has no properties, and can be the value of one.
        ("[ shnex:pathValues :p ; shnex:focusNode 1 ]", 0),
        (
            "[ shnex:pathValues [ sh:inversePath :p ] ; shnex:focusNode 1 ]",
            1,
        ),
        // One for some and one for none.
        ("[ shnex:count [ shnex:pathValues :p ] ]", 2),
        (
            "[ shnex:count [ shnex:pathValues :p ; shnex:focusNode :a ] ]",
            1,
        ),
        ("[ shnex:count (1 1) ]", 1),
        ("[ shnex:exists [ shnex:pathValues :p ] ]", 2),
        (
            "[ shnex:if [ shnex:exists [ shnex:pathValues :p ] ] ; shnex:then 1 ]",
            1,
        ),
        ("[ shnex:if true ; shnex:then 1 ; shnex:else (2 3) ]", 1),
        (
            "[ shnex:if \"1\"^^xsd:boolean ; shnex:then 1 ; shnex:else (2 3) ]",
            2,
        ),
    ] {
        let rules = read(&with_object(object));
        let count: usize = sizes(&rules).iter().sum();
        // A rule can need others to find what is absent, or to count.
        let heads = rules.program.whole().concluding();
        assert_eq!(heads, 2 * ways, "{object}: {count} rules");
    }
    // Without a focus node, what is left out is no node.
    let rules = read(":A a sh:TripleRule ; sh:subject :a ; sh:predicate :p .");
    assert_eq!(sizes(&rules), [0]);
}
#[test]
fn expressions_that_cannot_be_used_are_refused() {
    use ShapeProblem::{Failure, IllFormed as Ill, TooLarge, Unsupported, UnsupportedCase as Case};
    let deep = format!("{} 1 {}", "[ shnex:distinct ".repeat(70), "]".repeat(70));
    let wide = "[ sh:alternativePath ( :p :r ) ] ".repeat(20);
    let endless = "_:a . _:a shnex:distinct _:a . :X sh:deactivated true";
    let all = [
        ("[]", "object", ShapeProblem::NothingKnown),
        ("[ shnex:exists [] ]", "exists", ShapeProblem::NothingKnown),
        (
            "[ shnex:limit 1 ; shnex:nodes (1 2) ]",
            "limit",
            Unsupported,
        ),
        ("[ sparql:rand () ]", "rand", Unsupported),
        (
            "[ shnex:count [ shnex:distinct [ shnex:concat ( [ shnex:pathValues :p ] 1 ) ] ] ]",
            "count",
            Case(UnsupportedCase::MixedSet),
        ),
        (
            "[ shnex:count [ shnex:instancesOf (:A :B) ] ]",
            "count",
            Case(UnsupportedCase::SeveralClasses),
        ),
        (
            "[ shnex:if [ shnex:pathValues :p ] ; shnex:then 1 ]",
            "if",
            Case(UnsupportedCase::Condition),
        ),
        (
            "[ shnex:exists [ shnex:if [ shnex:exists [ shnex:pathValues :p ] ] ;
                shnex:else [ shnex:pathValues :r ] ] ]",
            "exists",
            Case(UnsupportedCase::Calculated),
        ),
        (
            "[ sparql:coalesce ( [ shnex:concat ( [ shnex:pathValues :p ] 1 ) ] 1 ) ]",
            "concat",
            Case(UnsupportedCase::ListWithErrors),
        ),
        (
            "[ sparql:coalesce ( [ shnex:distinct [ shnex:concat ( [ shnex:pathValues :p ] 1 ) ] ] 1 ) ]",
            "distinct",
            Case(UnsupportedCase::ListWithErrors),
        ),
        (
            "[ sparql:coalesce ( [ shnex:count [ sparql:str ( [ shnex:pathValues :p ] ) ] ] 1 ) ]",
            "count",
            Case(UnsupportedCase::PartWithErrors),
        ),
        (
            "[ shnex:pathValues [ sh:zeroOrMorePath :p ] ; shnex:focusNode <<( :a :p :b )>> ]",
            "pathValues",
            Unsupported,
        ),
        (
            "[ shnex:pathValues :p ; shnex:focusNode (:a :b) ]",
            "focusNode",
            Failure(EvaluationFailure::SeveralFocusNodes),
        ),
        (
            "[ shnex:instancesOf (:A 1) ]",
            "instancesOf",
            Failure(EvaluationFailure::NoClass),
        ),
        (
            "[ shnex:pathValues :p ; :q 1 ]",
            "q",
            Ill(IllFormed::NoPart),
        ),
        (
            "[ shnex:count 1, 2 ]",
            "count",
            Ill(IllFormed::SeveralValues),
        ),
        ("[ shnex:if true ]", "then", Ill(IllFormed::Missing)),
        (
            "[ shnex:var 1 ]",
            "var",
            Ill(IllFormed::NotA("name of type xsd:string")),
        ),
        (
            "[ shnex:pathValues 1 ]",
            "pathValues",
            Ill(IllFormed::NoPath),
        ),
        (
            "[ shnex:pathValues ( :p ) ]",
            "pathValues",
            Ill(IllFormed::NoPath),
        ),
        (
            "( [ shnex:var \"focusNode\" ] )",
            "object",
            Ill(IllFormed::NoExpression),
        ),
        ("1, 2", "object", Ill(IllFormed::SeveralValues)),
        (deep.as_str(), "distinct", TooLarge),
        (endless, "distinct", TooLarge),
    ];
    for (object, property, problem) in all {
        let text = match object.strip_suffix(" . :X sh:deactivated true") {
            Some(endless) => {
                let (object, rest) = endless.split_once(" . ").unwrap();
                format!("{} {rest} .", with_object(object))
            }
            None => with_object(object),
        };
        let found = error(&text);
        assert_eq!(found.problem(), &problem, "{object}: {found}");
        assert!(found.property().as_str().ends_with(property), "{found}");
    }
    let wide = with_object(&format!("[ shnex:pathValues ( {wide} ) ]"));
    assert_eq!(*error(&wide).problem(), ShapeProblem::TooManyRules(10_000));
    let global = ":A a sh:TripleRule ; sh:subject :a ; sh:predicate :p ; sh:object
        [ <http://www.w3.org/ns/shacl-node-expr#var> \"focusNode\" ] .";
    let failure = Failure(EvaluationFailure::NoFocusNode);
    assert_eq!(*error(global).problem(), failure);
    // A shape says how to calculate the property, so its values are not only those of the data.
    let derived = with_object("[ shnex:pathValues :p ]") + " [ sh:path :p ; sh:values 1 ] .";
    let found = error(&derived);
    let ShapeProblem::ReadsCalculated(property) = found.problem() else {
        panic!("{found}");
    };
    assert!(property.as_str().ends_with("/p"), "{found}");
    let both = ":A a sh:TripleRule, sh:SPARQLRule ; sh:construct \"\" .";
    assert_eq!(*error(both).problem(), Unsupported);
    let ordered = ":X a sh:RuleSet ; sh:ruleProcessor \"SRL\" ; sh:hasRule :A .
        :A a sh:TripleRule ; sh:subject :a ; sh:predicate :p ; sh:object :b .";
    assert_eq!(*error(ordered).problem(), ShapeProblem::ProcessorOfSparql);
}
#[test]
fn a_rule_set_with_facts_that_are_no_result_runs_in_steps() {
    let shape = ":S sh:targetClass :C ; sh:property [ sh:path :r ; sh:values 1 ] .";
    let rules = read(&format!(
        "{shape} :A {COPY} ; sh:expectedPredicate :r . :B {COPY} ; sh:layer 1 ."
    ));
    let [Layer::InSteps { expected, .. }, _] = rules.program.layers() else {
        panic!("the expected facts have a step of their own");
    };
    assert!(expected.is_some());
    assert!(!rules.program.drafts().is_empty());
    let temporary =
        read(":A a sh:TripleRule ; sh:subject :a ; sh:predicate sh:tempTriple ; sh:object true .");
    assert!(!temporary.program.drafts().is_empty());
    // Nothing is taken back here, so the graph itself is enough.
    assert!(read(&format!(":A {COPY} .")).program.drafts().is_empty());
}
#[test]
fn equal_conditions_have_one_number() {
    let this = "a sh:SPARQLRule ; sh:construct \"CONSTRUCT { $this :q 1 } { $this :p 1 }\"";
    let rules = read(&format!(
        ":S sh:targetNode :a ; sh:rule [ {this} ; sh:condition :C, :D ],
             [ {this} ; sh:condition :D, :C, :Off ], [ {this} ; sh:condition :D ],
             [ {this} ; sh:condition :Off ] .
         :T sh:targetClass :K ; sh:rule [ {this} ; sh:condition :D ] .
         :G {this} ; sh:condition :C .
         :C sh:class :K . :D sh:nodeKind sh:IRI . :Off sh:in () ; sh:deactivated true ."
    ));
    let conditions = rules.conditions.as_ref().unwrap();
    let numbers = conditions.roots.iter().map(|(_, number)| *number);
    assert_eq!(numbers.collect::<BTreeSet<_>>(), BTreeSet::from([0, 1]));
    assert_eq!(rules.program.whole().conforming().count(), 2);
    assert!(matches!(rules.program.layers(), [Layer::InSteps { .. }]));
    let without = read(&format!(
        ":S sh:targetNode :a ; sh:rule [ {this} ; sh:condition :C ] . :C sh:class :K ; sh:deactivated true ."
    ));
    assert!(without.conditions.is_none());
    assert!(matches!(without.program.layers(), [Layer::Together(_)]));
}
/// Shapes and conditions can have queries, and a query that cannot run is named before the run.
#[test]
fn queries_that_cannot_run_are_refused() {
    for (query, is_good) in [
        ("SELECT $this WHERE { $this :p ?y }", true),
        ("SELECT $this WHERE { GRAPH ?g { $this :p ?y } }", false),
    ] {
        let query = format!("sh:sparql [ sh:select \"{query}\" ]");
        let conditions = format!(
            ":S sh:targetNode :a ; sh:rule :A .
             :A {COPY} ; sh:condition [ sh:node [ {query} ] ] ."
        );
        let read = read_for(&conditions, Purpose::Inference);
        let shapes = Shapes::read(&graph(&format!(
            "{DECLARED} :S sh:targetNode :a ; {query} ."
        )));
        if is_good {
            assert!(read.is_ok() && shapes.is_ok());
            continue;
        }
        for error in [read.unwrap_err(), shapes.unwrap_err()] {
            let ShapeProblem::UnsupportedQuery(reason) = error.problem() else {
                panic!("{error}");
            };
            assert!(reason.contains("GRAPH"), "{reason}");
        }
    }
}
#[test]
fn equal_checks_of_two_functions_are_both_there() {
    let object =
        "[ shnex:if [ shnex:exists [ shnex:pathValues :p ] ] ; shnex:then [ sparql:concat (
        [ :one ( ( 1 2 ) ) ] [ :two ( ( 1 2 ) ) ] [ :one ( ( 1 2 ) ) ] ) ] ]";
    let functions = ":one a sh:ListParameterExpressionFunction ; sh:bodyExpression \"x\" .
        :two a sh:ListParameterExpressionFunction ; sh:bodyExpression \"x\" .";
    let rules = read(&format!("{}{functions}", with_object(object)));
    let names = rules.checks.iter().map(|check| check.part.as_str());
    let names: Vec<_> = names.collect();
    let once = [
        "http://example.org/one",
        "http://example.org/two",
        "http://www.w3.org/ns/sparql#concat",
    ];
    // Instances of a class and those of its subclasses are two places with rules of their own.
    assert_eq!(names, [once, once].concat());
}
/// `:name` fails for a node with several values of `:q`, and `:never` has no result at all.
const FAILING: &str = ":name a sh:ListParameterExpressionFunction ;
        sh:bodyExpression [ sparql:str ( [ shnex:pathValues :q ] ) ] .
    :never a sh:ListParameterExpressionFunction ; sh:bodyExpression [ sparql:str ( ( 1 2 ) ) ] .";

#[test]
fn a_second_use_of_a_function_makes_no_second_check() {
    // `concat` can fail itself, so only those in the function count.
    let checks = |object: &str| {
        let rules = read(&format!("{}{FAILING}", with_object(object)));
        let parts = rules.checks.iter().map(|check| check.part.as_str());
        parts.filter(|part| part.ends_with("#str")).count()
    };
    let once = checks("[ :name () ]");
    assert!(once > 0);
    assert_eq!(
        checks("[ sparql:concat ( [ :name () ] [ :name () ] ) ]"),
        once
    );
}
#[test]
fn a_second_use_of_a_sum_makes_no_second_group() {
    let total = ":total a sh:ListParameterExpressionFunction ; sh:bodyExpression
        [ shnex:sum [ shnex:concat ( [ shnex:pathValues :p ] [ shnex:pathValues :q ] ) ] ] .";
    let of = |more: &str| {
        let sum = format!("[ sparql:plus ( [ :total () ] {more} ) ]");
        sizes(&read(&format!("{}{total}", with_object(&sum))))
    };
    assert_eq!(of("[ :total () ]"), of("1"));
}
/// The largest of some nodes and 5 is always there, so nothing asks whether it is absent.
#[test]
fn a_largest_node_that_is_always_there_needs_no_default() {
    let of = |nodes: &str, default: &str| {
        sizes(&read(&format!(
            "@prefix shnex: <http://www.w3.org/ns/shacl-node-expr#> .
            :S sh:targetClass :C ; sh:rule :R ; sh:property [ sh:path :p ; {default} sh:values
                [ shnex:max [ shnex:concat ( [ shnex:pathValues :a ] {nodes} ) ] ] ] .
            :R {COPY} ; sh:expectedPredicate :p ."
        )))
    };
    let default = "sh:defaultValue 0 ;";
    assert_eq!(of("5", default), of("5", ""));
    let nodes = "[ shnex:pathValues :b ]";
    assert_ne!(of(nodes, default), of(nodes, ""));
}
/// Without data nothing fails, so only the shapes can say it.
#[test]
fn a_function_that_always_fails_is_refused_after_a_use_under_a_condition() {
    let under = "[ shnex:if [ shnex:exists [ shnex:pathValues :p ] ] ; shnex:then [ :never () ] ]";
    read(&format!("{}{FAILING}", with_object(under)));
    let both = format!("[ shnex:concat ( {under} [ :never () ] ) ]");
    let error = error(&format!("{}{FAILING}", with_object(&both)));
    let several = ShapeProblem::Failure(EvaluationFailure::SeveralValues);
    assert_eq!(error.problem(), &several, "{error}");
}
