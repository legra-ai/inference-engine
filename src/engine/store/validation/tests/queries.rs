//! Queries that say the same as other constraints, on random graphs.
use super::{
    random::{PATHS, Random, data},
    shapes_of, text, validate,
};
use crate::engine::Settings;
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
};

/// A constraint, whether it can be of a shape without a path, and the same as queries.
const SAME: [(&str, bool, &str); 11] = [
    ("sh:nodeKind sh:IRI", true, "ASK { FILTER (isIRI($value)) }"),
    (
        "sh:class :C0",
        true,
        "ASK { $value a ?class . ?class rdfs:subClassOf* :C0 }",
    ),
    ("sh:minInclusive 1", true, "ASK { FILTER ($value >= 1) }"),
    (
        "sh:minLength 2",
        true,
        "ASK { FILTER (!isBlank($value) && STRLEN(STR($value)) >= 2) }",
    ),
    (
        "sh:disjoint :p1",
        true,
        "ASK { FILTER NOT EXISTS { $this :p1 $value } }",
    ),
    (
        "sh:not [ sh:class :C1 ]",
        true,
        "ASK { FILTER NOT EXISTS { $value a/rdfs:subClassOf* :C1 } }",
    ),
    (
        "sh:or ( [ sh:nodeKind sh:Literal ] [ sh:property [ sh:path :p0 ; sh:minCount 1 ] ] )",
        true,
        "ASK { { FILTER (isLiteral($value)) } UNION { $value :p0 ?any } }",
    ),
    (
        "sh:node [ sh:property [ sh:path :p0 ; sh:nodeKind sh:IRI ] ]",
        true,
        "ASK { FILTER NOT EXISTS { $value :p0 ?other FILTER (!isIRI(?other)) } }",
    ),
    (
        "sh:minCount 1",
        false,
        "SELECT $this WHERE { FILTER NOT EXISTS { $this $PATH ?any } }",
    ),
    (
        "sh:hasValue :n1",
        false,
        "SELECT $this WHERE { FILTER NOT EXISTS { $this $PATH :n1 } }",
    ),
    (
        "sh:maxCount 1",
        false,
        "SELECT $this WHERE { FILTER EXISTS { $this $PATH ?a, ?b FILTER (!sameTerm(?a, ?b)) } }",
    ),
];
/// How the constraints are used: by the shape of a result, or by one inside of it.
const USES: [&str; 3] = [
    "ONE",
    "sh:not [ PATH ONE ]",
    "sh:or ( [ PATH ONE ] [ sh:class :C2 ] )",
];

/// Two shapes for each constraint. Those with a query have a name that starts with `Q`.
fn both_kinds(random: &mut Random) -> String {
    let mut turtle = String::from(
        ": sh:declare [ sh:prefix \"\" ; sh:namespace \"http://example.org/\"^^xsd:anyURI ] ,
           [ sh:prefix \"rdfs\" ; sh:namespace \"http://www.w3.org/2000/01/rdf-schema#\"^^xsd:anyURI ] .\n",
    );
    for (number, (constraint, for_nodes, query)) in SAME.into_iter().enumerate() {
        let (kind, form) = match query.starts_with("ASK") {
            true => ("sh:validator", "sh:ask"),
            false => ("sh:propertyValidator", "sh:select"),
        };
        turtle += &format!(
            ":Same{number} a sh:ConstraintComponent ; sh:parameter [ sh:path :same{number} ] ;
               {kind} [ sh:prefixes : ; {form} \"{query}\" ] .\n"
        );
        let target = match random.below(3) {
            0 => format!("sh:targetClass :C{}", random.below(4)),
            1 => format!("sh:targetSubjectsOf :p{}", random.below(3)),
            _ => format!("sh:targetObjectsOf :p{}", random.below(3)),
        };
        let property = format!(":p{}", random.below(3));
        let path = match random.below(3) {
            0 => property.as_str(),
            _ => random.one(&PATHS),
        };
        let path = format!("sh:path {path} ;");
        let is_node = for_nodes && random.below(3) == 0;
        for (place, one_use) in USES.into_iter().enumerate() {
            let (outer, inner) = match (is_node, place) {
                (true, _) => ("", ""),
                (false, 0) => (path.as_str(), ""),
                (false, _) => ("", path.as_str()),
            };
            for (name, one) in [
                ("S", constraint.to_owned()),
                ("Q", format!(":same{number} true")),
            ] {
                let used = one_use.replace("ONE", &one).replace("PATH", inner);
                turtle += &format!(":{name}{number}x{place} {target} ; {outer} {used} .\n");
            }
        }
    }
    turtle
}

#[tokio::test]
async fn queries_find_what_other_constraints_find() {
    let mut random = Random(0x7a3c_19e5_0b1d_4f27);
    let mut found_any = BTreeSet::new();
    for round in 0..60 {
        let count = 10 + random.below(80);
        let data = data(&mut random, 12, count);
        let turtle = both_kinds(&mut random);
        let shapes = shapes_of(&turtle);
        let mut found = BTreeMap::<_, [u64; 2]>::new();
        for (memory, workers) in [(None, 4), (Some(1 << 20), 1)] {
            let settings = Settings {
                memory,
                workers: NonZeroUsize::new(workers),
                ..Settings::default()
            };
            let results = validate(settings, &[(None, &data)], &shapes).await;
            for ((shape, _, _, focus, value), times) in results {
                let name = text(&shape).replace("<http://example.org/", "");
                let (kind, name) = name.split_at(1);
                let place = usize::from(kind == "Q");
                found.entry((name.to_owned(), focus, value)).or_default()[place] += times;
            }
        }
        let differing = found.iter().filter(|(_, [a, b])| a != b);
        let differing: Vec<_> = differing.collect();
        assert!(
            differing.is_empty(),
            "round {round}: {differing:#?}\n{turtle}"
        );
        found_any.extend(found.into_keys().map(|(shape, ..)| shape));
    }
    assert_eq!(found_any.len(), SAME.len() * USES.len(), "{found_any:?}");
}
