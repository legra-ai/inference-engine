//! Every kind that the shared Datalog model has, by name.
//!
//! The engine refuses a kind that it does not know, so that a newer model does not stop anybody
//! from compiling it. These tests are where we notice a new kind. If one fails after an update of
//! the model, let the engine evaluate the kind, or make sure that it refuses it with an error
//! that says so, and then add its name here.
use datalog_structural_model::{
    AggregateComputation, AggregateGrouping, DatalogCapabilities, EmptyGroupPolicy, GroundTerm,
    Literal, ProgramValidationError, RuleHead, Term,
};
use std::collections::BTreeSet;

/// The features by group. Those of the first are no group.
const FEATURES: [(&str, &str); 10] = [
    (
        "",
        "StratifiedNegation TripleTerms SkolemGeneration ConjunctiveHeads ExistentialHeads \
         DisjunctiveHeads InconsistencyConstraints EmptyGlobalGroup AggregateGroups",
    ),
    (
        "Filter",
        "Eq Ne Lt Le Gt Ge StrStarts StrEnds Contains RegexMatch IsIri IsLiteral IsBlank \
         IsNumeric LangMatches And Or Not SameTerm IsInteger IsDecimal Bound In NotIn \
         IsTriple HasLang HasLangDir",
    ),
    (
        "Binding",
        "Term Add Sub Mul Div Neg Abs Ceil Floor Round Str StrLen UCase LCase Concat SubStr \
         StrBefore StrAfter Replace EncodeForUri Md5 Sha1 Sha256 Sha384 Sha512 CastInteger \
         CastDecimal CastDouble CastFloat CastString Year Month Day Hours Minutes Seconds \
         Timezone Tz Now Lang Iri BNode Coalesce Boolean If Datatype StrDt StrLang \
         CastBoolean CastDateTime IntegerDiv Mod Pos Rand Uuid StrUuid FreshBNode Sqrt Cbrt \
         Log Log10 Log2 Exp Exp10 Exp2 Sin Cos Asin Acos Tan Atan Sinh Cosh Tanh Asinh Acosh \
         Atanh Erf Erfc Gamma Lgamma Pow Hypot Atan2 Pi MinFn MaxFn Years Months Days \
         DurationMonths DurationSeconds TimeOnTimeline DayOfWeek ToTimezone IriWithBase \
         TermString IriToUri EscapeHtmlUri CastAnyUri CastDate CastDateTimeStamp \
         CastDayTimeDuration CastDuration CastGDay CastGMonth CastGMonthDay CastGYear \
         CastGYearMonth CastTime CastYearMonthDuration GeoDistance ConstructDuration \
         ConstructYearMonthDuration ConstructDayTimeDuration ConstructDateTime \
         ConstructDateTimeStamp ConstructTime ConstructDate ConstructGDay ConstructGMonth \
         ConstructGMonthDay ConstructGYearMonth ConstructGYear SemanticSimilarity Triple \
         Subject Predicate Object LangDir StrLangDir",
    ),
    (
        "Aggregate",
        "CountDistinct SumAll MinAll MaxAll AvgAll CountAll SumDistinct MinDistinct \
         MaxDistinct AvgDistinct ProductAll ProductDistinct CountMinAll CountMinDistinct \
         CountMaxAll CountMaxDistinct StdDevPopAll StdDevPopDistinct StdDevSampAll \
         StdDevSampDistinct VarPopAll VarPopDistinct VarSampAll VarSampDistinct ModeAll \
         ModeDistinct SampleAll SampleDistinct",
    ),
    (
        "KeyedAggregate",
        "MinArgMinAll MinArgMinDistinct MaxArgMinAll MaxArgMinDistinct MinArgMaxAll \
         MinArgMaxDistinct MaxArgMaxAll MaxArgMaxDistinct SampleArgMinAll \
         SampleArgMinDistinct SampleArgMaxAll SampleArgMaxDistinct",
    ),
    ("AggregateMode", "Stable Relaxed"),
    (
        "PercentileAggregate",
        "ContinuousAll ContinuousDistinct DiscreteAll DiscreteDistinct",
    ),
    ("RowCount", "All Distinct"),
    ("TupleCount", "All Distinct"),
    ("GroupConcat", "All Distinct"),
];

#[test]
fn every_feature_of_the_model_is_known() {
    let named = FEATURES.iter().flat_map(|(group, names)| {
        names.split_whitespace().map(move |name| match *group {
            "" => name.to_owned(),
            group => format!("{group}({name})"),
        })
    });
    let named: BTreeSet<_> = named.collect();
    let features = DatalogCapabilities::all_model_features();
    let features: BTreeSet<_> = features.iter().map(|one| format!("{one:?}")).collect();
    let new: Vec<_> = features.difference(&named).collect();
    let gone: Vec<_> = named.difference(&features).collect();
    assert!(new.is_empty(), "new in the model: {new:?}");
    assert!(gone.is_empty(), "no longer in the model: {gone:?}");
}

// The model has no lists of these. A new one does not compile here.
const _: fn(&Literal) = |literal| match literal {
    Literal::Positive(_)
    | Literal::Negative(_)
    | Literal::Filter(_)
    | Literal::Bind { .. }
    | Literal::Aggregate(_) => {}
};
const _: fn(&Term) = |term| match term {
    Term::Variable(_) | Term::Constant(_) | Term::TripleTerm(_) | Term::Skolem { .. } => {}
};
const _: fn(&GroundTerm) = |term| match term {
    GroundTerm::Constant(_) | GroundTerm::TripleTerm(_) => {}
};
const _: fn(&RuleHead) = |head| match head {
    RuleHead::Atom(_)
    | RuleHead::Conjunction(_)
    | RuleHead::Existential { .. }
    | RuleHead::Disjunction(_)
    | RuleHead::Falsum => {}
};
const _: fn(&AggregateGrouping) = |grouping| match grouping {
    AggregateGrouping::Global {
        empty: EmptyGroupPolicy::Omit | EmptyGroupPolicy::Emit,
    }
    | AggregateGrouping::Keys(_) => {}
};
const _: fn(&AggregateComputation) = |computation| match computation {
    AggregateComputation::Fold { .. }
    | AggregateComputation::Keyed { .. }
    | AggregateComputation::Percentile { .. }
    | AggregateComputation::CountRows { .. }
    | AggregateComputation::CountTuple { .. }
    | AggregateComputation::GroupConcat { .. } => {}
};
const _: fn(&ProgramValidationError) = |error| match error {
    ProgramValidationError::UnsafeRule { .. }
    | ProgramValidationError::UnusedExistentialVariable { .. }
    | ProgramValidationError::ExistentialVariableBoundInBody { .. }
    | ProgramValidationError::UnsafeNegation { .. }
    | ProgramValidationError::UnsafeFilter { .. }
    | ProgramValidationError::UnsafeBind { .. }
    | ProgramValidationError::UnsafeAggregate { .. }
    | ProgramValidationError::NestedAggregateInInnerBody { .. }
    | ProgramValidationError::NegationUnderEqualityMode { .. }
    | ProgramValidationError::AggregationUnderEqualityMode { .. }
    | ProgramValidationError::SkolemInBodyAtom { .. }
    | ProgramValidationError::TripleTermNestingExceeded { .. }
    | ProgramValidationError::InvalidSkolemArguments { .. }
    | ProgramValidationError::BodyLengthExceeded { .. }
    | ProgramValidationError::UnstratifiableCycle(_)
    | ProgramValidationError::RuleCountExceeded { .. }
    | ProgramValidationError::SkolemDepthExceeded { .. } => {}
};
