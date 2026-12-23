//! Table 5: properties.
use super::{
    Case,
    Conclusion::{Contradiction, Facts},
};

pub const CASES: [Case; 20] = [
    Case {
        rule: "prp-ap",
        blocks: &["owl-relational"],
        premise: "",
        conclusion: Facts(&[
            "rdfs:label a owl:AnnotationProperty",
            "rdfs:comment a owl:AnnotationProperty",
            "rdfs:seeAlso a owl:AnnotationProperty",
            "rdfs:isDefinedBy a owl:AnnotationProperty",
            "owl:deprecated a owl:AnnotationProperty",
            "owl:versionInfo a owl:AnnotationProperty",
            "owl:priorVersion a owl:AnnotationProperty",
            "owl:backwardCompatibleWith a owl:AnnotationProperty",
            "owl:incompatibleWith a owl:AnnotationProperty",
        ]),
    },
    Case {
        rule: "prp-dom",
        blocks: &["rdfs"],
        premise: ":p rdfs:domain :C . :a :p :b .",
        conclusion: Facts(&[":a a :C"]),
    },
    Case {
        rule: "prp-rng",
        blocks: &["rdfs"],
        premise: ":p rdfs:range :C . :a :p :b .",
        conclusion: Facts(&[":b a :C"]),
    },
    Case {
        rule: "prp-fp",
        blocks: &["owl-equality"],
        premise: ":p a owl:FunctionalProperty . :a :p :b , :c .",
        conclusion: Facts(&[":b owl:sameAs :c"]),
    },
    Case {
        rule: "prp-ifp",
        blocks: &["owl-equality"],
        premise: ":p a owl:InverseFunctionalProperty . :a :p :c . :b :p :c .",
        conclusion: Facts(&[":a owl:sameAs :b"]),
    },
    Case {
        rule: "prp-irp",
        blocks: &["owl-consistency"],
        premise: ":p a owl:IrreflexiveProperty . :a :p :a .",
        conclusion: Contradiction("IrreflexivePropertyWithSelf"),
    },
    Case {
        rule: "prp-symp",
        blocks: &["owl-relational"],
        premise: ":p a owl:SymmetricProperty . :a :p :b .",
        conclusion: Facts(&[":b :p :a"]),
    },
    Case {
        rule: "prp-asyp",
        blocks: &["owl-consistency"],
        premise: ":p a owl:AsymmetricProperty . :a :p :b . :b :p :a .",
        conclusion: Contradiction("AsymmetricPropertyBothWays"),
    },
    Case {
        rule: "prp-trp",
        blocks: &["owl-relational"],
        premise: ":p a owl:TransitiveProperty . :a :p :b . :b :p :c .",
        conclusion: Facts(&[":a :p :c"]),
    },
    Case {
        rule: "prp-spo1",
        blocks: &["rdfs"],
        premise: ":p rdfs:subPropertyOf :q . :a :p :b .",
        conclusion: Facts(&[":a :q :b"]),
    },
    Case {
        rule: "prp-spo2",
        blocks: &["owl-lists"],
        premise: ":p owl:propertyChainAxiom ( :q :r :s ) . :a :q :b . :b :r :c . :c :s :d .",
        conclusion: Facts(&[":a :p :d"]),
    },
    Case {
        rule: "prp-eqp1",
        blocks: &["owl-relational"],
        premise: ":p owl:equivalentProperty :q . :a :p :b .",
        conclusion: Facts(&[":a :q :b"]),
    },
    Case {
        rule: "prp-eqp2",
        blocks: &["owl-relational"],
        premise: ":p owl:equivalentProperty :q . :a :q :b .",
        conclusion: Facts(&[":a :p :b"]),
    },
    Case {
        rule: "prp-pdw",
        blocks: &["owl-consistency"],
        premise: ":p owl:propertyDisjointWith :q . :a :p :b ; :q :b .",
        conclusion: Contradiction("DisjointPropertiesSharePair"),
    },
    Case {
        rule: "prp-adp",
        blocks: &["owl-consistency"],
        premise: "[] a owl:AllDisjointProperties ; owl:members ( :p :q ) . :a :p :b ; :q :b .",
        conclusion: Contradiction("DisjointPropertiesSharePair"),
    },
    Case {
        rule: "prp-inv1",
        blocks: &["owl-relational"],
        premise: ":p owl:inverseOf :q . :a :p :b .",
        conclusion: Facts(&[":b :q :a"]),
    },
    Case {
        rule: "prp-inv2",
        blocks: &["owl-relational"],
        premise: ":p owl:inverseOf :q . :a :q :b .",
        conclusion: Facts(&[":b :p :a"]),
    },
    Case {
        rule: "prp-key",
        blocks: &["owl-equality"],
        premise: ":C owl:hasKey ( :p :q ) . :a a :C ; :p :d ; :q :e . :b a :C ; :p :d ; :q :e .",
        conclusion: Facts(&[":a owl:sameAs :b"]),
    },
    Case {
        rule: "prp-npa1",
        blocks: &["owl-consistency"],
        premise: "[] owl:sourceIndividual :a ; owl:assertionProperty :p ; owl:targetIndividual :b . :a :p :b .",
        conclusion: Contradiction("DeniedStatementHolds"),
    },
    Case {
        rule: "prp-npa2",
        blocks: &["owl-consistency"],
        premise: "[] owl:sourceIndividual :a ; owl:assertionProperty :p ; owl:targetValue 1 . :a :p 1 .",
        conclusion: Contradiction("DeniedStatementHolds"),
    },
];
