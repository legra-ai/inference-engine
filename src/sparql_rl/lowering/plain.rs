use datalog_structural_model::{BindExpr, BuiltinFilter, Term};

/// A condition whose operands are only terms. A filter of a rule body takes nothing
/// else.
pub(super) struct Plain;
impl Plain {
    /// The same condition as a filter, unless one of its operands has to be calculated.
    pub fn filter(condition: &BuiltinFilter<BindExpr>) -> Option<BuiltinFilter> {
        use BuiltinFilter as F;
        let two = |make: fn(Term, Term) -> F, left, right| {
            Some(make(Self::term(left)?, Self::term(right)?))
        };
        let one = |make: fn(Term) -> F, value| Self::term(value).map(make);
        match condition {
            F::Eq(left, right) => two(F::Eq, left, right),
            F::Ne(left, right) => two(F::Ne, left, right),
            F::Lt(left, right) => two(F::Lt, left, right),
            F::Le(left, right) => two(F::Le, left, right),
            F::Gt(left, right) => two(F::Gt, left, right),
            F::Ge(left, right) => two(F::Ge, left, right),
            F::SameTerm(left, right) => two(F::SameTerm, left, right),
            F::Contains(left, right) => two(F::Contains, left, right),
            F::StrStarts(left, right) => two(F::StrStarts, left, right),
            F::StrEnds(left, right) => two(F::StrEnds, left, right),
            F::LangMatches(left, right) => two(F::LangMatches, left, right),
            F::IsIri(value) => one(F::IsIri, value),
            F::IsBlank(value) => one(F::IsBlank, value),
            F::IsLiteral(value) => one(F::IsLiteral, value),
            F::IsNumeric(value) => one(F::IsNumeric, value),
            F::IsTriple(value) => one(F::IsTriple, value),
            F::HasLang(value) => one(F::HasLang, value),
            F::HasLangDir(value) => one(F::HasLangDir, value),
            F::RegexMatch {
                value,
                pattern,
                flags,
            } => Some(F::RegexMatch {
                value: Self::term(value)?,
                pattern: Self::term(pattern)?,
                flags: match flags {
                    Some(flags) => Some(Self::term(flags)?),
                    None => None,
                },
            }),
            F::In { value, candidates } => Some(F::In {
                value: Self::term(value)?,
                candidates: candidates.iter().map(Self::term).collect::<Option<_>>()?,
            }),
            F::NotIn { value, candidates } => Some(F::NotIn {
                value: Self::term(value)?,
                candidates: candidates.iter().map(Self::term).collect::<Option<_>>()?,
            }),
            F::Not(inner) => Some(F::Not(Box::new(Self::filter(inner)?))),
            F::And(left, right) => Some(F::And(
                Box::new(Self::filter(left)?),
                Box::new(Self::filter(right)?),
            )),
            F::Or(left, right) => Some(F::Or(
                Box::new(Self::filter(left)?),
                Box::new(Self::filter(right)?),
            )),
            // Lowering makes none of these; as a calculated value they stay correct.
            F::IsInteger(_) | F::IsDecimal(_) | F::Bound(_) => None,
        }
    }
    fn term(operand: &BindExpr) -> Option<Term> {
        match operand {
            BindExpr::Term(term) => Some(term.clone()),
            _ => None,
        }
    }
}
