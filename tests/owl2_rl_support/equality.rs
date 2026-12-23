//! Table 4: equality.
use super::{
    Case,
    Conclusion::{Contradiction, Facts},
};

pub const CASES: [Case; 9] = [
    Case {
        rule: "eq-ref",
        blocks: &["owl-equality"],
        premise: ":a :p :b .",
        conclusion: Facts(&[":a owl:sameAs :a", ":p owl:sameAs :p", ":b owl:sameAs :b"]),
    },
    Case {
        rule: "eq-sym",
        blocks: &["owl-equality"],
        premise: ":a owl:sameAs :b .",
        conclusion: Facts(&[":b owl:sameAs :a"]),
    },
    Case {
        rule: "eq-trans",
        blocks: &["owl-equality"],
        premise: ":a owl:sameAs :b . :b owl:sameAs :c .",
        conclusion: Facts(&[":a owl:sameAs :c"]),
    },
    Case {
        rule: "eq-rep-s",
        blocks: &["owl-equality"],
        premise: ":a owl:sameAs :b . :a :p :c .",
        conclusion: Facts(&[":b :p :c"]),
    },
    Case {
        rule: "eq-rep-p",
        blocks: &["owl-equality"],
        premise: ":p owl:sameAs :q . :a :p :b .",
        conclusion: Facts(&[":a :q :b"]),
    },
    Case {
        rule: "eq-rep-o",
        blocks: &["owl-equality"],
        premise: ":b owl:sameAs :c . :a :p :b .",
        conclusion: Facts(&[":a :p :c"]),
    },
    Case {
        rule: "eq-diff1",
        blocks: &["owl-equality", "owl-consistency"],
        premise: ":a owl:sameAs :b . :a owl:differentFrom :b .",
        conclusion: Contradiction("SameAndDifferent"),
    },
    Case {
        rule: "eq-diff2",
        blocks: &["owl-consistency"],
        premise: ":a owl:sameAs :b . [] a owl:AllDifferent ; owl:members ( :a :b ) .",
        conclusion: Contradiction("SameAndDifferent"),
    },
    Case {
        rule: "eq-diff3",
        blocks: &["owl-consistency"],
        premise: ":a owl:sameAs :b . [] a owl:AllDifferent ; owl:distinctMembers ( :a :b ) .",
        conclusion: Contradiction("SameAndDifferent"),
    },
];
