//! Cases that the text of the specifications decides. Most queries are those of the tests for
//! SHACL 1.2 SPARQL Extensions, folders `scope-interactions` and `pre-binding`.
use super::{Data, Solution, node, prepared, tight, triples, variables};
use crate::{engine::Settings, sparql_syntax::query::Prebound};
use rdf_structural_model::Term;

const PEOPLE: &str = ":a a :C ; :p :v . :b a :C . :c a :C .";
const FOCUS: [&str; 3] = [":a", ":b", ":c"];

/// A query for `$this`, with values for it.
pub(super) struct Asked<'q> {
    pub data: &'q str,
    pub starts: &'q [&'q str],
    pub constants: &'q [(&'q str, &'q str)],
}
impl Asked<'_> {
    pub fn prebound(&self) -> Prebound {
        let constants = self.constants.iter();
        let constants = constants.map(|(name, value)| (variables(&[name]).remove(0), node(value)));
        Prebound {
            columns: variables(&["this"]),
            constants: constants.collect(),
            ..Prebound::default()
        }
    }
    pub fn values(&self) -> Vec<Vec<Term>> {
        self.starts.iter().map(|start| vec![node(start)]).collect()
    }
    /// The same with much memory and with little.
    pub async fn select(&self, query: &str) -> Vec<Solution> {
        let plan = prepared(query, &self.prebound()).unwrap();
        let mut found = Vec::new();
        for settings in [Settings::default(), tight()] {
            let data = Data::load(settings, &triples(self.data)).await;
            found.push(data.select(&plan, 1, &self.values()).await);
        }
        assert_eq!(found[0], found[1], "{query}");
        found.remove(0)
    }
    pub async fn ask(&self, query: &str) -> Vec<usize> {
        let plan = prepared(query, &self.prebound()).unwrap();
        let data = Data::load(Settings::default(), &triples(self.data)).await;
        data.ask(&plan, 1, &self.values()).await
    }
    /// The starts of the solutions, each as often as it has one.
    pub async fn places(&self, query: &str) -> Vec<usize> {
        let found = self.select(query).await;
        found.into_iter().map(|(place, _)| place).collect()
    }
}
pub(super) fn people() -> Asked<'static> {
    Asked {
        data: PEOPLE,
        starts: &FOCUS,
        constants: &[],
    }
}
#[tokio::test]
async fn nodes_without_a_value_are_found_in_every_scope() {
    for pattern in [
        "OPTIONAL { $this :p ?present } FILTER(!BOUND(?present))",
        "$this a :C . OPTIONAL { $this :p ?present } FILTER(!BOUND(?present))",
        "OPTIONAL { { OPTIONAL { $this :p ?present } } } FILTER(!BOUND(?present))",
        "FILTER NOT EXISTS { $this :p ?present }",
        "FILTER NOT EXISTS { OPTIONAL { $this :p ?present } FILTER(BOUND(?present)) }",
        "FILTER EXISTS { OPTIONAL { $this :p ?present } FILTER(!BOUND(?present)) }",
        "{ FILTER NOT EXISTS { $this :p ?present } } UNION { FILTER(1 = 2) }",
        "OPTIONAL { $this (:p|:q) ?present } FILTER(!BOUND(?present))",
        "FILTER NOT EXISTS { FILTER EXISTS { $this :p ?present } }",
        "FILTER NOT EXISTS { { { $this :p ?present } } }",
    ] {
        let query = format!("SELECT $this WHERE {{ {pattern} }}");
        assert_eq!(people().places(&query).await, [1, 2], "{pattern}");
        assert_eq!(people().ask(&format!("ASK {{ {pattern} }}")).await, [1, 2]);
    }
}
#[tokio::test]
async fn an_empty_group_has_the_values_from_outside() {
    // 18.3.2.9 calls the begin of a group "the empty basic graph pattern", and SHACL joins
    // the values with every one. So do pre-binding-001 to -007.
    for (pattern, places) in [
        ("FILTER($this = :b)", &[1][..]),
        ("{ FILTER(false) } UNION { FILTER($this = :b) }", &[1]),
        (
            "{ { FILTER($this = :b) } FILTER(BOUND($this)) } FILTER(true)",
            &[1],
        ),
        ("BIND($this AS ?that) FILTER(?that = :b)", &[1]),
        (
            "{ FILTER(BOUND($this)) } $this :p :v . FILTER(BOUND($this))",
            &[0],
        ),
        (
            "OPTIONAL { $this :p ?any } FILTER(!BOUND(?any) && $this != :c)",
            &[1],
        ),
        ("VALUES ?value { :v :w } $this :p ?value", &[0]),
        ("", &[0, 1, 2]),
    ] {
        let query = format!("SELECT $this WHERE {{ {pattern} }}");
        assert_eq!(people().places(&query).await, places, "{pattern}");
    }
}
#[tokio::test]
async fn a_table_at_the_begin_of_a_group_takes_the_place_of_the_empty_pattern() {
    // Nothing is left that the values from outside are joined with.
    let query = "SELECT $this ?local WHERE { VALUES ?local { 1 } FILTER(?local = 1) }";
    let one = "\"1\"^^<http://www.w3.org/2001/XMLSchema#integer>".to_owned();
    let found = people().select(query).await;
    let expected = |place| (place, vec![None, Some(one.clone())]);
    assert_eq!(found, [0, 1, 2].map(expected));
}
#[tokio::test]
async fn constants_are_bound_like_other_values() {
    let asked = Asked {
        constants: &[("required", ":p"), ("wanted", ":v")],
        ..people()
    };
    let query = "ASK { OPTIONAL { $this $required ?present } FILTER(BOUND(?present)) }";
    assert_eq!(asked.ask(query).await, [0]);
    let query = "SELECT $wanted { $this ?any $wanted FILTER(?any = $required) }";
    let wanted = Some("<http://example.org/v>".to_owned());
    assert_eq!(asked.select(query).await, [(0, vec![wanted])]);
    let query = "ASK { FILTER EXISTS { $this $required $wanted } }";
    assert_eq!(asked.ask(query).await, [0]);
    let query = "ASK { VALUES ?x { 1 } FILTER(BOUND($required)) }";
    assert!(asked.ask(query).await.is_empty());
}
#[tokio::test]
async fn every_position_of_a_triple_can_have_a_value_from_outside() {
    let asked = Asked {
        data: ":s :p 1 . :s :q 2 . _:t :x :x . :r :about <<( :s :p 1 )>> ; :p 3 .
               _:n :p 4 . :list :first _:n .",
        starts: &[":p", ":q", ":absent", "<<( :s :p 1 )>>", "5"],
        constants: &[],
    };
    let query = "SELECT ?o { :s $this ?o }";
    assert_eq!(asked.places(query).await, [0, 1]);
    let query = "SELECT $this { OPTIONAL { :s $this ?o } FILTER(!BOUND(?o)) }";
    assert_eq!(asked.places(query).await, [2, 3, 4]);
    let query = "SELECT ?v { ?r :about $this ; :p ?v }";
    assert_eq!(asked.places(query).await, [3]);
    let query = "SELECT ?v { ?r :about <<( :s $this ?v )>> }";
    assert_eq!(asked.places(query).await, [0]);
    let query = "SELECT ?v { FILTER NOT EXISTS { ?r :about <<( $this :p ?v )>> } }";
    assert_eq!(asked.places(query).await, [0, 1, 2, 3, 4]);
    let query = "SELECT ?o { $this :p ?o }";
    assert!(asked.places(query).await.is_empty());
}
#[tokio::test]
async fn equal_starts_and_equal_solutions_all_count() {
    let asked = Asked {
        data: ":a :p :x , :y . :x :q 1 . :y :q 1 .",
        starts: &[":a", ":b", ":a"],
        constants: &[],
    };
    let query = "SELECT ?v { $this :p/:q ?v }";
    assert_eq!(asked.places(query).await, [0, 0, 2, 2]);
    // The nodes of a repeated path count once.
    let query = "SELECT ?v { $this (:p/:q)+ ?v }";
    assert_eq!(asked.places(query).await, [0, 2]);
    let query = "SELECT ?v { $this (:p|!:q) ?v }";
    assert_eq!(asked.places(query).await, [0, 0, 0, 0, 2, 2, 2, 2]);
}
#[tokio::test]
async fn a_path_of_no_length_between_variables_needs_a_node_of_the_graph() {
    // 18.5: "t in nodes(G)". A term that the query names needs none.
    let asked = Asked {
        data: ":a :p :b .",
        starts: &[":a", ":b", ":p", ":absent"],
        constants: &[],
    };
    let query = "SELECT ?v { $this :p* ?v }";
    assert_eq!(asked.places(query).await, [0, 0, 1]);
    let query = "SELECT ?v { $this :p? ?v }";
    assert_eq!(asked.places(query).await, [0, 0, 1]);
    let query = "SELECT ?v { :absent :p* ?v }";
    assert_eq!(asked.places(query).await, [0, 1, 2, 3]);
    let query = "SELECT * { :absent :p* $this }";
    assert_eq!(asked.places(query).await, [3]);
    // There is a variable between two steps, so also between two of no length.
    for path in [":p*/:p?", "(:p*/:p?)+", "(^:p*/:p?)+"] {
        let query = format!("SELECT ?v {{ :absent {path} ?v }}");
        assert!(asked.places(&query).await.is_empty(), "{path}");
        let query = format!("SELECT ?v {{ ?v {path} :absent }}");
        assert!(asked.places(&query).await.is_empty(), "{path}");
        let query = format!("ASK {{ :b {path} :b }}");
        assert_eq!(asked.ask(&query).await, [0, 1, 2, 3], "{path}");
    }
    for path in [":p*/:p?", "(:p*)+", "(:p*/:p?)*", "(:p|:p?)+"] {
        let query = format!("ASK {{ :absent {path} :absent }}");
        assert_eq!(asked.ask(&query).await, [0, 1, 2, 3], "{path}");
    }
}
#[tokio::test]
async fn the_last_table_is_joined_before_the_values_of_select() {
    let query = "SELECT (?n + 1 AS ?m) WHERE { $this :p ?v } VALUES ?n { 1 2 }";
    let number = |value| {
        let text = format!("\"{value}\"^^<http://www.w3.org/2001/XMLSchema#integer>");
        (0, vec![Some(text)])
    };
    assert_eq!(people().select(query).await, [number(2), number(3)]);
    for (table, places) in [
        ("?v { :v }", &[0][..]),
        ("?v { :w }", &[]),
        ("?v { }", &[]),
        ("(?v ?w) { (UNDEF 1) (:w 1) }", &[0]),
    ] {
        let query = format!("ASK {{ $this :p ?v }} VALUES {table}");
        assert_eq!(people().ask(&query).await, places, "{table}");
    }
}
#[test]
fn what_cannot_be_evaluated_is_refused_with_its_place() {
    let prebound = people().prebound();
    for (query, position, text) in [
        (
            "ASK { GRAPH ?g { ?a :p ?b } }",
            (1, 7),
            "GRAPH, but for GRAPH <urn:graph:base>,",
        ),
        ("ASK { ?a :p ?b FILTER(NOW() > ?b) }", (1, 16), "NOW"),
        ("ASK {\n BIND(UUID() AS ?b) }", (2, 2), "UUID"),
        (
            "ASK { ?x :p ?y FILTER EXISTS { BIND(1 AS ?x) } }",
            (1, 32),
            "?x",
        ),
        ("ASK { FILTER(RAND() > 0) }", (1, 7), "RAND"),
        (
            "CONSTRUCT { ?x :q ?y } { ?x :p ?y FILTER(?y < NOW()) }",
            (1, 35),
            "NOW",
        ),
        ("ASK { ?x :p ?y FILTER(<urn:f>(?x)) }", (1, 16), "urn:f"),
    ] {
        let error = prepared(query, &prebound).unwrap_err();
        let at = (error.position.line(), error.position.column());
        assert_eq!(at, position, "{query}: {error}");
        assert!(error.to_string().contains(text), "{query}: {error}");
    }
    let many: Vec<_> = (0..40)
        .map(|number| format!("?v{number} :p ?w ."))
        .collect();
    let error = prepared(&format!("ASK {{ {} }}", many.join(" ")), &prebound).unwrap_err();
    assert!(
        error.to_string().contains("more than 30 variables"),
        "{error}"
    );
}
#[test]
fn a_select_of_everything_names_the_variables_of_its_pattern() {
    let query = "SELECT * { ?b :p [] . OPTIONAL { ?a :p $this } FILTER EXISTS { ?c :p ?d } }";
    let plan = prepared(query, &people().prebound()).unwrap();
    let names: Vec<_> = plan.variables().map(|variable| variable.name()).collect();
    assert_eq!(names, ["this", "b", "a"]);
    let plan = prepared("SELECT ?x ?this { ?x :p ?y }", &people().prebound()).unwrap();
    let names: Vec<_> = plan.variables().map(|variable| variable.name()).collect();
    assert_eq!(names, ["x", "this"]);
}
/// What has no room in the widest rows is refused, and never found out later.
#[tokio::test]
async fn as_many_variables_as_fit_can_be_used_everywhere() {
    let asked = Asked {
        data: ":a :p :b . :b :p :a .",
        starts: &[":a", ":absent"],
        constants: &[],
    };
    let mut refused = [0; 6];
    for count in 5..34 {
        let names: Vec<_> = (0..count).map(|number| format!("?v{number}")).collect();
        let links: Vec<_> = names
            .windows(2)
            .map(|w| format!("{} :p {}", w[0], w[1]))
            .collect();
        let links = format!("$this :p {} . {}", names[0], links.join(" . "));
        let (first, half) = (&names[0], names[count / 2..].join(" "));
        let queries = [
            format!("SELECT * {{ {links} }}"),
            format!("SELECT {half} (EXISTS {{ {first} :p $this }} AS ?e) {{ {links} }}"),
            format!("SELECT {half} {{ {links} BIND(EXISTS {{ {links} }} AS ?e) }}"),
            format!("SELECT {half} {{ OPTIONAL {{ {links} FILTER EXISTS {{ {links} }} }} }}"),
            format!(
                "SELECT {half} {{ OPTIONAL {{ {links} }} FILTER(EXISTS {{ {links} FILTER NOT \
                 EXISTS {{ {links} . $this :q ?z }} }} || !BOUND({first})) }}"
            ),
            format!("SELECT {half} {{ {{ {links} }} UNION {{ {links} }} }} VALUES ?z {{ 1 2 }}"),
        ];
        for (query, refused) in queries.iter().zip(&mut refused) {
            match prepared(query, &asked.prebound()) {
                Ok(_) => assert!(asked.places(query).await.contains(&0), "{query}"),
                Err(_) => *refused += 1,
            }
        }
    }
    assert!(
        refused.iter().all(|count| (4..=20).contains(count)),
        "{refused:?}"
    );
}
#[tokio::test]
async fn a_value_that_the_query_dropped_is_only_in_the_patterns_of_an_exists() {
    // The table takes the place of the empty pattern, so `$this` has no value there.
    let dropped = "VALUES ?local { 1 } FILTER EXISTS";
    for (pattern, expected) in [
        ("{ FILTER(BOUND($this)) }", &[0, 1, 2][..]),
        ("{ VALUES ?y { 2 } FILTER(BOUND($this)) }", &[]),
        ("{ VALUES ?y { 2 } FILTER(!BOUND($this)) }", &[0, 1, 2]),
        ("{ $this :p ?y FILTER(BOUND($this)) }", &[0]),
    ] {
        let query = format!("SELECT ?local {{ {dropped} {pattern} }}");
        assert_eq!(people().places(&query).await, expected, "{pattern}");
    }
}
#[tokio::test]
async fn an_exists_can_give_values_to_variables_that_have_none_outside() {
    let optional = "$this a :C OPTIONAL { $this :p ?x } FILTER EXISTS";
    for (pattern, expected) in [
        ("{ FILTER(BOUND(?x)) }", &[0][..]),
        ("{ FILTER(!BOUND(?x)) }", &[1, 2]),
        ("{ ?any :p ?x FILTER(BOUND(?x)) }", &[0, 1, 2]),
        ("{ VALUES ?x { 7 } }", &[1, 2]),
        ("{ OPTIONAL { :a :p ?x } FILTER(?x = :v) }", &[0, 1, 2]),
    ] {
        let query = format!("SELECT $this {{ {optional} {pattern} }}");
        assert_eq!(people().places(&query).await, expected, "{pattern}");
    }
}
