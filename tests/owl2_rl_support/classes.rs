//! Table 6: classes.
use super::{
    Case,
    Conclusion::{Contradiction, Facts},
};

pub const CASES: [Case; 19] = [
    Case {
        rule: "cls-thing",
        blocks: &["owl-relational"],
        premise: "",
        conclusion: Facts(&["owl:Thing a owl:Class"]),
    },
    Case {
        rule: "cls-nothing1",
        blocks: &["owl-relational"],
        premise: "",
        conclusion: Facts(&["owl:Nothing a owl:Class"]),
    },
    Case {
        rule: "cls-nothing2",
        blocks: &["owl-consistency"],
        premise: ":a a owl:Nothing .",
        conclusion: Contradiction("MemberOfNothing"),
    },
    Case {
        rule: "cls-int1",
        blocks: &["owl-lists"],
        premise: ":C owl:intersectionOf ( :D :E ) . :a a :D , :E .",
        conclusion: Facts(&[":a a :C"]),
    },
    Case {
        rule: "cls-int2",
        blocks: &["owl-lists"],
        premise: ":C owl:intersectionOf ( :D :E ) . :a a :C .",
        conclusion: Facts(&[":a a :D", ":a a :E"]),
    },
    Case {
        rule: "cls-uni",
        blocks: &["owl-lists"],
        premise: ":C owl:unionOf ( :D :E ) . :a a :D . :b a :E .",
        conclusion: Facts(&[":a a :C", ":b a :C"]),
    },
    Case {
        rule: "cls-com",
        blocks: &["owl-consistency"],
        premise: ":C owl:complementOf :D . :a a :C , :D .",
        conclusion: Contradiction("MemberOfClassAndComplement"),
    },
    Case {
        rule: "cls-svf1",
        blocks: &["owl-relational"],
        premise: ":C owl:someValuesFrom :D ; owl:onProperty :p . :a :p :b . :b a :D .",
        conclusion: Facts(&[":a a :C"]),
    },
    Case {
        rule: "cls-svf2",
        blocks: &["owl-relational"],
        premise: ":C owl:someValuesFrom owl:Thing ; owl:onProperty :p . :a :p :b .",
        conclusion: Facts(&[":a a :C"]),
    },
    Case {
        rule: "cls-avf",
        blocks: &["owl-relational"],
        premise: ":C owl:allValuesFrom :D ; owl:onProperty :p . :a a :C ; :p :b .",
        conclusion: Facts(&[":b a :D"]),
    },
    Case {
        rule: "cls-hv1",
        blocks: &["owl-relational"],
        premise: ":C owl:hasValue :b ; owl:onProperty :p . :a a :C .",
        conclusion: Facts(&[":a :p :b"]),
    },
    Case {
        rule: "cls-hv2",
        blocks: &["owl-relational"],
        premise: ":C owl:hasValue :b ; owl:onProperty :p . :a :p :b .",
        conclusion: Facts(&[":a a :C"]),
    },
    Case {
        rule: "cls-maxc1",
        blocks: &["owl-consistency"],
        premise: r#":C owl:maxCardinality "0"^^xsd:nonNegativeInteger ; owl:onProperty :p . :a a :C ; :p :b ."#,
        conclusion: Contradiction("ValueWhereNoneAllowed"),
    },
    Case {
        rule: "cls-maxc2",
        blocks: &["owl-equality"],
        premise: r#":C owl:maxCardinality "1"^^xsd:nonNegativeInteger ; owl:onProperty :p . :a a :C ; :p :b , :c ."#,
        conclusion: Facts(&[":b owl:sameAs :c"]),
    },
    Case {
        rule: "cls-maxqc1",
        blocks: &["owl-consistency"],
        premise: r#":C owl:maxQualifiedCardinality "0"^^xsd:nonNegativeInteger ; owl:onProperty :p ; owl:onClass :D . :a a :C ; :p :b . :b a :D ."#,
        conclusion: Contradiction("ValueWhereNoneAllowed"),
    },
    Case {
        rule: "cls-maxqc2",
        blocks: &["owl-consistency"],
        premise: r#":C owl:maxQualifiedCardinality "0"^^xsd:nonNegativeInteger ; owl:onProperty :p ; owl:onClass owl:Thing . :a a :C ; :p :b ."#,
        conclusion: Contradiction("ValueWhereNoneAllowed"),
    },
    Case {
        rule: "cls-maxqc3",
        blocks: &["owl-equality"],
        premise: r#":C owl:maxQualifiedCardinality "1"^^xsd:nonNegativeInteger ; owl:onProperty :p ; owl:onClass :D . :a a :C ; :p :b , :c . :b a :D . :c a :D ."#,
        conclusion: Facts(&[":b owl:sameAs :c"]),
    },
    Case {
        rule: "cls-maxqc4",
        blocks: &["owl-equality"],
        premise: r#":C owl:maxQualifiedCardinality "1"^^xsd:nonNegativeInteger ; owl:onProperty :p ; owl:onClass owl:Thing . :a a :C ; :p :b , :c ."#,
        conclusion: Facts(&[":b owl:sameAs :c"]),
    },
    Case {
        rule: "cls-oo",
        blocks: &["owl-lists"],
        premise: ":C owl:oneOf ( :a :b ) .",
        conclusion: Facts(&[":a a :C", ":b a :C"]),
    },
];
