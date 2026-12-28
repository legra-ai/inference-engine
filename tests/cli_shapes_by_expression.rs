//! Constraints whose expression gives the shapes of the values: `sh:nodeByExpression`.
#![cfg(feature = "cli")]
mod checked;
use checked::{check, run};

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
        (":Nowhere", "the IRI of a shape"),
        ("[ shnex:pathValues :time ]", "the IRI of a shape"),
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
