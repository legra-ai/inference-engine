//! Shapes among the statements of the input.
use super::{load, triples, validate_all};
use crate::{
    engine::{Settings, store::validation::InputShapes},
    shacl::{InferenceRules, Purpose, Shapes},
    sparql_rl::RuleLimits,
};

const SHAPES: &str = ":S sh:targetClass :C ; sh:property :P .
    :P sh:path :p ; sh:in ( 1 2 3 ) ; sh:minCount 1 ; sh:severity sh:Warning ; sh:message \"No.\" .
    :T a sh:NodeShape, rdfs:Class ; sh:nodeKind sh:BlankNode .";
const DATA: &str = ":a a :C . :b a :D ; :p 4, 1 . :t a :T . :D rdfs:subClassOf :C .";

/// The focus nodes and values, for shapes and data in some graphs.
async fn found(graphs: &[(Option<&str>, &str)]) -> Vec<String> {
    let graphs: Vec<_> = graphs
        .iter()
        .map(|(name, text)| (*name, triples(text)))
        .collect();
    let graphs: Vec<_> = graphs
        .iter()
        .map(|(name, triples)| (*name, &triples[..]))
        .collect();
    let storage = load(Settings::default(), &graphs).await;
    let InputShapes { graph, hierarchy } = storage.input_shapes().await.unwrap();
    let shapes = Shapes::read(&graph).unwrap();
    let results = validate_all(&storage, &shapes, hierarchy).await;
    let mut reader = results.read();
    let mut found = Vec::new();
    while let Some(result) = reader.next().await.unwrap() {
        let value = result.value.clone().unwrap_or_default();
        let text = format!("{} {value}", result.focus).replace("http://example.org/", "");
        found.push(text.replace("^^<http://www.w3.org/2001/XMLSchema#integer>", ""));
    }
    found.sort_unstable();
    found
}

#[tokio::test]
async fn it_does_not_matter_which_graph_has_the_shapes() {
    let expected = ["<a> ", "<b> \"4\"", "<t> <t>"];
    let together = [DATA, SHAPES].concat();
    assert_eq!(found(&[(None, &together)]).await, expected);
    assert_eq!(
        found(&[(None, DATA), (Some("urn:s"), SHAPES)]).await,
        expected
    );
    assert_eq!(
        found(&[(Some("urn:d"), DATA), (None, SHAPES)]).await,
        expected
    );
    assert_eq!(
        found(&[(Some("urn:s"), SHAPES), (Some("urn:d"), DATA)]).await,
        expected
    );
    // Parts of the shapes in two graphs are one shapes graph.
    let (first, second) = SHAPES.split_at(SHAPES.find(":P sh:path").unwrap());
    let parts = [
        (None, DATA),
        (Some("urn:1"), first),
        (Some("urn:2"), second),
    ];
    assert_eq!(found(&parts).await, expected);
}

#[tokio::test]
async fn only_the_hierarchy_of_graphs_with_shapes_counts_elsewhere() {
    let data = ":b a :D .";
    let shape = ":S sh:targetClass :C ; sh:nodeKind sh:Literal .";
    let below = ":D rdfs:subClassOf :C .";
    let with_shape = [shape, below].concat();
    for graph in [None, Some("urn:s")] {
        let (data_graph, other) = (Some("urn:d"), Some("urn:o"));
        assert_eq!(
            found(&[(data_graph, data), (graph, &with_shape)]).await,
            ["<b> <b>"]
        );
        let apart = [(data_graph, data), (graph, shape), (other, below)];
        assert!(found(&apart).await.is_empty());
    }
}

#[tokio::test]
async fn what_types_allow_can_be_said_anywhere_in_the_input() {
    let shapes =
        ":A a rdfs:Class, sh:NodeShape ; sh:closed sh:ByTypes ; sh:ignoredProperties ( :i ) ;
            sh:property [ sh:path :a ] .
        [] sh:targetClass :B ; sh:node [ sh:property [ sh:path :no ] ] , :More .
        :More a sh:NodeShape ; sh:property [ sh:path :more ] .
        [] a sh:NodeShape ; sh:targetClass :C ; sh:node :More .";
    // Only the middle one is no shape, and nothing says that the last one is a class.
    let classes = ":B a rdfs:Class ; rdfs:subClassOf :A . :C a rdfs:Class ; rdfs:subClassOf :B .
        :D rdfs:subClassOf :C .";
    let data = ":1 a :A ; :a 1 ; :i 1 ; :more 1 . :2 a :B ; :a 1 ; :more 1 .
        :3 a :C ; :a 1 ; :i 1 ; :more 1 . :4 a :D ; :i 1 ; :a 1 .";
    let expected = ["<1> \"1\"", "<2> \"1\"", "<4> \"1\""];
    let together = [shapes, classes, data].concat();
    assert_eq!(found(&[(None, &together)]).await, expected);
    let apart = [
        (Some("urn:s"), [shapes, classes].concat()),
        (Some("urn:d"), data.to_owned()),
    ];
    let apart = apart.each_ref().map(|(name, text)| (*name, text.as_str()));
    assert_eq!(found(&apart).await, expected);
}

#[tokio::test]
async fn the_classes_above_a_condition_can_be_anywhere_in_the_input() {
    let shapes = ":S sh:targetNode :a, :b ; sh:condition :Sub ; sh:nodeKind sh:Literal .
        :Sub a sh:NodeShape, rdfs:Class .
        :Top a sh:NodeShape, rdfs:Class ; sh:property [ sh:path :p ; sh:minCount 1 ] .";
    let data = ":Sub rdfs:subClassOf :Mid . :Mid rdfs:subClassOf :Top . :a :p 1 . :b :q 1 .";
    let together = [shapes, data].concat();
    assert_eq!(found(&[(None, &together)]).await, ["<a> <a>"]);
}

#[tokio::test]
async fn a_report_or_plain_data_has_no_shapes() {
    let report = "[] a sh:ValidationReport ; sh:conforms false ; sh:result [
        a sh:ValidationResult ; sh:resultSeverity sh:Violation ; sh:focusNode :a ;
        sh:sourceShape :S ; sh:value 1 ; sh:resultMessage \"No.\" ] .";
    for text in [DATA, report] {
        let data = triples(text);
        for name in [None, Some("urn:g")] {
            let storage = load(Settings::default(), &[(name, &data)]).await;
            let shapes = storage.input_shapes().await.unwrap();
            assert!(Shapes::read(&shapes.graph).unwrap().is_empty());
        }
    }
}

#[tokio::test]
async fn an_endless_list_ends_the_search_and_is_refused() {
    let data = triples(":S sh:targetNode :a ; sh:in :l . :l rdf:first 1 ; rdf:rest :l .");
    let storage = load(Settings::default(), &[(None, &data)]).await;
    let shapes = storage.input_shapes().await.unwrap();
    Shapes::read(&shapes.graph).unwrap_err();
}

const RULES: &str = "
    :S a sh:NodeShape ; sh:targetClass :C ; sh:rule [ a :Copy ; :from :p ; sh:layer 2 ] .
    :Copy a sh:SPARQLRuleTemplate ; rdfs:subClassOf sh:Rule ; sh:prefixes :Names ;
      sh:parameter [ sh:path :from ] ; sh:construct \"CONSTRUCT { $this x:q ?y } { $this $from ?y }\" .
    :Names sh:declare [ sh:prefix \"x\" ; sh:namespace \"http://example.org/x#\" ] .
    :One a sh:SPARQLRule ; sh:construct \"CONSTRUCT { ?a :r ?b } { ?a :p ?b }\" .
    :Set a sh:RuleSet ; sh:hasRule :One .
    [] a sh:ShapesGraph ; sh:declare [ sh:prefix \"\" ; sh:namespace \"http://example.org/\" ] .";

#[tokio::test]
async fn rules_are_found_with_what_they_need() {
    let read = async |graphs: &[(Option<&str>, &str)], purpose| {
        let graphs: Vec<_> = graphs
            .iter()
            .map(|(name, text)| (*name, triples(text)))
            .collect();
        let graphs: Vec<_> = graphs.iter().map(|(name, all)| (*name, &all[..])).collect();
        let storage = load(Settings::default(), &graphs).await;
        let InputShapes { graph, .. } = storage.input_shapes().await.unwrap();
        InferenceRules::read(&graph, purpose, &RuleLimits::standard())
            .unwrap_or_else(|error| panic!("{error}"))
            .map_or(0, |rules| rules.rules)
    };
    let entailment = ":G sh:entailment :Set .";
    for name in [None, Some("urn:s")] {
        assert_eq!(read(&[(name, RULES)], Purpose::Inference).await, 2);
        assert_eq!(read(&[(name, RULES)], Purpose::Validation).await, 0);
        let graphs = [(name, RULES), (Some("urn:e"), entailment)];
        assert_eq!(read(&graphs, Purpose::Inference).await, 1);
        assert_eq!(read(&graphs, Purpose::Validation).await, 1);
    }
    assert_eq!(read(&[(None, SHAPES)], Purpose::Inference).await, 0);
}

#[tokio::test]
async fn queries_and_components_are_found_in_any_graph() {
    const QUERIES: &str = ":S sh:targetClass :C ; :most 3 ; sh:sparql [
            sh:select \"SELECT $this ?value WHERE { $this e:p ?value FILTER (?value > 5) }\" ;
            sh:prefixes <urn:o> ] ; sh:property [ sh:path :p ; :most 7 ] .
        <urn:o> owl:imports <urn:i> .";
    const DECLARED: &str = "<urn:i> sh:declare [
            sh:prefix \"e\" ; sh:namespace \"http://example.org/\"^^xsd:anyURI ] .
        :Most a sh:ConstraintComponent ; sh:parameter [ sh:path :most ] ;
            sh:nodeValidator [ sh:prefixes <urn:o> ;
                sh:select \"SELECT $this WHERE { $this e:p ?v FILTER (?v > $most) }\" ] ;
            sh:validator [ sh:ask \"ASK { FILTER ($value <= $most) }\" ] .";
    let data = ":a a :C ; :p 1 . :b a :C ; :p 4 . :c a :C ; :p 8 .";
    let expected = ["<b> <b>", "<c> \"8\"", "<c> \"8\"", "<c> <c>"];
    let owl = "@prefix owl: <http://www.w3.org/2002/07/owl#> . ";
    let queries = &[owl, QUERIES].concat();
    let all = [queries, " ", DECLARED, " ", data].concat();
    assert_eq!(found(&[(None, &all)]).await, expected);
    let apart = [
        (Some("urn:1"), &**queries),
        (Some("urn:2"), DECLARED),
        (None, data),
    ];
    assert_eq!(found(&apart).await, expected);
}
#[tokio::test]
async fn a_shape_can_have_nothing_but_a_parameter() {
    const DECLARED: &str = ":Most a sh:ConstraintComponent ; sh:parameter [ sh:path :most ] ;
            sh:validator [ sh:ask \"ASK { FILTER ($value <= $most) }\" ] . :Few :most 5 .";
    const DATA: &str = ":a :p 1 . :b :p 8 .";
    for shape in ["sh:node :Few", "sh:or ( :Few )", "sh:and ( :Few )"] {
        let shape = format!(":S sh:targetObjectsOf :p ; {shape} .");
        let expected = ["\"8\" \"8\""];
        let all = [&shape, " ", DECLARED, " ", DATA].concat();
        assert_eq!(found(&[(None, &all)]).await, expected, "{shape}");
        let apart = [
            (Some("urn:1"), &*shape),
            (Some("urn:2"), DECLARED),
            (None, DATA),
        ];
        assert_eq!(found(&apart).await, expected, "{shape}");
    }
}
