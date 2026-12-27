//! Whether each language is there once.
use super::{
    Output,
    output::{Applied, Asked, Found, TestRow},
    pass::Pass,
    shape_use::ShapeUse,
};
use rdf_structural_model::{BaseDirection, LiteralFacets, Term};
use std::io;

/// Numbers that stand for a language tag and a base direction.
pub(super) struct Language([u64; 2]);
impl Language {
    /// `None` for what has no language.
    pub fn of(value: &Term<&str>) -> Option<Self> {
        let Term::Literal(literal) = value else {
            return None;
        };
        let (language, direction) = match literal.metadata().facets() {
            LiteralFacets::None => return None,
            LiteralFacets::Language(language) => (language, ""),
            LiteralFacets::Directional {
                language,
                direction: BaseDirection::Ltr,
            } => (language, "--ltr"),
            LiteralFacets::Directional {
                language,
                direction: BaseDirection::Rtl,
            } => (language, "--rtl"),
        };
        let name = language.as_str().to_ascii_lowercase() + direction;
        let hash = blake3::hash(name.as_bytes());
        let part = |from: usize| {
            let bytes = hash.as_bytes()[from..from + 8].iter();
            bytes.fold(0, |number, byte| number << 8 | u64::from(*byte))
        };
        Some(Self([part(0), part(8)]))
    }
    /// Note it for each focus node with this value.
    pub fn note(&self, rows: &[TestRow], found: &mut Found<'_>) {
        let Self([first, second]) = *self;
        let rows = rows.iter();
        found
            .languages
            .extend(rows.map(|[value, shape, place, focus, times]| {
                [*shape, *place, *focus, first, second, *value, *times]
            }));
    }
}
impl Pass {
    /// Find the focus nodes with several values in one language. Each language is a result.
    pub async fn count_languages(&self) -> io::Result<()> {
        let mut found = self.found();
        let mut rows = Output::take(&self.output.languages).await?.cursor();
        // The fields of the constraint, the node and the language, and the rows so far.
        let mut last = ([0; 5], 0_u64);
        // The languages that are there more than once for a focus node.
        let mut repeated: Option<(Asked, u64)> = None;
        while let Some(rows) = rows.next().await? {
            for [shape, place, focus, first, second, _, times] in rows {
                let group = [*shape, *place, *focus, *first, *second];
                if last.0 != group {
                    if last.0[..3] != group[..3] {
                        Self::repeated(repeated.take(), &mut found);
                    }
                    last = (group, 0);
                }
                last.1 += 1;
                if last.1 == 2 {
                    let asked = Asked {
                        shape: ShapeUse::from_number(*shape),
                        place: *place,
                        node: Applied {
                            focus: *focus,
                            times: *times,
                        },
                    };
                    repeated.get_or_insert((asked, 0)).1 += 1;
                }
            }
            found.hand_over(&self.output).await?;
        }
        Self::repeated(repeated, &mut found);
        found.finish(&self.output).await
    }
    fn repeated(languages: Option<(Asked, u64)>, found: &mut Found<'_>) {
        if let Some((mut asked, count)) = languages {
            asked.node.times = asked.node.times.saturating_mul(count);
            found.violated(asked, 0);
        }
    }
}
