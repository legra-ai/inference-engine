//! Constraints whose expression gives the shapes of the values: `sh:nodeByExpression`.
#![cfg(feature = "cli")]
mod checked;
use checked::{PREFIXES, check, run};
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const DATA: &str = ":o1 a :O ; :set :d1 ; :time \"2010\" ; :next :o2 .
    :o2 a :O ; :set :d1 ; :time 2010 ; :next :o1 .
    :o3 a :O ; :set :d1 , :d2 ; :time \"2010\" .
    :o4 a :O .
    :x :has :o1 , :o2 . :y :has :o1 .
    :d1 :shape :NumberShape . :d2 :shape :LongShape .";
const SHAPES: &str = ":NumberShape a sh:NodeShape ;
        sh:property [ sh:path :time ; sh:nodeKind sh:Literal ; sh:maxInclusive 3000 ] .
    :LongShape a sh:NodeShape ; sh:property [ sh:path :time ; sh:minLength 5 ] .
    :OffShape a sh:NodeShape ; sh:deactivated true ; sh:class :None .
    ";
const ARGS: &str = "check data.ttl --shapes shapes.ttl";

fn of(shape: &str) -> Vec<String> {
    check(&format!("{SHAPES}{shape} ."), DATA)
}
/// As the example of the draft, in which the data says which shape an observation has.
#[test]
fn the_data_can_say_which_shape_counts() {
    let by_set = "sh:nodeByExpression [ shnex:pathValues ( :set :shape ) ]";
    let shape = format!(":S sh:targetClass :O ; {by_set}");
    // `:o3` does not conform to either of its two shapes, and `:o4` has none.
    assert_eq!(of(&shape), ["o1 o1", "o3 o3", "o3 o3"]);
    let output = run(&format!("{SHAPES}{shape} ."), DATA, ARGS);
    let text = String::from_utf8_lossy(&output.stdout);
    let source = |name: &str| {
        text.matches(&format!("sourceConstraint> <http://e.org/{name}>"))
            .count()
    };
    assert_eq!(
        (source("NumberShape"), source("LongShape")),
        (2, 1),
        "{text}"
    );
    assert_eq!(
        text.matches("NodeByExpressionConstraintComponent>").count(),
        3
    );
    assert!(!text.contains("resultPath"), "{text}");
}
/// The focus node of the expression is the value.
#[test]
fn it_is_about_each_value() {
    let shape = ":S sh:targetNode :x , :y ; sh:property [ sh:path :has ;
        sh:nodeByExpression [ shnex:pathValues ( :set :shape ) ] ]";
    assert_eq!(of(shape), ["x o1", "y o1"]);
    let output = run(&format!("{SHAPES}{shape} ."), DATA, ARGS);
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        text.matches("resultPath> <http://e.org/has>").count(),
        2,
        "{text}"
    );
}
#[test]
fn a_name_is_the_shape_itself() {
    let shape = |by: &str| of(&format!(":S sh:targetClass :O ; {by}"));
    let by_expression = shape("sh:nodeByExpression :NumberShape");
    assert_eq!(by_expression, shape("sh:node :NumberShape"));
    assert_eq!(by_expression, ["o1 o1", "o3 o3"]);
    // Every node conforms to a shape that is out of use.
    assert_eq!(shape("sh:nodeByExpression :OffShape"), Vec::<String>::new());
    let query = "sh:nodeByExpression [ sh:select
        \"SELECT ?s { $this <http://e.org/set> ?d . ?d <http://e.org/shape> ?s }\" ]";
    assert_eq!(shape(query), ["o1 o1", "o3 o3", "o3 o3"]);
}
#[test]
fn it_works_in_nested_shapes() {
    let by_set = "sh:nodeByExpression [ shnex:pathValues ( :set :shape ) ]";
    let shape = |constraint: String| of(&format!(":S sh:targetClass :O ; {constraint}"));
    assert_eq!(shape(format!("sh:not [ {by_set} ]")), ["o2 o2", "o4 o4"]);
    assert_eq!(shape(format!("sh:node [ {by_set} ]")), ["o1 o1", "o3 o3"]);
    // One expression leads to a shape with another one.
    let inner = format!(":T a sh:NodeShape ; {by_set} . ");
    let outer = format!("{inner} :S sh:targetClass :O ; sh:nodeByExpression :T");
    assert_eq!(of(&outer), ["o1 o1", "o3 o3"]);
    let condition =
        ":S sh:targetClass :O ; sh:class :None ; sh:condition [ sh:nodeByExpression :NumberShape ]";
    assert_eq!(of(condition), ["o2 o2", "o4 o4"]);
}
#[test]
fn what_is_no_shape_leaves_no_report() {
    for (by, reason) in [
        (
            ":Nowhere",
            "gives <http://e.org/Nowhere>, which is not the IRI of a shape",
        ),
        ("[ shnex:pathValues :time ]", "gives \"2010\", which is not"),
        (":S", "refer to themselves"),
    ] {
        let shapes = format!("{SHAPES}:S sh:targetNode :o1 ; sh:nodeByExpression {by} .");
        let output = run(&shapes, DATA, ARGS);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{by}: {errors}");
        assert!(
            errors.contains(reason) && errors.contains("/o1>"),
            "{errors}"
        );
        assert!(errors.contains("sh:nodeByExpression"), "{errors}");
    }
}
/// The two nodes refer to each other, so the shape is asked about them again and again.
#[test]
fn a_circle_in_the_data_ends() {
    let shapes = ":S sh:targetNode :o1 ;
        sh:property [ sh:path :next ; sh:nodeByExpression :S ] .";
    let output = run(shapes, DATA, ARGS);
    assert_eq!(output.status.code(), Some(2));
    let straight = DATA.replace(" ; :next :o1", "");
    assert_eq!(check(shapes, &straight), Vec::<String>::new());
}
#[test]
fn a_condition_of_a_rule_can_have_one() {
    let shapes = format!(
        "{SHAPES}:S sh:targetClass :O ; sh:rule [ a sh:TripleRule ; sh:subject sh:this ;
            sh:predicate :is ; sh:object :good ; sh:condition [ a sh:NodeShape ;
                sh:nodeByExpression :NumberShape ] ] ."
    );
    let output = run(&shapes, DATA, "data.ttl --shapes shapes.ttl");
    let errors = String::from_utf8_lossy(&output.stderr);
    let text = String::from_utf8_lossy(&output.stdout);
    let has = |node: &str| {
        text.contains(&format!(
            "<http://e.org/{node}> <http://e.org/is> <http://e.org/good>"
        ))
    };
    assert!(output.status.success(), "{errors}");
    assert_eq!(
        ["o1", "o2", "o3", "o4"].map(has),
        [false, true, false, true],
        "{errors}"
    );
}

/// Each node is reached in twice as many ways as the one before, and decided about only once.
#[test]
fn several_ways_to_a_node_take_no_longer() {
    let next = "[ sh:path :next ; sh:nodeByExpression :S ]";
    let last = "sh:property [ sh:path :last ; sh:maxCount 0 ]";
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        std::fs::write(folder.path().join(name), format!("{PREFIXES}{text}")).unwrap();
    };
    let chain = |length: usize| {
        let steps = (1..length).map(|n| format!(":n{n} :next :n{} .\n", n + 1));
        format!("{}:n{length} :last 1 .", steps.collect::<String>())
    };
    for (shapes, length, status) in [
        (
            format!(":S sh:targetNode :n1 ; {last} ; sh:property {next} , {next} ."),
            40,
            1,
        ),
        (
            format!(
                ":S sh:targetNode :n1 ; sh:condition :C ; {last} ; sh:property {next} .
                 :C a sh:NodeShape ; {last} ; sh:property {next} ."
            ),
            40,
            // The last node does not meet the condition, so its shape is not for it.
            0,
        ),
        // This is too deep, and has to end as well.
        (
            format!(":S sh:targetNode :n1 ; sh:property {next} , {next} ."),
            80,
            2,
        ),
    ] {
        write("shapes.ttl", &shapes);
        write("data.ttl", &chain(length));
        let mut child = Command::new(env!("CARGO_BIN_EXE_inference-engine"))
            .current_dir(folder.path())
            .args([
                "check",
                "data.ttl",
                "--shapes",
                "shapes.ttl",
                "-o",
                "out.nq",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let ended = loop {
            if let Some(ended) = child.try_wait().unwrap() {
                break ended;
            }
            if start.elapsed() > Duration::from_secs(100) {
                child.kill().unwrap();
                panic!("no end: {shapes}");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(ended.code(), Some(status), "{shapes}");
    }
}
/// What was found out for one constraint counts for the others, with their own values.
#[test]
fn constraints_that_ask_the_same_have_results_of_their_own() {
    let shapes = format!(
        "{SHAPES}:S sh:targetNode :x , :y ; sh:property
            [ sh:path :has ; sh:nodeByExpression :NumberShape ] ,
            [ sh:path ( :has :next ) ; sh:nodeByExpression :NumberShape ] ."
    );
    // Only `:x` reaches `:o1` over the longer path, too.
    assert_eq!(check(&shapes, DATA), ["x o1", "x o1", "y o1"]);
}
/// Which nodes a rule has marked as good, if its condition has this constraint.
fn good(others: &str, constraint: &str) -> (Option<i32>, String, Vec<String>) {
    let shapes = format!(
        "{SHAPES}{others}:S sh:targetClass :O ; sh:rule [ a sh:TripleRule ; sh:subject sh:this ;
            sh:predicate :is ; sh:object :good ; sh:condition [ a sh:NodeShape ;
                {constraint} ] ] ."
    );
    let output = run(&shapes, DATA, "data.ttl --shapes shapes.ttl");
    let text = String::from_utf8_lossy(&output.stdout);
    let end = " <http://e.org/is> <http://e.org/good>";
    let lines = text.lines().filter(|line| line.contains(end));
    let nodes = lines.filter_map(|line| line.strip_prefix("<http://e.org/")?.split('>').next());
    // bounded: by the small data here.
    let mut nodes: Vec<_> = nodes.map(str::to_owned).collect();
    nodes.sort();
    nodes.dedup();
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    (output.status.code(), errors, nodes)
}
/// The condition could need every shape, but does not get to this one.
#[test]
fn an_unsupported_shape_that_no_condition_gets_to_stops_no_rule() {
    let by = "sh:nodeByExpression :NumberShape";
    for other in [
        ":Script a sh:NodeShape ; sh:js [ sh:jsFunctionName \"f\" ] . ",
        // Another shape needs it.
        ":Script a sh:NodeShape ; sh:js [ sh:jsFunctionName \"f\" ] .
         :User a sh:NodeShape ; sh:node :Script . ",
    ] {
        let (status, errors, nodes) = good(other, by);
        assert_eq!(status, Some(0), "{errors}");
        assert_eq!(nodes, ["o2", "o4"], "{errors}");
    }
}
#[test]
fn an_unsupported_shape_that_a_condition_gets_to_is_refused() {
    let script = ":Script a sh:NodeShape ; sh:js [ sh:jsFunctionName \"f\" ] . ";
    // The expression gives it in the run, which has facts by then.
    for given in [":Script", ":User"] {
        let others = format!("{script}:User a sh:NodeShape ; sh:node :Script . ");
        let (status, errors, _) = good(&others, &format!("sh:nodeByExpression {given}"));
        // As for each run that fails. `check` would end with 2.
        assert_eq!(status, Some(1), "{given}: {errors}");
        assert!(
            errors.contains("/Script>") && errors.contains("sh:js"),
            "{errors}"
        );
    }
    // The condition itself needs it, whatever the expression gives. No rule can run.
    let both = "sh:node :Script ; sh:nodeByExpression :NumberShape";
    let (_, errors, nodes) = good(script, both);
    assert_eq!(nodes, Vec::<String>::new(), "{errors}");
    assert!(errors.contains("sh:js"), "{errors}");
    assert!(!errors.contains("can give any shape"), "{errors}");
}
#[test]
fn a_bad_shape_that_a_condition_could_need_is_explained() {
    let shapes = format!(
        "{SHAPES}:Bad a sh:NodeShape ; sh:minCount \"x\" .
        :S sh:targetClass :O ; sh:rule [ a sh:TripleRule ; sh:subject sh:this ;
            sh:predicate :is ; sh:object :good ; sh:condition [ a sh:NodeShape ;
                sh:nodeByExpression :NumberShape ] ] ."
    );
    let output = run(&shapes, DATA, "data.ttl shapes.ttl");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    assert!(errors.contains("/Bad>"), "{errors}");
    assert!(errors.contains("all shapes are read"), "{errors}");
}
/// The condition is decided first, and then others ask the same.
#[test]
fn what_a_condition_found_out_counts_for_the_others() {
    let data = ":m :before :good , :bad ; :next :good , :bad . :bad :wrong 1 .";
    let by = "sh:nodeByExpression :Q";
    let found = |constraint: &str| {
        let shapes = format!(
            ":Q a sh:NodeShape ; sh:property [ sh:path :wrong ; sh:maxCount 0 ] .
            :S sh:targetNode :m ; sh:property [ sh:path :next ; {constraint} ] ; sh:condition [
                sh:or ( [ sh:property [ sh:path :before ; {by} ] ] [ sh:nodeKind sh:IRI ] ) ] ."
        );
        check(&shapes, data)
    };
    assert_eq!(found(by), ["m bad"]);
    assert_eq!(found(&format!("sh:not [ {by} ]")), ["m good"]);
    let or = format!("sh:or ( [ {by} ] [ sh:class :None ] )");
    assert_eq!(found(&or), ["m bad"]);
    let condition = format!("sh:node [ sh:class :None ; sh:condition [ {by} ] ]");
    assert_eq!(found(&condition), ["m good"]);
}
#[test]
fn a_circle_ends_in_conditions_and_beside_what_is_known() {
    let status = |shapes: &str, data: &str| run(shapes, data, ARGS).status.code();
    let shapes = ":S sh:targetNode :o1 ; sh:condition :C .
        :C a sh:NodeShape ; sh:property [ sh:path :next ; sh:nodeByExpression :S ] .";
    assert_eq!(status(shapes, DATA), Some(2));
    // The chain that starts at `:n1` is known when `:next` leads to a part of it.
    let shapes = ":S sh:targetNode :m ;
        sh:condition [ sh:property [ sh:path :before ; sh:nodeByExpression :S ] ] ;
        sh:property [ sh:path :next ; sh:nodeByExpression :S ] .";
    let chain = ":n1 :next :n2 . :n2 :next :n3 . :m :before :n1 ; :next :n2 .";
    assert_eq!(status(shapes, chain), Some(0));
    let circle = format!("{chain} :m :next :o1 . :o1 :next :o2 . :o2 :next :o1 .");
    assert_eq!(status(shapes, &circle), Some(2));
}
/// Each step of the rules changes what the shape says about the next node.
#[test]
fn a_condition_of_a_rule_sees_what_rules_inferred() {
    let shapes = ":Ok a sh:NodeShape ; sh:property [ sh:path :ok ; sh:minCount 1 ] .
        :S sh:targetClass :O ; sh:rule [ a sh:TripleRule ; sh:subject sh:this ;
            sh:predicate :ok ; sh:object 1 ; sh:condition [ a sh:NodeShape ; sh:property [
                sh:path :next ; sh:minCount 1 ; sh:nodeByExpression :Ok ] ] ] .";
    let data = ":n1 a :O ; :next :n2 . :n2 a :O ; :next :n3 . :n3 a :O ; :next :n4 .
        :n4 :ok 1 . :x1 a :O ; :next :x2 . :x2 a :O .";
    let output = run(shapes, data, "data.ttl --shapes shapes.ttl");
    let errors = String::from_utf8_lossy(&output.stderr);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{errors}");
    let has = |node: &str| text.contains(&format!("<http://e.org/{node}> <http://e.org/ok> "));
    let found = ["n1", "n2", "n3", "n4", "x1", "x2"].map(has);
    assert_eq!(found, [true, true, true, true, false, false], "{errors}");
}
/// The data has no `:total`. The shape that the expression gives calculates it.
#[test]
fn a_calculated_value_decides_whether_a_node_conforms() {
    let shapes = |by: &str| {
        format!(
            ":T a sh:NodeShape ; sh:property [ sh:path :total ; sh:maxInclusive 5 ;
                sh:values [ shnex:pathValues ( :part :size ) ] ] .
            :S sh:targetNode :m ; sh:condition [ sh:or (
                [ sh:property [ sh:path :before ; {by} ] ] [ sh:nodeKind sh:IRI ] ) ] ;
                sh:property [ sh:path :next ; {by} ] , [ sh:path :next ; sh:not [ {by} ] ] ."
        )
    };
    let data = ":m :before :large ; :next :small , :large .
        :small :part [ :size 3 ] . :large :part [ :size 9 ] .";
    // `:large` does not conform to `:T`, and `:small` breaks the constraint that wants the opposite.
    let expected = ["m large", "m small"];
    assert_eq!(check(&shapes("sh:nodeByExpression :T"), data), expected);
    assert_eq!(check(&shapes("sh:node :T"), data), expected);
    // Another calculated value turns both around.
    let data = data.replace('9', "4").replace('3', "8");
    let output = run(&shapes("sh:nodeByExpression :T"), &data, ARGS);
    let text = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        text.matches("NodeByExpressionConstraintComponent>").count(),
        1
    );
}
/// Nothing can be known about such shapes before the expression runs.
#[test]
fn a_shape_that_cannot_be_used_fails_only_if_the_expression_gives_it() {
    let by_data = ":S sh:targetNode :a ; sh:nodeByExpression [ shnex:pathValues :shape ] .
        :Good a sh:NodeShape ; sh:property [ sh:path :p ; sh:maxCount 0 ] .";
    for (bad, reason) in [
        (":Bad a sh:NodeShape ; sh:js [] .", "sh:js"),
        (
            ":Bad a sh:NodeShape ; sh:node :Js . :Js a sh:NodeShape ; sh:js [] .",
            "sh:js",
        ),
        (":Bad a sh:NodeShape ; sh:property :Nowhere .", "/Nowhere>"),
    ] {
        let shapes = format!("{by_data} {bad}");
        let good = run(&shapes, ":a :shape :Good ; :p 1 .", ARGS);
        let errors = String::from_utf8_lossy(&good.stderr);
        assert_eq!(good.status.code(), Some(1), "{bad}: {errors}");
        let output = run(&shapes, ":a :shape :Bad ; :p 1 .", ARGS);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{bad}: {errors}");
        assert!(errors.contains(reason), "{bad}: {errors}");
    }
}
/// The set of severities counts for the shapes that an expression gives, too.
#[test]
fn the_severities_of_the_report_decide_about_the_given_shape() {
    let shapes = ":S sh:targetNode :a ; sh:nodeByExpression :T .
        :T a sh:NodeShape ; sh:property [ sh:path :p ; sh:maxCount 0 ; sh:severity sh:Info ] .";
    let status = |args: &str| run(shapes, ":a :p 1 .", args).status.code();
    assert_eq!(status(ARGS), Some(1));
    let violations = format!("{ARGS} --conformance-disallows violation");
    assert_eq!(status(&violations), Some(0));
}
